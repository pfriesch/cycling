#!/bin/sh
set -e
cd "$(dirname "$0")"
G=$HOME/.local/share/cycling/esp-toolchain/xtensa-esp-elf/bin/xtensa-esp32s3-elf
CFLAGS="-Os -Wall -Wextra -ffreestanding -fno-builtin -fno-tree-loop-distribute-patterns -mlongcalls -nostdlib"

build() {
    name=$1
    shift
    $G-gcc $CFLAGS "$@" -T writer.ld writer.c -lgcc -o "$name.elf"
    $G-size -A "$name.elf"
    uv tool run --from esptool==5.6.0 esptool --chip esp32s3 elf2image -o "$name.bin" "$name.elf"
}

build writer-test -DTEST_IMAGE
build writer-full

# Native test of the safety gate (no hardware).
cc -std=c99 -Wall -Wextra -Werror -O2 -I. -DTEST_IMAGE tests/gate_test.c -o tests/gate_test
tests/gate_test
cc -std=c99 -Wall -Wextra -Werror -O2 -I. tests/gate_test.c -o tests/gate_test_full
tests/gate_test_full
