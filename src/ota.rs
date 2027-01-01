//! HTTP(S) OTA 升级：从 URL 下载固件流并写入非活动 OTA 分区。
//!
//! 使用 `esp-idf-svc` 的 `EspHttpConnection` 做流式下载、`EspOta` 写入 flash，
//! 不经过 `esp_https_ota` 组件，因此支持任意 HTTP(S) 服务器与进度上报。
//! 升级完成后由调用方重启设备；新固件首次启动时在 `main` 中标记为有效。

use std::time::Duration;

use esp_idf_svc::http::client::{Configuration as HttpConfiguration, EspHttpConnection};
use esp_idf_svc::http::Method;
use esp_idf_svc::ota::EspOta;

use crate::proto;

const READ_BUF_SIZE: usize = 4096;
/// Content-Length 未知时，每写入这么多字节上报一次进度
const PROGRESS_STEP_UNKNOWN: usize = 256 * 1024;

fn emit_progress(pct: Option<u32>, written: usize, total: Option<usize>) {
    let mut kv = String::new();
    if let Some(p) = pct {
        kv.push_str(&format!("pct={p} "));
    }
    kv.push_str(&format!("written={written}"));
    if let Some(t) = total {
        kv.push_str(&format!(" total={t}"));
    }
    proto::emit_event("OTA_PROGRESS", &kv);
}

/// 下载 `url` 处的固件并写入下一个 OTA 分区。成功返回 `Ok(())`（此时尚未重启）。
pub fn update_from_url(url: &str) -> Result<(), String> {
    let mut ota = EspOta::new().map_err(|e| format!("OTA 初始化失败: {e}"))?;

    let use_tls = url.starts_with("https://");
    let http_config = HttpConfiguration {
        buffer_size: Some(8192),
        buffer_size_tx: Some(1024),
        timeout: Some(Duration::from_secs(30)),
        // HTTPS 使用 ESP-IDF 内置根证书包校验证书（需系统时间正确，连接 Wi-Fi 后 SNTP 会自动对时）
        crt_bundle_attach: if use_tls {
            Some(esp_idf_svc::sys::esp_crt_bundle_attach)
        } else {
            None
        },
        ..Default::default()
    };

    let mut http =
        EspHttpConnection::new(&http_config).map_err(|e| format!("HTTP 初始化失败: {e}"))?;
    http.initiate_request(Method::Get, url, &[])
        .map_err(|e| format!("HTTP 请求失败: {e}"))?;
    http.initiate_response()
        .map_err(|e| format!("HTTP 响应失败: {e}"))?;

    let status = http.status();
    if status != 200 {
        return Err(format!("HTTP 状态码异常: {status}"));
    }

    let total: Option<usize> = http
        .header("Content-Length")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&len| len > 0);

    let mut update = match total {
        Some(len) => ota
            .initiate_update_with_known_size(len)
            .map_err(|e| format!("启动 OTA 失败: {e}"))?,
        None => ota
            .initiate_update()
            .map_err(|e| format!("启动 OTA 失败: {e}"))?,
    };

    let mut buf = vec![0u8; READ_BUF_SIZE];
    let mut written: usize = 0;
    let mut last_pct: u32 = 0;

    loop {
        let n = match http.read(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                let _ = update.abort();
                return Err(format!("下载失败: {e}"));
            }
        };
        if n == 0 {
            break;
        }
        if let Err(e) = update.write(&buf[..n]) {
            let _ = update.abort();
            return Err(format!("写入 flash 失败: {e}"));
        }
        let prev = written;
        written += n;

        match total {
            Some(len) => {
                let pct = ((written as u64 * 100) / (len as u64)) as u32;
                if pct != last_pct && (pct >= last_pct + 10 || pct == 100) {
                    last_pct = pct;
                    emit_progress(Some(pct), written, Some(len));
                }
            }
            None => {
                if prev / PROGRESS_STEP_UNKNOWN != written / PROGRESS_STEP_UNKNOWN {
                    emit_progress(None, written, None);
                }
            }
        }
    }

    if let Some(len) = total {
        if written != len {
            let _ = update.abort();
            return Err(format!("下载不完整: 已写入 {written} 字节，应为 {len} 字节"));
        }
    }
    if written == 0 {
        let _ = update.abort();
        return Err("下载内容为空".to_string());
    }

    update
        .complete()
        .map_err(|e| format!("完成 OTA 失败: {e}"))?;
    Ok(())
}
