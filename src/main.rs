//! ESP32 系列 Rust 固件（ESP-IDF std 路线）。
//!
//! 功能：
//! - Wi-Fi STA 联网：编译期或串口配置凭据、断线指数退避重连、SNTP 对时
//! - GPIO 点灯：心跳 / 常亮 / 常灭 / 闪烁，可运行期切换引脚与极性
//! - 串口协议：控制台串口（UART0）上的行协议，用于状态查询、控制与 OTA 触发
//! - OTA 升级：HTTP(S) 流式下载写入双 OTA 分区，支持回滚确认
//!
//! 同一份源码支持多款 ESP32 芯片，通过 `scripts/build.sh <chip>` 指定型号。

mod app;
mod config;
mod led;
mod ota;
mod proto;
mod util;

#[cfg(has_wifi)]
mod wifi;
#[cfg(not(has_wifi))]
#[path = "wifi_stub.rs"]
mod wifi;

use std::sync::mpsc;
use std::time::Duration;

// 仅用于启用 embassy-time 的 generic-queue-8 特性（提供链接所需的定时器队列符号）
use embassy_time as _;

use esp_idf_svc::nvs::{EspDefaultNvs, EspDefaultNvsPartition, EspNvs};
use esp_idf_svc::ota::EspOta;

use app::App;
use led::Led;
use util::now_ms;
use wifi::WifiService;

fn main() {
    // 必须调用一次：esp-idf-sys 对运行时的补丁依赖它才能正确链接
    esp_idf_svc::sys::link_patches();

    // 把 `log` crate 接到 ESP-IDF 日志系统，日志经 UART0 输出
    esp_idf_svc::log::EspLogger::initialize_default();

    // ---- NVS：保存 Wi-Fi 凭据、LED 配置等（Wi-Fi 驱动同样依赖 NVS） ----
    let nvs_partition = match EspDefaultNvsPartition::take() {
        Ok(p) => Some(p),
        Err(e) => {
            log::error!("NVS 分区初始化失败: {e}");
            None
        }
    };
    let nvs: Option<EspDefaultNvs> = nvs_partition.as_ref().and_then(|p| {
        match EspNvs::new(p.clone(), config::NVS_NAMESPACE, true) {
            Ok(n) => Some(n),
            Err(e) => {
                log::error!("打开 NVS 命名空间失败: {e}");
                None
            }
        }
    });

    // ---- 配置：编译期默认值 + NVS 覆盖 ----
    let settings = config::load(nvs.as_ref());
    let boot_ms = now_ms();

    // ---- LED ----
    let led = match Led::new(settings.led_gpio, settings.led_active_low, boot_ms) {
        Ok(led) => {
            log::info!(
                "LED 已绑定 GPIO{} active_low={}（心跳模式）",
                settings.led_gpio,
                settings.led_active_low
            );
            led
        }
        Err(e) => {
            log::error!("LED 初始化失败（GPIO{}）: {e}", settings.led_gpio);
            Led::unbound(settings.led_gpio, settings.led_active_low, boot_ms)
        }
    };

    // ---- Wi-Fi ----
    #[cfg(has_wifi)]
    let wifi = {
        use esp_idf_svc::eventloop::EspSystemEventLoop;
        use esp_idf_svc::hal::peripherals::Peripherals;

        let peripherals = Peripherals::take().expect("外设已被占用");
        let sysloop = EspSystemEventLoop::take().expect("系统事件循环初始化失败");
        WifiService::new(
            peripherals.modem,
            sysloop,
            nvs_partition.clone(),
            &settings.wifi_ssid,
            &settings.wifi_pass,
        )
    };
    #[cfg(not(has_wifi))]
    let wifi = WifiService::new_unavailable();

    // ---- 串口读取线程：把控制台输入行送给主循环处理 ----
    let (tx, rx) = mpsc::channel::<String>();
    if let Err(e) = proto::spawn_serial_reader(tx) {
        log::error!("启动串口读取线程失败: {e}");
    }

    let mut app = App::new(settings, nvs, led, wifi, boot_ms);

    log::info!(
        "固件启动 chip={} app={} version={} idf={} heap_free={}",
        option_env!("MCU").unwrap_or("unknown"),
        option_env!("CARGO_BIN_NAME").unwrap_or("esp32-rust"),
        env!("CARGO_PKG_VERSION"),
        util::idf_version(),
        util::heap_free()
    );
    proto::emit_event(
        "READY",
        &format!(
            "chip={} version={}",
            option_env!("MCU").unwrap_or("unknown"),
            env!("CARGO_PKG_VERSION")
        ),
    );

    // 初始化完成：若本次运行来自 OTA 升级（启用回滚时），确认新固件有效
    match EspOta::new() {
        Ok(mut ota) => match ota.mark_running_slot_valid() {
            Ok(()) => log::info!("OTA 固件已标记为有效"),
            Err(e) => log::debug!("mark_running_slot_valid: {e}"),
        },
        Err(e) => log::warn!("OTA 初始化失败: {e}"),
    }

    // ---- 主循环：命令处理 + LED / Wi-Fi 周期任务 ----
    loop {
        while let Ok(line) = rx.try_recv() {
            let t = now_ms();
            app.handle_line(&line, t);
        }
        app.tick(now_ms());
        std::thread::sleep(Duration::from_millis(10));
    }
}
