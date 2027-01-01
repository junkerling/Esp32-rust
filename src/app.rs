//! 应用逻辑：持有 LED / Wi-Fi / 配置，分发串口命令并驱动周期任务。

use std::time::Duration;

use esp_idf_svc::hal::reset;
use esp_idf_svc::nvs::EspDefaultNvs;
use esp_idf_svc::ota::{EspOta, Slot};
use esp_idf_svc::sys::EspError;

use crate::config::{self, Settings};
use crate::led::{Led, LedMode};
use crate::ota;
use crate::proto::{self, Command, ParseError};
use crate::util;
use crate::wifi::WifiService;

pub struct App {
    settings: Settings,
    nvs: Option<EspDefaultNvs>,
    led: Led,
    wifi: WifiService,
    #[allow(dead_code)]
    boot_ms: u64,
}

impl App {
    pub fn new(
        settings: Settings,
        nvs: Option<EspDefaultNvs>,
        led: Led,
        wifi: WifiService,
        boot_ms: u64,
    ) -> Self {
        Self {
            settings,
            nvs,
            led,
            wifi,
            boot_ms,
        }
    }

    /// 周期任务：LED 输出、Wi-Fi 状态机。
    pub fn tick(&mut self, now_ms: u64) {
        self.led.tick(now_ms);
        self.wifi.tick(now_ms);
    }

    /// 处理一行串口输入。
    pub fn handle_line(&mut self, line: &str, now_ms: u64) {
        if line.trim().is_empty() {
            return;
        }
        if line.len() > proto::MAX_LINE {
            proto::err(
                "LINE_TOO_LONG",
                &format!("最多 {} 字节", proto::MAX_LINE),
            );
            return;
        }
        match proto::parse(line) {
            Ok(cmd) => self.exec(cmd, now_ms),
            Err(ParseError::Unknown(word)) => {
                proto::err("BADCMD", &format!("未知命令 {word}（可输入 HELP）"))
            }
            Err(ParseError::Args(msg)) => proto::err("ARGS", &msg),
        }
    }

    fn exec(&mut self, cmd: Command, now_ms: u64) {
        match cmd {
            Command::Ping => proto::ok("PONG", &format!("uptime_ms={now_ms}")),

            Command::Help => proto::print_help(),

            Command::Status => self.cmd_status(now_ms),

            Command::Reboot => {
                proto::ok("REBOOT", "rebooting=true");
                proto::flush();
                std::thread::sleep(Duration::from_millis(100));
                reset::restart();
            }

            Command::LedOn => {
                self.led.set_mode(LedMode::On, now_ms);
                proto::ok("LED", &self.led.status_kv());
            }
            Command::LedOff => {
                self.led.set_mode(LedMode::Off, now_ms);
                proto::ok("LED", &self.led.status_kv());
            }
            Command::LedBlink { half_ms } => {
                self.led.set_mode(LedMode::Blink { half_ms }, now_ms);
                proto::ok("LED", &self.led.status_kv());
            }
            Command::LedStatus => proto::ok("LED", &self.led.status_kv()),

            Command::WifiStatus => proto::ok("WIFI", &self.wifi.status_kv()),
            Command::WifiSet { ssid, password } => self.cmd_wifi_set(&ssid, &password),
            Command::WifiClear => self.cmd_wifi_clear(),
            Command::WifiReconnect => match self.wifi.reconnect() {
                Ok(()) => proto::ok("WIFI", "reconnecting=true"),
                Err(e) => proto::err("WIFI", &e),
            },

            Command::CfgShow => {
                let mut kv = format!(
                    "led_gpio={} led_active_low={} wifi_configured={}",
                    self.settings.led_gpio,
                    self.settings.led_active_low,
                    !self.settings.wifi_ssid.is_empty()
                );
                if !self.settings.wifi_ssid.is_empty() {
                    kv.push_str(&format!(" wifi_ssid={}", self.settings.wifi_ssid));
                }
                if !self.settings.ota_url.is_empty() {
                    kv.push_str(&format!(" ota_url={}", self.settings.ota_url));
                }
                proto::ok("CFG", &kv);
            }
            Command::CfgLed { gpio, active_low } => self.cmd_cfg_led(gpio, active_low, now_ms),

            Command::OtaStatus => self.cmd_ota_status(),
            Command::Ota { url } => self.cmd_ota(&url),
        }
    }

