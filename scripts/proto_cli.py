#!/usr/bin/env python3
"""通过串口发送 esp32-rust 行协议命令并打印响应（仅用标准库，无需安装 pyserial）。

用法：
    scripts/proto_cli.py /dev/ttyUSB0 STATUS
    scripts/proto_cli.py /dev/ttyUSB0 "LED BLINK 200" "OTA STATUS"
    scripts/proto_cli.py /dev/ttyUSB0 --baud 115200 --timeout 3 PING
    scripts/proto_cli.py /dev/ttyUSB0 --all STATUS     # 同时打印 ESP-IDF 日志行

说明：脚本只打印以 `@` 开头的协议响应行（--all 时也打印日志），
收到 `@OK`/`@ERR` 后继续读取 0.3 秒确保多行响应（如 HELP）输出完整。
"""

import argparse
import os
import select
import sys
import termios
import time

BAUD_RATES = {
    9600: termios.B9600,
    19200: termios.B19200,
    38400: termios.B38400,
    57600: termios.B57600,
    115200: termios.B115200,
    230400: termios.B230400,
    460800: getattr(termios, "B460800", termios.B115200),
    921600: getattr(termios, "B921600", termios.B115200),
}


def open_serial(port: str, baud: int) -> int:
    fd = os.open(port, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
    attrs = termios.tcgetattr(fd)
    attrs[0] = 0  # iflag: 原始模式，不做任何转换
    attrs[1] = 0  # oflag
    attrs[2] = termios.CS8 | termios.CREAD | termios.CLOCAL
    attrs[3] = 0  # lflag: 不回显、不做行处理
    speed = BAUD_RATES.get(baud)
    if speed is None:
        raise SystemExit(f"不支持的波特率: {baud}（支持 {sorted(BAUD_RATES)}）")
    attrs[4] = speed
    attrs[5] = speed
    attrs[6][termios.VMIN] = 0
    attrs[6][termios.VTIME] = 0
    termios.tcsetattr(fd, termios.TCSANOW, attrs)
    termios.tcflush(fd, termios.TCIOFLUSH)
    return fd


def main() -> int:
    ap = argparse.ArgumentParser(description="发送 esp32-rust 串口协议命令")
    ap.add_argument("port", help="串口设备，例如 /dev/ttyUSB0 或 /dev/ttyACM0")
    ap.add_argument("commands", nargs="+", help="要发送的命令（每条一行）")
    ap.add_argument("--baud", type=int, default=115200)
    ap.add_argument("--timeout", type=float, default=5.0, help="每条命令等待响应的最长时间（秒）")
    ap.add_argument("--all", action="store_true", help="同时打印日志行")
    args = ap.parse_args()

    try:
        fd = open_serial(args.port, args.baud)
    except OSError as e:
        print(f"打开串口失败: {e}", file=sys.stderr)
        return 1

    try:
        for cmd in args.commands:
            os.write(fd, (cmd + "\n").encode("utf-8"))
            buf = b""
            deadline = time.time() + args.timeout
            drain_until = None
            while True:
                now = time.time()
                if drain_until is not None:
                    if now >= drain_until:
                        break
                elif now >= deadline:
                    print(f"! 命令超时: {cmd}", file=sys.stderr)
                    break
                r, _, _ = select.select([fd], [], [], 0.1)
                if not r:
                    continue
                try:
                    chunk = os.read(fd, 4096)
                except BlockingIOError:
                    continue
                if not chunk:
                    continue
                buf += chunk
                while b"\n" in buf:
                    raw, buf = buf.split(b"\n", 1)
                    text = raw.decode("utf-8", "replace").rstrip("\r")
                    if text.startswith("@"):
                        print(text)
                        if text.startswith("@OK ") or text.startswith("@ERR "):
                            # 多行响应（如 HELP）在终止行之前输出，这里留一点时间收尾
                            drain_until = time.time() + 0.3
                    elif args.all:
                        print(text)
    finally:
        os.close(fd)
    return 0


if __name__ == "__main__":
    sys.exit(main())
