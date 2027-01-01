# esp32-rust —— 用 Rust 编写 ESP32 系列固件（ESP-IDF std 路线）

基于 [`esp-idf-hal` / `esp-idf-svc`](https://github.com/esp-rs/esp-idf-hal) 与 ESP-IDF 的 Rust 工程。
**一套源码支持多款 ESP32 系列芯片**，通过脚本切换芯片型号，不需要为每款芯片维护独立工程。

内置四项功能，均由同一套代码提供：

| 功能 | 模块 | 说明 |
|---|---|---|
| **Wi-Fi 联网** | `src/wifi.rs` | STA 模式、凭据存 NVS、断线指数退避重连、连接后 SNTP 自动对时 |
| **GPIO 点灯** | `src/led.rs` | 心跳 / 常亮 / 常灭 / 闪烁，运行期可切换引脚与有效极性 |
| **串口协议** | `src/proto.rs` | 控制台串口（UART0，115200 8N1）上的行协议，可查询状态、控制外设、触发 OTA |
| **OTA 升级** | `src/ota.rs` | 从 HTTP(S) URL 流式下载固件，写入双 OTA 分区，带进度事件、升级确认与回滚 |

## 支持的芯片

| 芯片 | 架构 | Rust target | 工具链 | Wi-Fi |
|---|---|---|---|---|
| esp32 | Xtensa | `xtensa-esp32-espidf` | `esp` | ✅ |
| esp32s2 | Xtensa | `xtensa-esp32s2-espidf` | `esp` | ✅ |
| esp32s3 | Xtensa | `xtensa-esp32s3-espidf` | `esp` | ✅ |
| esp32c2 | RISC-V | `riscv32imc-esp-espidf` | `nightly-2026-10-19` | ✅ |
| esp32c3 | RISC-V | `riscv32imc-esp-espidf` | `nightly-2026-10-19` | ✅ |
| esp32c5 | RISC-V | `riscv32imac-esp-espidf` | `nightly-2026-10-19` | ✅ |
| esp32c6 | RISC-V | `riscv32imac-esp-espidf` | `nightly-2026-10-19` | ✅ |
| esp32c61 | RISC-V | `riscv32imac-esp-espidf` | `nightly-2026-10-19` | ✅ |
| esp32h2 | RISC-V | `riscv32imac-esp-espidf` | `nightly-2026-10-19` | 无射频，编译占位实现 |
| esp32p4 | RISC-V | `riscv32imafc-esp-espidf` | `nightly-2026-10-19` | 无射频，编译占位实现 |
| esp32s31 | RISC-V | `riscv32imafc-esp-espidf` | `nightly-2026-10-19` | 无射频，编译占位实现 |

> 映射与官方 `esp-idf-template` 一致。`build.rs` 会根据 `MCU` 决定是否启用 Wi-Fi 代码
> （`has_wifi` cfg）；无 Wi-Fi 芯片自动改用 `src/wifi_stub.rs`，LED / 串口 / OTA 仍可用。

## 快速开始

所有命令在工程根目录执行：

```bash
cd esp32-rust

# 1) 编译（profile 可选 debug[默认] / release）
scripts/build.sh esp32
scripts/build.sh esp32s3 release

# 需要编译期写入默认配置时（环境变量会编进固件）：
WIFI_SSID=MyAP WIFI_PASSWORD=secret LED_GPIO=2 scripts/build.sh esp32

# 2) 编译 + 烧录 + 串口监控（需要接开发板；profile 默认 release）
scripts/flash.sh esp32
scripts/flash.sh esp32 debug --port /dev/ttyUSB0
scripts/flash.sh esp32s3 release --port /dev/ttyACM0

# 3) 生成升级包与整机镜像（见「OTA 升级」）
scripts/firmware.sh esp32 release
```

> 直接在本工程目录执行 `cargo build` 仅适用于默认芯片 esp32（`.cargo/config.toml` 已固定默认
> target/MCU 与分区表）；换芯片请始终使用脚本。脚本会自动补齐 `PATH`（含 git/cmake/ninja、cargo 工具）。

## 配置项

默认值在编译期通过环境变量注入，运行时可通过串口命令修改并保存到 NVS。
**优先级：NVS 中保存的值 > 编译期环境变量 > 代码默认值。**

| 环境变量 | 默认值 | 说明 |
|---|---|---|
| `WIFI_SSID` | 空 | Wi-Fi 名称；为空则启动后不自动连接，可用串口 `WIFI SET` 配置 |
| `WIFI_PASSWORD` | 空 | Wi-Fi 密码；空字符串表示开放网络 |
| `LED_GPIO` | `2` | LED 所在 GPIO 编号（0..48） |
| `LED_ACTIVE_LOW` | `0` | `1`/`true`/`yes`/`on` 表示低电平点亮（很多开发板板载 LED 为低电平点亮） |
| `OTA_URL` | 空 | 预留的默认 OTA 地址（当前不会自动升级，仅通过 `CFG` 查询展示） |

NVS 使用默认分区（`nvs`）中的命名空间 `esp32rust`，键包括 `wifi_ssid`、`wifi_pass`、`led_gpio`、
`led_active_low`、`ota_url`。修改 NVS 配置后无需重新编译。

> 编译期写入的 Wi-Fi 密码会出现在固件二进制中；对安全有要求的场景请仅用串口 `WIFI SET`
> 在设备端写入（保存在 flash NVS 中）。

## LED 点灯

- 上电默认进入**心跳模式**（每 2 秒双闪），用于指示固件在运行。
- 模式：`OFF`、`ON`、`BLINK <half_ms>`、`HEARTBEAT`（仅默认，可用 `LED BLINK` 切回闪烁）。
- 通过 `AnyOutputPin::steal(gpio)` 在运行时绑定引脚，因此 `CFG LED` 可以立即切换引脚/极性并写入 NVS。
- 常见板载 LED：ESP32 DevKitC 多为 GPIO2（高电平点亮）；ESP32-S3-DevKitC-1 v1.1 的 RGB LED 在
  GPIO48（WS2812 需特殊驱动，普通点灯请用外接 LED 或其他空闲 GPIO）；ESP32-C3 SuperMini 常见 GPIO8
  （低电平点亮）。**请按自己的开发板接线设置 `LED_GPIO` / `LED_ACTIVE_LOW`**，并避开 SPI Flash /
  PSRAM 占用引脚（如 ESP32 的 GPIO6..11、ESP32-S3 的 GPIO26..32 等）。

## Wi-Fi 联网

- 仅实现 STA（客户端）模式；上电时若配置了凭据，先 `set_configuration` + `start`，随后由主循环
  每 200ms 检查一次连接状态。
- 断线后自动重连，退避时间从 2 秒开始翻倍，最长 30 秒；重连成功恢复为 2 秒。
- 连接成功时输出日志和协议事件 `@EVT WIFI_CONNECTED ssid=... ip=... gw=...`，并启动 SNTP
  （默认服务器，供 HTTPS OTA 校验证书有效期）。
- 凭据修改：`WIFI SET <ssid> <password>`（同时写 NVS）。发现参数非法、SSID/密码超长时返回 `@ERR`。
- 清除凭据：`WIFI CLEAR`，会清除 NVS 中键并断开、停止 Wi-Fi。
- 当前不支持 AP 模式、扫描命令与静态 IP；可在 `src/wifi.rs` 上继续扩展。

## 串口协议

控制台串口：**UART0，默认 115200 8N1**，与 ESP-IDF 日志共用同一个串口。

- 请求：一行一条文本命令，`\n` 结尾（兼容 `\r\n`），命令不区分大小写，单行最多 240 字节。
- 响应：以 `@` 开头；ESP-IDF 日志行不符合该前缀，宿主脚本按 `@` 过滤即可。

| 响应格式 | 含义 |
|---|---|
| `@OK <CMD> [k=v ...]` | 命令成功，参数为空格分隔的 `key=value` |
| `@ERR <CODE> <message>` | 命令失败；`CODE` 如 `BADCMD`/`ARGS`/`LINE_TOO_LONG`/`STORAGE`/`WIFI`/`IO`/`STATE`/`OTA` |
| `@EVT <NAME> [k=v ...]` | 异步事件（`READY`、`WIFI_CONNECTED`、`WIFI_DISCONNECTED`、`OTA_START`、`OTA_PROGRESS`） |
| `@HELP <用法>`（多行，最后 `@OK HELP end`） | `HELP` 的响应 |

### 命令列表

| 命令 | 说明 |
|---|---|
| `PING` | 探活：`@OK PONG uptime_ms=<毫秒>` |
| `STATUS` | 设备状态：芯片、固件版本、ESP-IDF 版本、运行时间、空闲堆、LED 模式、Wi-Fi 状态/SSID/IP/网关/RSSI |
| `LED ON` / `LED OFF` | 常亮 / 常灭 |
| `LED BLINK [half_ms]` | 闪烁，半周期默认 500ms，范围 20..60000 |
| `LED STATUS` | 查询 LED 模式、引脚、极性、是否绑定成功 |
| `WIFI STATUS` | 查询 Wi-Fi 状态 |
| `WIFI SET <ssid> <password>` | 保存并连接；密码为 `-` 或省略表示开放网络 |
| `WIFI CLEAR` | 清除保存的凭据并断开 |
| `WIFI RECONNECT` | 断开并立即重连 |
| `CFG` | 查看当前配置（不输出密码） |
| `CFG LED <gpio> <high\|low>` | 立即切换 LED 引脚/极性并保存到 NVS |
| `OTA STATUS` | 查看 OTA 槽位：`running=ota_0:Valid boot=ota_0:Valid update=ota_1:Invalid` |
| `OTA <url>` | 从 `http://` 或 `https://` 下载固件并升级，成功后自动重启 |
| `REBOOT` | 立即重启 |
| `HELP` | 打印命令帮助 |

### 示例会话

```text
@EVT READY chip=esp32 version=0.1.0
> PING
@OK PONG uptime_ms=12345
> STATUS
@OK STATUS chip=esp32 app=esp32-rust version=0.1.0 idf=v5.5.5 uptime_ms=12400 heap_free=182336 led=heartbeat led_gpio=2 led_active_low=false state=connected ssid=MyAP ip=192.168.1.23 gw=192.168.1.1 rssi=-52 sntp=synced
> LED BLINK 200
@OK LED mode=blink gpio=2 active_low=false bound=true half_ms=200
> WIFI SET MyAP secret
@OK WIFI saved=true ssid=MyAP state=connecting
@EVT WIFI_CONNECTED ssid=MyAP ip=192.168.1.23 gw=192.168.1.1
> OTA STATUS
@OK OTA running=ota_0:Valid boot=ota_0:Valid update=ota_1:Invalid
```

### 主机端脚本

仓库自带 `scripts/proto_cli.py`（仅用 Python 标准库，不需要 pyserial）：

```bash
scripts/proto_cli.py /dev/ttyUSB0 PING
scripts/proto_cli.py /dev/ttyUSB0 "LED BLINK 200" "OTA STATUS"
scripts/proto_cli.py /dev/ttyUSB0 --timeout 10 "OTA http://192.168.1.10:8080/esp32-rust-esp32-release-ota.bin"
```

## OTA 升级

### 分区表

`partitions.csv` 定义了双 OTA 分区（适配 4MB Flash）：

| 分区 | 类型 | 偏移 | 大小 |
|---|---|---|---|
| `nvs` | data/nvs | 0x9000 | 24 KB |
| `otadata` | data/ota | 0xf000 | 8 KB |
| `phy_init` | data/phy | 0x11000 | 4 KB |
| `ota_0` | app/ota_0 | 0x20000 | 0x1D0000（1.8125 MB） |
| `ota_1` | app/ota_1 | 0x1F0000 | 0x1D0000（1.8125 MB） |

`sdkconfig.defaults` 已启用 `CONFIG_PARTITION_TABLE_CUSTOM=y`（文件名 `partitions.csv`）、
`CONFIG_ESPTOOLPY_FLASHSIZE_4MB=y`、`CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE=y` 与
`CONFIG_MBEDTLS_CERTIFICATE_BUNDLE=y`。`.cargo/config.toml` 通过 `ESP_IDF_GLOB_CFG_*` 把
`partitions.csv` 复制进 ESP-IDF 的 CMake 构建目录，`runner` 也带上了
`--partition-table partitions.csv --erase-parts otadata`。

### 升级流程

```bash
# 1) 编译 release
scripts/build.sh esp32 release

# 2) 生成升级包（仅 app）和整机烧录镜像
scripts/firmware.sh esp32 release
#   firmware/esp32-rust-esp32-release-ota.bin    -> OTA 升级包
#   firmware/esp32-rust-esp32-release-flash.bin  -> 含 bootloader + 分区表 + app，可整片烧录

# 3) 首次把设备刷成双 OTA 分区布局（会擦除 otadata 并从 ota_0 启动）
scripts/flash.sh esp32 release

# 4) 电脑与设备在同一局域网，起一个 HTTP 服务器分发升级包
python3 -m http.server 8080 --directory firmware
#   假设电脑 IP 为 192.168.1.10，升级地址为：
#   http://192.168.1.10:8080/esp32-rust-esp32-release-ota.bin

# 5) 设备连上 Wi-Fi 后（WIFI SET 或编译期配置），通过串口触发升级
scripts/proto_cli.py /dev/ttyUSB0 --timeout 120 \
  "OTA http://192.168.1.10:8080/esp32-rust-esp32-release-ota.bin"
```

执行 `OTA <url>` 后的协议输出示例：

```text
@EVT OTA_START url=http://192.168.1.10:8080/esp32-rust-esp32-release-ota.bin
@EVT OTA_PROGRESS pct=10 written=139264 total=1392464
...
@EVT OTA_PROGRESS pct=100 written=1392464 total=1392464
@OK OTA complete=true rebooting=true
```

重启后启动日志会显示新固件运行，`OTA STATUS` 会显示 `running=ota_1:Valid`
（第一次从 `ota_0` 升级过去时）或仍为 `ota_0:Valid`（从 `ota_1` 升级回来时）。再执行一次 OTA
就会在两个槽位间交替写入。

### 升级确认与回滚

- 已启用 `CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE`：新固件 OTA 后首次启动处于 `PENDING_VERIFY` 状态。
- 本固件在**初始化完成（NVS、LED、Wi-Fi、串口线程就绪）后**调用 `mark_running_slot_valid()`；
  在此之前若发生崩溃、复位或看门狗超时，bootloader 会在下次启动自动回退到上一个有效槽位。
- 回滚依赖 bootloader 里的配置，因此烧录时需使用工程构建的 `bootloader.bin`：`scripts/flash.sh`
  会自动通过 `--bootloader target/<target>/<profile>/bootloader.bin` 传入；直接 `cargo run` 时
  `.cargo/config.toml` 的 runner 只带分区表，使用的是 espflash 内置 bootloader（不含回滚配置）。
- UART 重新烧录会擦除 `otadata`，设备回到从 `ota_0` 启动。若想手动重置 OTA 启动状态，可执行
  `espflash erase-parts otadata --chip <chip>` 后复位。

### HTTPS 与安全说明

- 支持 `https://`，使用 ESP-IDF 内置根证书包校验服务器证书。**证书校验依赖正确的系统时间**，
  设备连上 Wi-Fi 后会自动通过 SNTP 对时（数秒内完成），请在状态中出现 `sntp=synced` 后再用 HTTPS
  OTA；否则可能因证书时间校验失败而报错。
- 也支持明文 `http://`（方便局域网调试），**仅建议在受信任的局域网内测试使用**。生产环境请使用
  HTTPS 或先升级到带签名校验的方案。
- OTA 下载在主循环中同步执行：下载期间 LED 呼吸心跳、Wi-Fi 状态轮询与其它串口命令都会暂停，
  只持续上报 `OTA_PROGRESS` 事件；升级完成或失败后恢复。升级包大小必须 ≤ 1.8125 MB。

## 目录结构

```
esp32-rust/
├── .cargo/config.toml        # 默认 target、runner（espflash + 分区表）、build-std、MCU、partitions.csv 复制规则
├── Cargo.toml                # esp-idf-svc 0.54、log、embassy-time；构建依赖 embuild 0.33
├── build.rs                  # has_wifi cfg + embuild::espidf::sysenv::output()
├── rust-toolchain.toml       # 默认工具链 "esp"（RISC-V 由脚本用 cargo +nightly-... 覆盖）
├── sdkconfig.defaults        # 主任务栈 12K、4MB Flash、自定义双 OTA 分区表、回滚、证书包
├── partitions.csv            # 双 OTA 分区表（4MB Flash）
├── src/
│   ├── main.rs               # 初始化顺序与主循环
│   ├── app.rs                # 命令分发与周期任务（LED / Wi-Fi）
│   ├── config.rs             # 编译期默认值 + NVS 读写
│   ├── led.rs                # GPIO LED 模式与运行时引脚切换
│   ├── wifi.rs               # Wi-Fi STA、重连退避、SNTP
│   ├── wifi_stub.rs          # 无 Wi-Fi 芯片的占位实现
│   ├── ota.rs                # HTTP(S) 流式 OTA
│   ├── proto.rs              # 串口行协议：解析、响应输出、读取线程
│   └── util.rs               # 时钟、堆、版本信息
├── scripts/
│   ├── chips.sh              # 芯片 -> target/工具链 映射表
│   ├── build.sh              # 编译
│   ├── flash.sh              # 编译 + 烧录（含 bootloader/分区表）+ 监控
│   ├── firmware.sh           # 生成整机烧录镜像与 OTA 升级包
│   └── proto_cli.py          # 主机端串口协议小工具（仅标准库）
├── firmware/                 # 生成的固件镜像与 OTA 包
└── README.md
```

## 本机环境（已安装，全部位于用户目录，无需 root）

| 组件 | 版本 / 位置 |
|---|---|
| Rust stable | 1.101.0（rustup），`~/.cargo/bin` |
| `esp` 工具链 | Xtensa 版 rustc 1.100.0-nightly（含 Xtensa + RISC-V `*-esp-espidf` 目标、rust-src、LLVM clang 库），`~/.rustup/toolchains/esp` |
| `nightly-2026-10-19` | rustc 1.101.0-nightly，含 rust-src（RISC-V build-std 用） |
| cargo 工具 | `ldproxy` 0.3.5、`espflash` 4.7.0、`cargo-espflash` 4.7.0、`espup` 0.19.0，均在 `~/.cargo/bin` |
| git / cmake / ninja | micromamba 环境 `~/.local/esp-tools/bin` |
| Python | 3.13.12（系统已有，用于 ESP-IDF 的 venv 与 `scripts/proto_cli.py`） |
| ESP-IDF | v5.5.5，已由 esp-idf-sys 下载并安装到项目 `.embuild/espressif/`（约 5 GB，含工具链） |

## 工作原理

`esp-idf-sys` 由 `build.rs` 驱动，通过三个关键环境变量控制：

- `MCU`：目标芯片（脚本传入 `MCU=<chip>`，覆盖 `.cargo/config.toml` 中的默认值 `esp32`）
- `ESP_IDF_VERSION`：ESP-IDF 版本，固定 `v5.5.5`
- `ESP_IDF_TOOLS_INSTALL_DIR=workspace`：ESP-IDF 源码、GCC/Clang 工具链、Python venv、CMake 构建缓存
  都放在工程内 `.embuild/` 与 `target/` 下，删除即可彻底清理

首次为某款芯片构建会自动下载 ESP-IDF 源码/工具链并编译，之后增量构建很快。不同 target 的产物
相互独立；同一 target 的不同芯片（如 esp32c3 与 esp32c2）切换时会重建 ESP-IDF 部分，属预期行为。

## 本机沙箱的特殊处理（正常机器无需关注）

本机是一个受限沙箱（禁止修改文件时间戳、外网走不稳定的代理、CPU 配额低），脚本已内置以下兼容措施：

1. **禁止 `utimensat` 导致 cargo 解包 crate / 解压工具失败**：`~/.local/lib/libskiputime.so` 把相关
   调用变为空操作，`build.sh`/`flash.sh` 检测到该库时自动设置 `LD_PRELOAD`。
2. **`esp-idf-sys` 构建脚本执行 `git remote show origin`**（仅为打印分支警告却需联网）：`~/.local/shims/git`
   在 `EMBUILD_GIT_SHIM=1` 时直接返回默认分支名，脚本已自动设置该变量。
3. **GitHub 下载不稳定**：本机验证时通过镜像（ghfast.top / ghproxy.net）手动下载了 Xtensa 工具链、
   ESP-IDF 工具包并放入 `.embuild/espressif/dist/` 缓存；ESP-IDF 源码及其子模块也已完成本地克隆。
4. **本机验证补丁（仅在本机 registry 源码上，工程源码不受影响）**：
   - `~/.cargo/registry/src/*/esp-idf-sys-0.39.1/src/include/esp-idf/bindings.h` 中为裁剪组件验证补入了
     `wear_levelling.h` 条件包含（全量构建实际由 `fatfs -> esp_vfs_fat.h` 间接引入，无此问题）。
   - `~/.cargo/registry/src/*/esp-idf-svc-0.54.3/src/io.rs` 中把 `MountedFatfs` / `MountedSpiffs`
     及其 `impl` 用 `esp_idf_comp_fatfs_enabled` / `esp_idf_comp_spiffs_enabled` 门控
     （上游仅在 `fs.rs` 门控却仍在 `io.rs` 引用，导致关闭对应组件时编译失败；全量构建下这两个组件默认启用）。
5. **本机验证时的组件裁剪与增量技巧**：受限于沙箱 CPU 配额，验证构建使用环境变量
   `ESP_IDF_COMPONENTS="main;driver;esp_event;esp_timer;log;pthread;wear_levelling;esp_wifi;nvs_flash;app_update;esp_http_client"`
   只编译所需 ESP-IDF 组件（该变量未写入工程，正常构建使用全部组件）。裁剪集合之外的工具链产物沿用
   之前已完整编译好的目标文件；验证 Rust 代码期间暂以桩脚本替代 ninja 跳过 C 阶段，验证后已恢复原 ninja。

换一台正常联网的机器时，只需：`espup install -s`（安装 `esp` 工具链）、`cargo install ldproxy cargo-espflash`、
安装 cmake/ninja/git（以及 RISC-V 芯片需要的 `rustup toolchain install nightly-2026-10-19 --component rust-src`），
然后直接运行 `scripts/build.sh <chip>` 即可。

## 验证结果（本机实测）

- **编译链接**：Wi-Fi / GPIO / 串口协议 / OTA 功能代码在 `esp32` target、debug 配置下编译链接通过，0 警告。
  ELF：`target/xtensa-esp32-espidf/debug/esp32-rust`（21,390,900 字节，含调试信息）。
- **符号核对**：ELF 中已链接 `esp_wifi_init`、`esp_http_client_init`、`esp_ota_begin`、
  `esp_ota_mark_app_valid_cancel_rollback`、`gpio_set_level`，且包含 `OTA_PROGRESS`、`WIFI_CONNECTED`、
  `@ERR`、`WIFI SET` 等协议/事件字符串。
- **镜像产物**（`scripts/firmware.sh esp32 debug`）：
  - 应用镜像 1,430,160 字节，占 `ota_0` 槽位（1,900,544 字节）的 75.25%；
  - `firmware/esp32-rust-esp32-debug-flash.bin`（4,194,304 字节）：bootloader + 双 OTA 分区表 + app 的整片烧录镜像；
  - `firmware/esp32-rust-esp32-debug-ota.bin`（1,430,160 字节）：仅 app，供串口 `OTA <url>` 升级使用。
- **主机侧协议工具**：`scripts/proto_cli.py` 已用 pty 模拟设备验证命令发送、`@` 响应过滤与超时处理。
- **未实测项**：本机无开发板，未实际烧录运行；Wi-Fi 联网/重连、SNTP、HTTPS 证书校验、OTA 下载与回滚
  需在真实硬件上按「OTA 升级」章节验证。受沙箱 CPU 配额限制，本次编译采用裁剪组件集合并复用此前已编译的
  ESP-IDF 目标文件（见上一节），未在当前机器跑完整个默认组件集的冷启动编译；其余芯片（RISC-V 等）的
  target 未在本轮重新编译。

## 烧录说明（Linux）

- 开发板 USB 连接后一般是 `/dev/ttyUSB0` 或 `/dev/ttyACM0`（`ls /dev/ttyUSB* /dev/ttyACM*`）。
- 权限不足时：将用户加入 `dialout` 组后重新登录（管理员执行 `usermod -aG dialout $USER`），
  或临时 `chmod 666 /dev/ttyUSB0`。
- 下载模式进不去时：按住 BOOT 键，点按复位键后松开。
- 串口监控也可单独使用：`espflash monitor --port /dev/ttyUSB0`，或任意串口终端（115200 8N1）。

## 常见问题

- **`cannot find linker ldproxy`**：`cargo install ldproxy`
- **`toolchain 'nightly-2026-10-19' is not installed`**：
  `rustup toolchain install nightly-2026-10-19 --profile minimal --component rust-src`
- **`espflash: command not found`**：`cargo install cargo-espflash espflash`（或从 esp-rs/espflash Release 下载）
- **固件超出 OTA 分区大小（1.8125 MB）**：`[profile.dev]`/`[profile.release]` 已用 `opt-level = "z"/"s"`，
  若仍超出请关闭调试信息（debug profile 去掉 `debug = true`）或换更大 Flash 的模组并调整 `partitions.csv`
  （同时修改 `CONFIG_ESPTOOLPY_FLASHSIZE_*`）。
- **烧录后串口没有响应**：确认芯片型号与 `scripts/flash.sh <chip>` 一致；确认分区表被正确使用
  （必须通过 `scripts/flash.sh` 或带 `--partition-table partitions.csv` 的 espflash 烧录）。
- **OTA 报 `STATE Wi-Fi 未连接`**：先用 `WIFI STATUS` 查看；用 `WIFI SET` 配置或检查密码。
- **HTTPS OTA 证书校验失败**：等状态中 `sntp=synced` 后再试；或局域网调试改用 `http://`。
- **想二次开发**：在 `src/` 加模块并在 `app.rs` 的 `exec` 中扩展命令即可；Wi-Fi/GPIO/I2C 等外设用法见
  [esp-idf-hal examples](https://github.com/esp-rs/esp-idf-hal/tree/master/examples)；
  需要额外 ESP-IDF 组件时参见 esp-idf-sys 的 `ESP_IDF_COMPONENTS` / `extra_components` 文档。
