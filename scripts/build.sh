#!/usr/bin/env bash
# 编译指定芯片的固件（不烧录）
# 用法：scripts/build.sh <chip> [debug|release] [cargo 额外参数...]
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$SCRIPT_DIR/chips.sh"

if [ $# -lt 1 ]; then
    echo "用法：$0 <chip> [debug|release] [cargo 额外参数...]"
    echo "可用芯片：$ALL_CHIPS"
    exit 1
fi

CHIP="$1"; shift
require_chip "$CHIP"

PROFILE="debug"
if [ $# -ge 1 ]; then
    case "$1" in
        debug|release) PROFILE="$1"; shift ;;
        *) echo "错误：第二个参数应为 debug 或 release，得到 '$1'" >&2; exit 1 ;;
    esac
fi
PROFILE_ARGS=()
[ "$PROFILE" = "release" ] && PROFILE_ARGS=(--release)

TARGET="$(chip_rust_target "$CHIP")"
TOOLCHAIN="$(chip_toolchain "$CHIP")"

# 用户级工具（git / cmake / ninja 与 cargo 均在用户目录下，无需 root）
export PATH="$HOME/.local/shims:$HOME/.local/esp-tools/bin:$HOME/.cargo/bin:$PATH"
# 让 git 兼容层绕过 esp-idf-sys 构建脚本里无谓的 `git remote show origin` 联网调用
export EMBUILD_GIT_SHIM=1

for tool in git cmake ninja ldproxy; do
    command -v "$tool" >/dev/null 2>&1 || {
        echo "错误：找不到 $tool，请先安装（本机位于 $HOME/.local/esp-tools/bin）" >&2
        exit 1
    }
done

# 某些受限沙箱会禁止 utimensat，导致 cargo 解包 crate 失败；
# 若存在对应的 shim 库则预加载，使设置时间戳的调用变为无操作
if [ -f "$HOME/.local/lib/libskiputime.so" ]; then
    export LD_PRELOAD="$HOME/.local/lib/libskiputime.so${LD_PRELOAD:+:$LD_PRELOAD}"
fi

echo ">>> 构建芯片=$CHIP  target=$TARGET  toolchain=$TOOLCHAIN  profile=$PROFILE"
# MCU 会覆盖 .cargo/config.toml 里的默认 MCU=esp32，决定 esp-idf-sys 编译哪个芯片的 ESP-IDF
MCU="$CHIP" cargo "+$TOOLCHAIN" build --target "$TARGET" "${PROFILE_ARGS[@]}" "$@"
