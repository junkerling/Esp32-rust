#!/usr/bin/env bash
# 编译并烧录到开发板，随后打开串口监控（依赖 espflash，通过 .cargo/config.toml 的 runner 调用）
# 用法：scripts/flash.sh <chip> [debug|release] [espflash 参数...]
# 示例：scripts/flash.sh esp32c3 release --port /dev/ttyUSB0
# 注意：未指定 --port 时 espflash 会自动探测串口；Linux 下需有串口设备读写权限（通常加入 dialout 组）
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$SCRIPT_DIR/chips.sh"

if [ $# -lt 1 ]; then
    echo "用法：$0 <chip> [debug|release] [espflash 参数...]"
    echo "可用芯片：$ALL_CHIPS"
    exit 1
fi

CHIP="$1"; shift
require_chip "$CHIP"

PROFILE="release"
if [ $# -ge 1 ]; then
    case "$1" in
        debug|release) PROFILE="$1"; shift ;;
    esac
fi
PROFILE_ARGS=()
[ "$PROFILE" = "release" ] && PROFILE_ARGS=(--release)

TARGET="$(chip_rust_target "$CHIP")"
TOOLCHAIN="$(chip_toolchain "$CHIP")"

export PATH="$HOME/.local/shims:$HOME/.local/esp-tools/bin:$HOME/.cargo/bin:$PATH"
# 让 git 兼容层绕过 esp-idf-sys 构建脚本里无谓的 `git remote show origin` 联网调用
export EMBUILD_GIT_SHIM=1

for tool in git cmake ninja espflash ldproxy; do
    command -v "$tool" >/dev/null 2>&1 || {
        echo "错误：找不到 $tool" >&2
        exit 1
    }
done

# 某些受限沙箱会禁止 utimensat，导致 cargo 解包 crate 失败；
# 若存在对应的 shim 库则预加载，使设置时间戳的调用变为无操作
if [ -f "$HOME/.local/lib/libskiputime.so" ]; then
    export LD_PRELOAD="$HOME/.local/lib/libskiputime.so${LD_PRELOAD:+:$LD_PRELOAD}"
fi

echo ">>> 烧录芯片=$CHIP  target=$TARGET  toolchain=$TOOLCHAIN  profile=$PROFILE"

# 先编译，确保 bootloader.bin 已生成
MCU="$CHIP" cargo "+$TOOLCHAIN" build --target "$TARGET" "${PROFILE_ARGS[@]}"

# 使用工程自己构建的 bootloader（包含 sdkconfig 里的 OTA 回滚等配置）；
# 未找到时退回 espflash 内置 bootloader
BOOTLOADER="target/$TARGET/$PROFILE/bootloader.bin"
EXTRA_ARGS=()
if [ -f "$BOOTLOADER" ]; then
    EXTRA_ARGS+=(--bootloader "$BOOTLOADER")
else
    echo "警告：未找到 $BOOTLOADER，将使用 espflash 内置 bootloader" >&2
fi

# 额外参数经 `--` 传给 runner（espflash flash --monitor --partition-table ...）
MCU="$CHIP" cargo "+$TOOLCHAIN" run --target "$TARGET" "${PROFILE_ARGS[@]}" -- "${EXTRA_ARGS[@]}" "$@"
