//! 无 Wi-Fi 芯片（esp32h2 / esp32p4 / esp32s31 等）使用的占位实现，
//! 对外接口与 `wifi.rs` 保持一致，所有 Wi-Fi 操作返回错误。

pub struct WifiService;

impl WifiService {
    pub fn new_unavailable() -> Self {
        Self
    }

    pub fn set_credentials(&mut self, _ssid: &str, _password: &str) -> Result<(), String> {
        Err("当前芯片不支持 Wi-Fi".to_string())
    }

    pub fn clear_credentials(&mut self) {}

    pub fn reconnect(&mut self) -> Result<(), String> {
        Err("当前芯片不支持 Wi-Fi".to_string())
    }

    pub fn is_connected(&self) -> bool {
        false
    }

    pub fn state_str(&self) -> &'static str {
        "unavailable"
    }

    pub fn tick(&mut self, _now_ms: u64) {}

    pub fn status_kv(&self) -> String {
        "state=unavailable".to_string()
    }
}
