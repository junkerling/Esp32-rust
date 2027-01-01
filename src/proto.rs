//! 串口行协议：通过控制台串口（UART0，经 stdin/stdout）收发文本命令。
//!
//! 协议格式：
//! - 请求：一行一条命令，`<命令> [参数...]`，以 `\n` 结尾（`\r\n` 兼容），不区分命令大小写。
//! - 响应：以 `@` 开头，日志行则是 ESP-IDF 默认格式（`I (123) tag: ...`），宿主按 `@` 过滤即可。
//!   - 成功：`@OK <CMD> [k=v ...]`
//!   - 失败：`@ERR <CODE> <message>`
//!   - 事件：`@EVT <NAME> [k=v ...]`
//!   - 帮助：若干 `@HELP <用法>` 行，最后以 `@OK HELP end` 结束

use std::io::{BufRead, Write};
use std::sync::mpsc::Sender;
use std::time::Duration;

/// 单行最大长度（字节）
pub const MAX_LINE: usize = 240;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Ping,
    Status,
    Help,
    Reboot,
    LedOn,
    LedOff,
    LedBlink { half_ms: u32 },
    LedStatus,
    WifiStatus,
    WifiSet { ssid: String, password: String },
    WifiClear,
    WifiReconnect,
    CfgShow,
    CfgLed { gpio: u8, active_low: bool },
    Ota { url: String },
    OtaStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    Unknown(String),
    Args(String),
}

/// 写一行到 stdout 并立即刷新。
pub fn emit(line: &str) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

pub fn flush() {
    let _ = std::io::stdout().flush();
}

pub fn ok(cmd: &str, kv: &str) {
    if kv.is_empty() {
        emit(&format!("@OK {cmd}"));
    } else {
        emit(&format!("@OK {cmd} {kv}"));
    }
}

pub fn err(code: &str, msg: &str) {
    // 保证响应始终是单行
    let msg = msg.replace(['\r', '\n'], " ");
    emit(&format!("@ERR {code} {msg}"));
}

pub fn emit_event(name: &str, kv: &str) {
    if kv.is_empty() {
        emit(&format!("@EVT {name}"));
    } else {
        emit(&format!("@EVT {name} {kv}"));
    }
}

pub fn print_help() {
    for line in [
        "PING                          -> @OK PONG uptime_ms=<ms>",
        "STATUS                        -> 设备状态（芯片/版本/堆/LED/Wi-Fi）",
        "LED ON | OFF | STATUS         -> 控制 LED",
        "LED BLINK [half_ms]           -> 闪烁，半周期默认 500ms（20..60000）",
        "WIFI STATUS                   -> Wi-Fi 状态",
        "WIFI SET <ssid> <password>    -> 保存并连接（密码为 - 表示开放网络，可省略）",
        "WIFI CLEAR                    -> 清除保存的凭据并断开",
        "WIFI RECONNECT                -> 断开并立即重连",
        "CFG                           -> 查看当前配置",
        "CFG LED <gpio> <high|low>     -> 运行期切换 LED 引脚/极性并保存",
        "OTA STATUS                    -> 查看 OTA 槽位",
        "OTA <url>                     -> 从 HTTP(S) URL 下载固件并升级（完成后自动重启）",
        "REBOOT                        -> 重启",
        "HELP                          -> 本帮助",
    ] {
        emit(&format!("@HELP {line}"));
    }
    ok("HELP", "end");
}

