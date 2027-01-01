#!/usr/bin/env bash
# 把已编译的 ELF 转成两种镜像：
#   1) firmware/esp32-rust-<chip>-<profile>-flash.bin  —— 含 bootloader + 分区表 + app，可用 espflash 直接烧录
#   2) firmware/esp32-rust-<chip>-<profile>-ota.bin    —— 仅 app 的 OTA 升级包，供串口命令 `OTA <url>` 使用
# 用法：scripts/firmware.sh <chip> [debug|release]（默认 release）
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$SCRIPT_DIR/chips.sh"

if [ $# -lt 1 ]; then
    echo "用法：$0 <chip> [debug|release]"
    echo "可用芯片：$ALL_CHIPS"
    exit 1
fi

CHIP="$1"; shift
require_chip "$CHIP"

PROFILE="release"
if [ $# -ge 1 ]; then
    case "$1" in
        debug|release) PROFILE="$1" ;;
        *) echo "错误：第二个参数应为 debug 或 release，得到 '$1'" >&2; exit 1 ;;
    esac
fi

TARGET="$(chip_rust_target "$CHIP")"
export PATH="$HOME/.local/esp-tools/bin:$HOME/.cargo/bin:$PATH"

ELF="target/$TARGET/$PROFILE/esp32-rust"
BOOTLOADER="target/$TARGET/$PROFILE/bootloader.bin"
if [ ! -f "$ELF" ]; then
    echo "错误：找不到 $ELF，请先执行 scripts/build.sh $CHIP $PROFILE" >&2
    exit 1
fi

mkdir -p firmware
MERGED="firmware/esp32-rust-$CHIP-$PROFILE-flash.bin"
OTA="firmware/esp32-rust-$CHIP-$PROFILE-ota.bin"

# OTA 升级包：只含应用镜像（不合并 bootloader / 分区表）
espflash save-image \
    --chip "$CHIP" --flash-size 4mb \
    --partition-table partitions.csv --target-app-partition ota_0 \
    "$ELF" "$OTA"

# 整机烧录镜像：bootloader（含回滚配置）+ 双 OTA 分区表 + app
BOOTLOADER_ARGS=()
[ -f "$BOOTLOADER" ] && BOOTLOADER_ARGS=(--bootloader "$BOOTLOADER")
espflash save-image \
    --chip "$CHIP" --flash-size 4mb --merge \
    "${BOOTLOADER_ARGS[@]}" \
    --partition-table partitions.csv --target-app-partition ota_0 \
    "$ELF" "$MERGED"

ls -lh "$MERGED" "$OTA"
