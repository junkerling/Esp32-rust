//! 运行时配置。
//!
//! 默认值来自编译期环境变量（`WIFI_SSID` / `WIFI_PASSWORD` / `LED_GPIO` /
//! `LED_ACTIVE_LOW` / `OTA_URL`），运行中可通过串口命令修改并写入 NVS；
//! 上电时 NVS 中保存的值优先于编译期默认值。

use esp_idf_svc::nvs::EspDefaultNvs;
use esp_idf_svc::sys::EspError;

pub const NVS_NAMESPACE: &str = "esp32rust";

const KEY_WIFI_SSID: &str = "wifi_ssid";
const KEY_WIFI_PASS: &str = "wifi_pass";
const KEY_LED_GPIO: &str = "led_gpio";
const KEY_LED_ACTIVE_LOW: &str = "led_active_low";
const KEY_OTA_URL: &str = "ota_url";

/// 设备配置（内存副本）。
#[derive(Clone, Debug)]
pub struct Settings {
    pub wifi_ssid: String,
    pub wifi_pass: String,
    pub led_gpio: u8,
    pub led_active_low: bool,
    pub ota_url: String,
}

impl Settings {
    /// 从编译期环境变量读取默认配置。
    ///
    /// 这些值会被编译进固件（`option_env!`），修改后需要重新编译；
    /// 环境变量变化时 cargo 会自动触发重编。
    pub fn from_build_env() -> Self {
        let led_gpio = option_env!("LED_GPIO")
            .and_then(|v| v.parse::<u8>().ok())
            .unwrap_or(2);
        let led_active_low = matches!(
            option_env!("LED_ACTIVE_LOW"),
            Some("1") | Some("true") | Some("TRUE") | Some("yes") | Some("on")
        );
        Self {
            wifi_ssid: option_env!("WIFI_SSID").unwrap_or("").to_string(),
            wifi_pass: option_env!("WIFI_PASSWORD").unwrap_or("").to_string(),
            led_gpio,
            led_active_low,
            ota_url: option_env!("OTA_URL").unwrap_or("").to_string(),
        }
    }
}

fn map_err(e: EspError) -> String {
    format!("NVS 错误: {e}")
}

fn get_string(nvs: &EspDefaultNvs, key: &str) -> Option<String> {
    let mut buf = [0u8; 256];
    match nvs.get_str(key, &mut buf) {
        Ok(Some(s)) => Some(s.to_owned()),
        Ok(None) => None,
        Err(e) => {
            log::warn!("读取 NVS 键 {key} 失败: {e}");
            None
        }
    }
}

/// 读取配置：编译期默认值 + NVS 覆盖。
pub fn load(nvs: Option<&EspDefaultNvs>) -> Settings {
    let mut settings = Settings::from_build_env();
    let Some(nvs) = nvs else {
        return settings;
    };

    if let Some(v) = get_string(nvs, KEY_WIFI_SSID) {
        settings.wifi_ssid = v;
    }
    if let Some(v) = get_string(nvs, KEY_WIFI_PASS) {
        settings.wifi_pass = v;
    }
    if let Some(v) = get_string(nvs, KEY_OTA_URL) {
        settings.ota_url = v;
    }
    match nvs.get_u8(KEY_LED_GPIO) {
        Ok(Some(v)) => settings.led_gpio = v,
        Ok(None) => {}
        Err(e) => log::warn!("读取 NVS 键 {KEY_LED_GPIO} 失败: {e}"),
    }
    match nvs.get_u8(KEY_LED_ACTIVE_LOW) {
        Ok(Some(v)) => settings.led_active_low = v != 0,
        Ok(None) => {}
        Err(e) => log::warn!("读取 NVS 键 {KEY_LED_ACTIVE_LOW} 失败: {e}"),
    }

    settings
}

/// 保存 Wi-Fi 凭据到 NVS。
pub fn save_wifi(nvs: Option<&EspDefaultNvs>, ssid: &str, password: &str) -> Result<(), String> {
    let nvs = nvs.ok_or_else(|| "NVS 不可用（初始化失败）".to_string())?;
    nvs.set_str(KEY_WIFI_SSID, ssid).map_err(map_err)?;
    nvs.set_str(KEY_WIFI_PASS, password).map_err(map_err)?;
    Ok(())
}

/// 清除 NVS 中保存的 Wi-Fi 凭据。
pub fn clear_wifi(nvs: Option<&EspDefaultNvs>) -> Result<(), String> {
    let nvs = nvs.ok_or_else(|| "NVS 不可用（初始化失败）".to_string())?;
    for key in [KEY_WIFI_SSID, KEY_WIFI_PASS] {
        nvs.remove(key).map_err(map_err)?;
    }
    Ok(())
}

/// 保存 LED 配置到 NVS。
pub fn save_led(
    nvs: Option<&EspDefaultNvs>,
    gpio: u8,
    active_low: bool,
) -> Result<(), String> {
    let nvs = nvs.ok_or_else(|| "NVS 不可用（初始化失败）".to_string())?;
    nvs.set_u8(KEY_LED_GPIO, gpio).map_err(map_err)?;
    nvs.set_u8(KEY_LED_ACTIVE_LOW, u8::from(active_low))
        .map_err(map_err)?;
    Ok(())
}

/// 保存 OTA URL 到 NVS（预留给将来的命令使用）。
#[allow(dead_code)]
pub fn save_ota_url(nvs: Option<&EspDefaultNvs>, url: &str) -> Result<(), String> {
    let nvs = nvs.ok_or_else(|| "NVS 不可用（初始化失败）".to_string())?;
    nvs.set_str(KEY_OTA_URL, url).map_err(map_err)?;
    Ok(())
}
