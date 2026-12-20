# macOS (Intel) development machine

The flake ([flake.nix](../flake.nix)) only covers Linux. This page sets up the
same tools natively on an x86_64 Mac, with no Nix and no VM.
[tools/macos/env.sh](../tools/macos/env.sh) stands in for `nix develop`:

```sh
. tools/macos/env.sh
cargo t --all
cargo dev build --release
```

Everything lives under `~/.local/share/cycling` (override with `CYCLING_HOME`)
and `~/.local/bin`; nothing needs sudo.

## Host Rust (what `rust-bin.stable."1.100.0"` gives the shell)

```sh
rustup toolchain install 1.100.0 --profile minimal \
  -c rust-src,clippy,rustfmt -t wasm32-unknown-unknown
```

`env.sh` puts `~/.cargo/bin` first and sets `RUSTUP_TOOLCHAIN=1.100.0`, so a
Homebrew `rust` in `/usr/local/bin` does not shadow it.

## Helper tools

Homebrew has no Intel bottles for these and would compile its own Rust first.
Use the projects' own release binaries (check each against its published
SHA-256 or GitHub asset digest) and copy them into `~/.local/bin`:

| Tool | Release asset |
| --- | --- |
| cargo-nextest 0.9.154 | `cargo-nextest-0.9.154-universal-apple-darwin.tar.gz` (nextest-rs/nextest) |
| sccache 0.21.0 | `sccache-v0.21.0-x86_64-apple-darwin.tar.gz` (mozilla/sccache) |
| espflash 4.7.0 | `espflash-x86_64-apple-darwin.zip` (esp-rs/espflash) |
| uv 0.14.0 | `uv-x86_64-apple-darwin.tar.gz` (astral-sh/uv) |

bun, ffmpeg, pkg-config, jq, cmake and ninja come from Homebrew or the system.

## Xtensa toolchain (`CYCLING_ESP_TOOLCHAIN`)

esp-rs/rust-build stopped publishing `x86_64-apple-darwin` builds after
v1.90.0.0, so build the pinned 1.100.0.0 compiler from source, the way
rust-build's macOS workflow does but leaner (X86 + Xtensa LLVM only, cargo
and rust-src only, no docs):

```sh
git clone --depth 1 --branch esp-1.100.0.0 --shallow-submodules \
  --recurse-submodules https://github.com/esp-rs/rust.git ~/.local/src/esp-rust
cd ~/.local/src/esp-rust
P=$HOME/.local/share/cycling/esp-toolchain
python3 src/bootstrap/configure.py --experimental-targets=Xtensa \
  --release-channel=nightly --release-description=1.100.0.0 \
  --prefix=$P --sysconfdir=$P/etc --enable-extended --tools=cargo,src \
  --disable-docs --set llvm.targets=X86 --set llvm.ninja=true \
  --set llvm.download-ci-llvm=false --set rust.jemalloc
python3 x.py install
```

Needs Xcode, cmake, ninja, about 30 GB of free disk during the build and a
few hours on an Intel Mac. `~/.local/src/esp-rust/build` can be deleted
afterwards.

`x.py install` here installs rustc, std and cargo but not rust-src, which
`-Z build-std` needs. Add esp-rs's own rust-src package for the same release:

```sh
curl -LO https://github.com/esp-rs/rust-build/releases/download/v1.100.0.0/rust-src-1.100.0.0.tar.xz
# sha256 bec4a2e7d914c237391f9dda1f530975d92fda6fb15b3c7ccc3053cb116f9d4e (the
# GitHub asset digest; nix/esp-rust.nix pins cb34ab…, which no longer matches)
tar -xf rust-src-1.100.0.0.tar.xz
sh rust-src-1.100.0.0/install.sh --prefix=$P --disable-ldconfig
```

The build took 38 minutes on an Intel Mac and left 9 GB in
`build/`.

Then add Espressif's GCC (linker, nm, objdump, addr2line) next to it:

```sh
curl -LO https://github.com/espressif/crosstool-NG/releases/download/esp-16.1.0_20260609/xtensa-esp-elf-16.1.0_20260609-x86_64-apple-darwin.tar.xz
# sha256 c79d365223cec0e876fe0b25970a155ba9cddc2ee4130173944efe0ce1370d89
tar -xf xtensa-esp-elf-16.1.0_20260609-x86_64-apple-darwin.tar.xz -C $P
```

## WAMR (`CYCLING_WAMR`)

```sh
git clone --depth 1 --branch WAMR-2.4.6 \
  https://github.com/bytecodealliance/wasm-micro-runtime.git \
  ~/.local/share/cycling/wamr-2.4.6
```

## Source changes that make the host build portable

- `tools/device`: `bluer`, `dbus` and `tokio` are Linux-only dependencies;
  the BLE ops are a stub that refuses elsewhere.
- `packages/wamr/build.rs`: on macOS the `invokeNative_*.s` file is assembled
  through cpp with `BH_PLATFORM_DARWIN`, so it gets Mach-O symbol names.
- `tools/device/src/remote.rs`: the file-return listener stops through a flag
  and a wake-up connection where `shutdown()` does not wake `accept()`
  (everything but Linux).
- `tools/device/src/rides/tests.rs`: the pty test helper uses `ttyname`
  instead of `/proc/self/fd`.

With these, `cargo t --all` passes on an Intel Mac (2,490 tests, 22 skipped,
2026-12-19), and `cargo dev build --release` produces `.local/cycling.bin`
(2,741,120 bytes). That build printed a main stack region of 27,912 bytes
against a 27,648 budget without failing; not yet compared with a Linux build.

## What does not work on macOS yet

- `ble-http` / `ble-security` need BlueZ; `tools/device` builds them on Linux
  only and refuses them elsewhere.
- Device ops (backup, flash, rollback, stock) have not run against a C606
  from macOS yet. The port code is ported: `tools/device/src/usb.rs` lists
  USB serial ports through IOKit and opens the callout `/dev/cu.usbmodem*`.
  The first backup needs `--port /dev/cu.usbmodem…`, as on Linux; later ops
  find the port by the backup's identity. Follow the
  [C606 guide](../.agents/skills/c606/SKILL.md), and report what the first
  run does.
- While another task holds the device lock, macOS cannot name it (no
  `/proc/locks`); the wait still works.
- The `cycling remote` USB bridge and the hand-run generators are untested.
