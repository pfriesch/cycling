#!/bin/sh
set -e
cd "$(dirname "$0")"
G=$HOME/.local/share/cycling/esp-toolchain/xtensa-esp-elf/bin/xtensa-esp32s3-elf
$G-gcc -Os -Wall -Wextra -ffreestanding -fno-builtin -fno-tree-loop-distribute-patterns -mlongcalls -nostdlib -T reader.ld reader.c -lgcc -o reader.elf
$G-size -A reader.elf
uv tool run --from esptool==5.6.0 esptool --chip esp32s3 elf2image -o reader.bin reader.elf