/// 解析一行命令。
pub fn parse(line: &str) -> Result<Command, ParseError> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let Some(&head) = tokens.first() else {
        return Err(ParseError::Args("空命令".into()));
    };
    let args = &tokens[1..];

    match head.to_ascii_uppercase().as_str() {
        "PING" => {
            if !args.is_empty() {
                return Err(ParseError::Args("PING 不接受参数".into()));
            }
            Ok(Command::Ping)
        }
        "STATUS" => {
            if !args.is_empty() {
                return Err(ParseError::Args("STATUS 不接受参数".into()));
            }
            Ok(Command::Status)
        }
        "HELP" => {
            if !args.is_empty() {
                return Err(ParseError::Args("HELP 不接受参数".into()));
            }
            Ok(Command::Help)
        }
        "REBOOT" => {
            if !args.is_empty() {
                return Err(ParseError::Args("REBOOT 不接受参数".into()));
            }
            Ok(Command::Reboot)
        }
        "LED" => {
            let sub = *args
                .first()
                .ok_or_else(|| ParseError::Args("LED 需要子命令: ON|OFF|BLINK|STATUS".into()))?;
            let rest = &args[1..];
            match sub.to_ascii_uppercase().as_str() {
                "ON" => {
                    if !rest.is_empty() {
                        return Err(ParseError::Args("LED ON 不接受参数".into()));
                    }
                    Ok(Command::LedOn)
                }
                "OFF" => {
                    if !rest.is_empty() {
                        return Err(ParseError::Args("LED OFF 不接受参数".into()));
                    }
                    Ok(Command::LedOff)
                }
                "STATUS" => {
                    if !rest.is_empty() {
                        return Err(ParseError::Args("LED STATUS 不接受参数".into()));
                    }
                    Ok(Command::LedStatus)
                }
                "BLINK" => {
                    if rest.len() > 1 {
                        return Err(ParseError::Args("LED BLINK [half_ms]".into()));
                    }
                    let half_ms = match rest.first() {
                        Some(v) => v
                            .parse::<u32>()
                            .map_err(|_| ParseError::Args(format!("无效的半周期: {v}")))?,
                        None => 500,
                    };
                    if !(20..=60_000).contains(&half_ms) {
                        return Err(ParseError::Args("half_ms 范围 20..60000".into()));
                    }
                    Ok(Command::LedBlink { half_ms })
                }
                other => Err(ParseError::Args(format!("未知 LED 子命令: {other}"))),
            }
        }
        "WIFI" => {
            let sub = *args.first().ok_or_else(|| {
                ParseError::Args("WIFI 需要子命令: STATUS|SET|CLEAR|RECONNECT".into())
            })?;
            let rest = &args[1..];
            match sub.to_ascii_uppercase().as_str() {
                "STATUS" => {
                    if !rest.is_empty() {
                        return Err(ParseError::Args("WIFI STATUS 不接受参数".into()));
                    }
                    Ok(Command::WifiStatus)
                }
                "CLEAR" => {
                    if !rest.is_empty() {
                        return Err(ParseError::Args("WIFI CLEAR 不接受参数".into()));
                    }
                    Ok(Command::WifiClear)
                }
                "RECONNECT" => {
                    if !rest.is_empty() {
                        return Err(ParseError::Args("WIFI RECONNECT 不接受参数".into()));
                    }
                    Ok(Command::WifiReconnect)
                }
                "SET" => {
                    let ssid = *rest
                        .first()
                        .ok_or_else(|| ParseError::Args("用法: WIFI SET <ssid> [password]".into()))?;
                    if rest.len() > 2 {
                        return Err(ParseError::Args(
                            "SSID/密码不能含空格，参数过多".into(),
                        ));
                    }
                    let password = match rest.get(1) {
                        Some(&"-") | None => String::new(),
                        Some(p) => (*p).to_string(),
                    };
                    if ssid.len() > 32 {
                        return Err(ParseError::Args("SSID 过长（最多 32 字节）".into()));
                    }
                    if password.len() > 64 {
                        return Err(ParseError::Args("密码过长（最多 64 字节）".into()));
                    }
                    Ok(Command::WifiSet {
                        ssid: (*ssid).to_string(),
                        password,
                    })
                }
                other => Err(ParseError::Args(format!("未知 WIFI 子命令: {other}"))),
            }
        }
        "CFG" => {
            if args.is_empty() {
                return Ok(Command::CfgShow);
            }
            match args[0].to_ascii_uppercase().as_str() {
                "LED" => {
                    if args.len() != 3 {
                        return Err(ParseError::Args(
                            "用法: CFG LED <gpio> <high|low>".into(),
                        ));
                    }
                    let gpio = args[1]
                        .parse::<u8>()
                        .map_err(|_| ParseError::Args(format!("无效的 GPIO: {}", args[1])))?;
                    if gpio > crate::led::MAX_GPIO {
                        return Err(ParseError::Args(format!(
                            "GPIO 范围 0..{}",
                            crate::led::MAX_GPIO
                        )));
                    }
                    let active_low = match args[2].to_ascii_lowercase().as_str() {
                        "high" | "active_high" | "1" => false,
                        "low" | "active_low" | "0" => true,
                        other => {
                            return Err(ParseError::Args(format!(
                                "极性应为 high 或 low，得到 {other}"
                            )))
                        }
                    };
                    Ok(Command::CfgLed { gpio, active_low })
                }
                other => Err(ParseError::Args(format!("未知 CFG 子命令: {other}"))),
            }
        }
        "OTA" => {
            let Some(&first) = args.first() else {
                return Err(ParseError::Args(
                    "用法: OTA <http(s)://...> 或 OTA STATUS".into(),
                ));
            };
            if args.len() == 1 && first.eq_ignore_ascii_case("STATUS") {
                return Ok(Command::OtaStatus);
            }
            if args.len() != 1 {
                return Err(ParseError::Args("OTA URL 不能包含空格".into()));
            }
            if !(first.starts_with("http://") || first.starts_with("https://")) {
                return Err(ParseError::Args(
                    "OTA URL 必须以 http:// 或 https:// 开头".into(),
                ));
            }
            Ok(Command::Ota {
                url: first.to_string(),
            })
        }
        other => Err(ParseError::Unknown(other.to_string())),
    }
}

/// 启动串口读取线程：从 stdin 逐行读取并发送到主线程。
///
/// 读取线程只做搬运，不做解析与打印；所有响应都由主线程输出，避免交错。
pub fn spawn_serial_reader(tx: Sender<String>) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("serial-rx".into())
        .stack_size(8192)
        .spawn(move || {
            let stdin = std::io::stdin();
            let mut reader = stdin.lock();
            let mut raw: Vec<u8> = Vec::with_capacity(128);
            loop {
                raw.clear();
                match reader.read_until(b'\n', &mut raw) {
                    Ok(0) => break, // stdin 结束
                    Ok(_) => {
                        while matches!(raw.last(), Some(b'\n' | b'\r')) {
                            raw.pop();
                        }
                        let line = String::from_utf8_lossy(&raw).into_owned();
                        if tx.send(line).is_err() {
                            break;
                        }
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(50)),
                }
            }
        })
        .map(|_| ())
}