    fn cmd_status(&self, now_ms: u64) {
        let mut kv = format!(
            "chip={} app={} version={} idf={} uptime_ms={} heap_free={} led={} led_gpio={} led_active_low={}",
            option_env!("MCU").unwrap_or("unknown"),
            option_env!("CARGO_BIN_NAME").unwrap_or("esp32-rust"),
            env!("CARGO_PKG_VERSION"),
            util::idf_version(),
            now_ms,
            util::heap_free(),
            self.led.mode().name(),
            self.led.gpio(),
            self.led.active_low(),
        );
        kv.push(' ');
        kv.push_str(&self.wifi.status_kv());
        proto::ok("STATUS", &kv);
    }

    fn cmd_wifi_set(&mut self, ssid: &str, password: &str) {
        if let Err(e) = config::save_wifi(self.nvs.as_ref(), ssid, password) {
            proto::err("STORAGE", &e);
            return;
        }
        self.settings.wifi_ssid = ssid.to_string();
        self.settings.wifi_pass = password.to_string();

        match self.wifi.set_credentials(ssid, password) {
            Ok(()) => proto::ok(
                "WIFI",
                &format!("saved=true ssid={ssid} state={}", self.wifi.state_str()),
            ),
            Err(e) => proto::err("WIFI", &format!("{e}（凭据已保存）")),
        }
    }

    fn cmd_wifi_clear(&mut self) {
        if let Err(e) = config::clear_wifi(self.nvs.as_ref()) {
            proto::err("STORAGE", &e);
            return;
        }
        self.settings.wifi_ssid.clear();
        self.settings.wifi_pass.clear();
        self.wifi.clear_credentials();
        proto::ok("WIFI", "cleared=true state=disabled");
    }

    fn cmd_cfg_led(&mut self, gpio: u8, active_low: bool, now_ms: u64) {
        // 先实际切换引脚，成功后才持久化，避免把无效配置写入 NVS
        if let Err(e) = self.led.rebind(gpio, active_low, now_ms) {
            proto::err("IO", &format!("LED 切换失败: {e}"));
            return;
        }
        match config::save_led(self.nvs.as_ref(), gpio, active_low) {
            Ok(()) => {
                self.settings.led_gpio = gpio;
                self.settings.led_active_low = active_low;
                proto::ok("CFG", &format!("led_gpio={gpio} led_active_low={active_low} saved=true"));
            }
            Err(e) => proto::err(
                "STORAGE",
                &format!("{e}（已运行期生效，但未保存）"),
            ),
        }
    }

    fn cmd_ota_status(&self) {
        let ota = match EspOta::new() {
            Ok(ota) => ota,
            Err(e) => {
                proto::err("OTA", &format!("OTA 初始化失败: {e}"));
                return;
            }
        };
        let running = slot_label(ota.get_running_slot());
        let boot = slot_label(ota.get_boot_slot());
        let update = slot_label(ota.get_update_slot());
        proto::ok(
            "OTA",
            &format!("running={running} boot={boot} update={update}"),
        );
    }

    fn cmd_ota(&mut self, url: &str) {
        if !self.wifi.is_connected() {
            proto::err("STATE", "Wi-Fi 未连接，无法 OTA");
            return;
        }
        log::info!("开始 OTA: {url}");
        proto::emit_event("OTA_START", &format!("url={url}"));
        match ota::update_from_url(url) {
            Ok(()) => {
                self.settings.ota_url = url.to_string();
                proto::ok("OTA", "complete=true rebooting=true");
                proto::flush();
                log::info!("OTA 完成，准备重启");
                std::thread::sleep(Duration::from_millis(200));
                reset::restart();
            }
            Err(e) => {
                log::error!("OTA 失败: {e}");
                proto::err("OTA", &e);
            }
        }
    }
}

fn slot_label(slot: Result<Slot, EspError>) -> String {
    match slot {
        Ok(slot) => format!("{}:{:?}", slot.label.as_str(), slot.state),
        Err(_) => "none".to_string(),
    }
}
