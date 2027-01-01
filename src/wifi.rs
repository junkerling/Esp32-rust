//! Wi-Fi STA 管理：连接、断线重连（指数退避）、状态查询、SNTP 对时。
//!
//! 仅在带 Wi-Fi 射频的芯片上编译（见 `build.rs` 的 `has_wifi` cfg）。

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::modem::WifiModemPeripheral;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::sntp::{EspSntp, SyncStatus};
use esp_idf_svc::wifi::{AuthMethod, ClientConfiguration, Configuration, EspWifi};

use crate::proto;

const POLL_INTERVAL_MS: u64 = 200;
const INITIAL_RETRY_MS: u64 = 2_000;
const MAX_RETRY_MS: u64 = 30_000;

pub struct WifiService {
    wifi: Option<EspWifi<'static>>,
    init_error: Option<String>,
    ssid: String,
    /// 是否配置了凭据并希望保持连接
    enabled: bool,
    connected: bool,
    ip: String,
    gateway: String,
    rssi: Option<i32>,
    last_poll_ms: u64,
    next_attempt_ms: u64,
    retry_delay_ms: u64,
    sntp: Option<EspSntp<'static>>,
    sntp_synced: bool,
}

impl WifiService {
    /// 初始化 Wi-Fi 驱动；若提供了 SSID 则立即套用凭据，实际连接由 `tick()` 驱动。
    ///
    /// 驱动初始化失败不会阻止固件启动，错误信息会记录在状态里。
    pub fn new<M: WifiModemPeripheral + 'static>(
        modem: M,
        sysloop: EspSystemEventLoop,
        nvs: Option<EspDefaultNvsPartition>,
        ssid: &str,
        password: &str,
    ) -> Self {
        let mut svc = Self {
            wifi: None,
            init_error: None,
            ssid: String::new(),
            enabled: false,
            connected: false,
            ip: String::new(),
            gateway: String::new(),
            rssi: None,
            last_poll_ms: 0,
            next_attempt_ms: 0,
            retry_delay_ms: INITIAL_RETRY_MS,
            sntp: None,
            sntp_synced: false,
        };

        match EspWifi::new(modem, sysloop, nvs) {
            Ok(wifi) => svc.wifi = Some(wifi),
            Err(e) => {
                log::error!("Wi-Fi 初始化失败: {e}");
                svc.init_error = Some(format!("{e}"));
                return svc;
            }
        }

        if !ssid.is_empty() {
            if let Err(e) = svc.set_credentials(ssid, password) {
                log::error!("Wi-Fi 配置失败: {e}");
                svc.init_error = Some(e);
            }
        }
        svc
    }

    /// 应用新的 SSID / 密码并安排立即重连（不会等待连接结果）。
    pub fn set_credentials(&mut self, ssid: &str, password: &str) -> Result<(), String> {
        if self.wifi.is_none() {
            return Err(self
                .init_error
                .clone()
                .unwrap_or_else(|| "Wi-Fi 不可用".to_string()));
        }
        if ssid.is_empty() {
            return Err("SSID 不能为空".to_string());
        }

        let mut conf = ClientConfiguration::default();
        conf.ssid = ssid
            .try_into()
            .map_err(|_| "SSID 过长（最多 32 字节）".to_string())?;
        conf.password = password
            .try_into()
            .map_err(|_| "密码过长（最多 64 字节）".to_string())?;
        conf.auth_method = if password.is_empty() {
            AuthMethod::None
        } else {
            AuthMethod::WPA2Personal
        };

        let wifi = self.wifi.as_mut().unwrap();
        let _ = wifi.disconnect();
        wifi.set_configuration(&Configuration::Client(conf))
            .map_err(|e| format!("设置 Wi-Fi 配置失败: {e}"))?;
        if !wifi.is_started().unwrap_or(false) {
            wifi.start().map_err(|e| format!("启动 Wi-Fi 失败: {e}"))?;
        }

        self.ssid = ssid.to_owned();
        self.enabled = true;
        self.connected = false;
        self.ip.clear();
        self.gateway.clear();
        self.rssi = None;
        self.retry_delay_ms = INITIAL_RETRY_MS;
        self.next_attempt_ms = 0;
        self.last_poll_ms = 0;
        Ok(())
    }

    /// 清除凭据并断开连接。
    pub fn clear_credentials(&mut self) {
        if let Some(wifi) = self.wifi.as_mut() {
            let _ = wifi.disconnect();
            if wifi.is_started().unwrap_or(false) {
                let _ = wifi.stop();
            }
        }
        self.enabled = false;
        self.connected = false;
        self.ssid.clear();
        self.ip.clear();
        self.gateway.clear();
        self.rssi = None;
        // 释放 SNTP 实例（Drop 会停止 SNTP 服务）
        self.sntp = None;
        self.sntp_synced = false;
    }

    /// 强制重连。
    pub fn reconnect(&mut self) -> Result<(), String> {
        if self.wifi.is_none() {
            return Err(self
                .init_error
                .clone()
                .unwrap_or_else(|| "Wi-Fi 不可用".to_string()));
        }
        if !self.enabled {
            return Err("未配置 Wi-Fi，请先执行 WIFI SET".to_string());
        }
        if let Some(wifi) = self.wifi.as_mut() {
            let _ = wifi.disconnect();
        }
        self.connected = false;
        self.ip.clear();
        self.gateway.clear();
        self.rssi = None;
        self.retry_delay_ms = INITIAL_RETRY_MS;
        self.next_attempt_ms = 0;
        self.last_poll_ms = 0;
        Ok(())
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }

    pub fn state_str(&self) -> &'static str {
        if self.init_error.is_some() {
            "error"
        } else if self.wifi.is_none() {
            "unavailable"
        } else if self.connected {
            "connected"
        } else if self.enabled {
            "connecting"
        } else {
            "disabled"
        }
    }

    /// 主循环周期调用：采样连接状态，处理断线事件与重连退避。
    pub fn tick(&mut self, now_ms: u64) {
        if self.wifi.is_none() {
            return;
        }
        if now_ms.saturating_sub(self.last_poll_ms) < POLL_INTERVAL_MS {
            return;
        }
        self.last_poll_ms = now_ms;

        let connected_now = {
            let wifi = self.wifi.as_ref().unwrap();
            wifi.is_connected().unwrap_or(false) && wifi.sta_netif().is_up().unwrap_or(false)
        };

        if connected_now {
            if !self.connected {
                self.connected = true;
                let wifi = self.wifi.as_mut().unwrap();
                if let Ok(info) = wifi.sta_netif().get_ip_info() {
                    self.ip = info.ip.to_string();
                    self.gateway = info.subnet.gateway.to_string();
                }
                self.rssi = wifi.get_rssi().ok();
                self.retry_delay_ms = INITIAL_RETRY_MS;
                self.next_attempt_ms = 0;

                let kv = format!("ssid={} ip={} gw={}", self.ssid, self.ip, self.gateway);
                log::info!("Wi-Fi 已连接 {kv}");
                proto::emit_event("WIFI_CONNECTED", &kv);

                // 时间同步：HTTPS OTA 校验证书需要正确的系统时间
                if self.sntp.is_none() {
                    match EspSntp::new_default() {
                        Ok(sntp) => {
                            self.sntp = Some(sntp);
                            log::info!("SNTP 已启动");
                        }
                        Err(e) => log::warn!("SNTP 启动失败: {e}"),
                    }
                }
            } else if self.rssi.is_none() {
                self.rssi = self.wifi.as_ref().unwrap().get_rssi().ok();
            }

            if !self.sntp_synced {
                if let Some(sntp) = self.sntp.as_ref() {
                    if sntp.get_sync_status() == SyncStatus::Completed {
                        self.sntp_synced = true;
                        log::info!("SNTP 时间同步完成");
                    }
                }
            }
        } else {
            if self.connected {
                self.connected = false;
                self.ip.clear();
                self.gateway.clear();
                self.rssi = None;
                log::warn!("Wi-Fi 断开 ssid={}", self.ssid);
                proto::emit_event("WIFI_DISCONNECTED", &format!("ssid={}", self.ssid));
                self.next_attempt_ms = now_ms + self.retry_delay_ms;
                self.retry_delay_ms = (self.retry_delay_ms * 2).min(MAX_RETRY_MS);
            }

            if self.enabled && now_ms >= self.next_attempt_ms {
                let wifi = self.wifi.as_mut().unwrap();
                match wifi.connect() {
                    Ok(()) => log::info!("Wi-Fi 正在连接 ssid={}", self.ssid),
                    Err(e) => log::debug!("esp_wifi_connect: {e}"),
                }
                self.next_attempt_ms = now_ms + self.retry_delay_ms;
                self.retry_delay_ms = (self.retry_delay_ms * 2).min(MAX_RETRY_MS);
            }
        }
    }

    /// 供 STATUS / WIFI STATUS 使用的 `k=v` 片段。
    pub fn status_kv(&self) -> String {
        let mut s = format!("state={}", self.state_str());
        if self.init_error.is_some() {
            s.push_str(" error=true");
        }
        if !self.ssid.is_empty() {
            s.push_str(&format!(" ssid={}", self.ssid));
        }
        if self.connected {
            s.push_str(&format!(" ip={} gw={}", self.ip, self.gateway));
            if let Some(rssi) = self.rssi {
                s.push_str(&format!(" rssi={rssi}"));
            }
            s.push_str(if self.sntp_synced {
                " sntp=synced"
            } else {
                " sntp=syncing"
            });
        }
        s
    }
}
