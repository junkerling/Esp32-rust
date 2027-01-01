fn main() {
    // 自定义 cfg：当前芯片是否带 Wi-Fi 射频（esp32h2 / esp32p4 等没有）。
    // 无 Wi-Fi 的芯片会自动编译 wifi_stub.rs，其余功能（LED / 串口 / OTA 触发）照常可用。
    println!("cargo:rustc-check-cfg=cfg(has_wifi)");
    println!("cargo:rerun-if-env-changed=MCU");

    let mcu = std::env::var("MCU").unwrap_or_else(|_| "esp32".to_string());
    let has_wifi = matches!(
        mcu.as_str(),
        "esp32" | "esp32s2" | "esp32s3" | "esp32c2" | "esp32c3" | "esp32c5" | "esp32c6" | "esp32c61"
    );
    if has_wifi {
        println!("cargo:rustc-cfg=has_wifi");
    }

    embuild::espidf::sysenv::output();
}
