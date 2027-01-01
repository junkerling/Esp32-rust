# shellcheck shell=bash
# 芯片 -> Rust 目标 / 工具链 映射表（与 esp-rs/esp-idf-template 的 pre-script.rhai 保持一致）
# 使用方式：source scripts/chips.sh 后调用下面的函数

# Xtensa 架构芯片（使用 esp-rs 的 esp 工具链）
XTENSA_CHIPS="esp32 esp32s2 esp32s3"
# RISC-V 架构芯片（使用 nightly + build-std）
RISCV_CHIPS="esp32c2 esp32c3 esp32c5 esp32c6 esp32c61 esp32h2 esp32p4 esp32s31"
ALL_CHIPS="$XTENSA_CHIPS $RISCV_CHIPS"

# RISC-V 芯片的 ESP-IDF std 构建需要该 nightly 版本（与官方模板一致）
# 官方模板说明：更新的 nightly 暂时无法为 ESP-IDF 构建 std (rust-lang/rust#164555)
RISCV_TOOLCHAIN="${RISCV_TOOLCHAIN:-nightly-2026-10-19}"

# 输入芯片名，输出对应的 Rust target triple
chip_rust_target() {
    case "$1" in
        esp32)            echo "xtensa-esp32-espidf" ;;
        esp32s2)          echo "xtensa-esp32s2-espidf" ;;
        esp32s3)          echo "xtensa-esp32s3-espidf" ;;
        esp32c2)          echo "riscv32imc-esp-espidf" ;;
        esp32c3)          echo "riscv32imc-esp-espidf" ;;
        esp32c5|esp32c6|esp32c61|esp32h2) echo "riscv32imac-esp-espidf" ;;
        esp32p4|esp32s31) echo "riscv32imafc-esp-espidf" ;;
        *) return 1 ;;
    esac
}

# 输入芯片名，输出要使用的 rustup 工具链名
chip_toolchain() {
    case " $XTENSA_CHIPS " in
        *" $1 "*) echo "esp" ;;
        *)        echo "$RISCV_TOOLCHAIN" ;;
    esac
}

# espup 尚未收录 esp32s31，安装工具链目标时用 esp32p4 代替
chip_espup_target() {
    case "$1" in
        esp32s31) echo "esp32p4" ;;
        *)        echo "$1" ;;
    esac
}

is_valid_chip() {
    chip_rust_target "$1" >/dev/null 2>&1
}

require_chip() {
    if ! is_valid_chip "$1"; then
        echo "错误：未知芯片 '$1'" >&2
        echo "可用芯片：$ALL_CHIPS" >&2
        exit 1
    fi
}
