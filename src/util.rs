//! 通用工具：单调时钟、ESP-IDF 版本、堆信息。

use std::ffi::CStr;

/// 自启动以来的毫秒数（基于 esp_timer，单调递增）。
pub fn now_ms() -> u64 {
    (unsafe { esp_idf_svc::sys::esp_timer_get_time() } / 1000) as u64
}

/// ESP-IDF 版本字符串，例如 `v5.5.5`。
pub fn idf_version() -> String {
    // SAFETY: esp_get_idf_version 返回指向静态只读字符串的合法指针
    unsafe { CStr::from_ptr(esp_idf_svc::sys::esp_get_idf_version()) }
        .to_string_lossy()
        .into_owned()
}

/// 当前空闲堆大小（字节）。
pub fn heap_free() -> u32 {
    unsafe { esp_idf_svc::sys::esp_get_free_heap_size() }
}
