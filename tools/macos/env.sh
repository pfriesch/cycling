# macOS stand-in for `nix develop` (the flake only covers Linux).
# Source it from the repository root:   . tools/macos/env.sh
#
# Expects the pieces docs/macos-setup.md installs:
#   - rustup toolchain 1.100.0 (+ rust-src, clippy, rustfmt, wasm32-unknown-unknown)
#   - Homebrew: sccache cargo-nextest espflash uv bun ffmpeg pkg-config jq
#   - $CYCLING_HOME/esp-toolchain: esp-rs Xtensa rustc/cargo 1.100.0.0 built from
#     source, plus Espressif's xtensa-esp-elf GCC 16.1.0_20260609
#   - $CYCLING_HOME/wamr-2.4.6: WAMR source at tag WAMR-2.4.6

CYCLING_HOME="${CYCLING_HOME:-$HOME/.local/share/cycling}"

# rustup's proxies must win over a Homebrew rust in /usr/local/bin.
case ":$PATH:" in
  *":$HOME/.cargo/bin:"*) PATH="$HOME/.cargo/bin:$(printf %s "$PATH" | tr ':' '\n' | grep -vx "$HOME/.cargo/bin" | paste -sd: -)" ;;
  *) PATH="$HOME/.cargo/bin:$PATH" ;;
esac
export PATH
export RUSTUP_TOOLCHAIN=1.100.0

export CYCLING_ESP_TOOLCHAIN="$CYCLING_HOME/esp-toolchain"
export CYCLING_WAMR="$CYCLING_HOME/wamr-2.4.6"
CYCLING_WASM_RUSTC="$(rustup which --toolchain 1.100.0 rustc)" && export CYCLING_WASM_RUSTC

if command -v sccache >/dev/null 2>&1; then
  export RUSTC_WRAPPER=sccache
  export SCCACHE_DIR="${SCCACHE_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/sccache}"
  export SCCACHE_CACHE_SIZE="${SCCACHE_CACHE_SIZE:-50G}"
fi
unset PYTHONPATH

if git rev-parse --git-dir >/dev/null 2>&1; then
  git config core.hooksPath "$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")/tools/githooks"
fi

for missing in "$CYCLING_ESP_TOOLCHAIN/bin/rustc" "$CYCLING_ESP_TOOLCHAIN/bin/cargo" \
  "$CYCLING_ESP_TOOLCHAIN/xtensa-esp-elf/bin/xtensa-esp32s3-elf-gcc" "$CYCLING_WAMR/core"; do
  [ -e "$missing" ] || echo "tools/macos/env.sh: missing $missing (see docs/macos-setup.md)" >&2
done
