#!/bin/sh
set -eu
cd "$(dirname "$0")"
if [ -e delivery.json ] && [ "${TORNANTE_DELIVERY:-}" != 1 ]; then
    echo "Move delivery.json outside the app and use --delivery and --archive" >&2
    exit 1
fi

inspect_modules() {
    "${1:-./exact}" module inspect ios --json >.exact/build/ios/xtool/modules.json
    exit 0
}
if [ "${TORNANTE_SWIFT_ONLY:-}" = 1 ]; then inspect_modules "$@"; fi
./exact check ios app.contract
rustup target add aarch64-apple-ios
# A local Cargo target can be newer than the edits that invalidated our digest.
if [ "$(uname -s)" = Linux ]; then
    cargo clean --locked --manifest-path data/Cargo.toml --release --target aarch64-apple-ios -p tornante-data
fi
cargo build --manifest-path data/Cargo.toml --locked --target aarch64-apple-ios --release

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
if [ "$(uname -s)" = Linux ]; then
    export TORNANTE_INPUTS="$tmp/host.args"
    export EXACT_APPLE_TOOLS="$tmp" PATH="$tmp:$PATH"
    ln -s "$PWD/xtool-xcrun" "$tmp/xcrun"
    ln -s "$(command -v llvm-libtool-darwin)" "$tmp/libtool"
    ln -s "$(command -v llvm-nm)" "$tmp/nm"
    # Defer the asset catalog to the packager. Linux has no actool.
    export EXACT_DEVICE_ICON_OWNER=xcode EXACT_DEVICE_ICON_CATALOG="$tmp/Assets.xcassets"
fi

# Exact links local static frameworks with -ObjC, including the launch observer.
out=modules/tornante/ios/Frameworks/iphoneos/TornanteCore.framework
mkdir -p "$out/Headers" "$out/Modules"
cp data/TornanteCore.h "$out/Headers/"
echo 'framework module TornanteCore { umbrella header "TornanteCore.h" export * }' > "$out/Modules/module.modulemap"
xcrun --sdk iphoneos clang -target arm64-apple-ios17.0 -fobjc-arc -c modules/tornante/ios/TornanteLaunch.m -o "$tmp/TornanteLaunch.o"
# Exact links its own Rust runtime. Share its unwinder across both archives.
llvm-objcopy --weaken-symbol=_rust_eh_personality data/target/aarch64-apple-ios/release/libtornante_data.a "$tmp/tornante.a"
xcrun libtool -static -o "$out/TornanteCore" "$tmp/tornante.a" "$tmp/TornanteLaunch.o"

if [ "${TORNANTE_CORE_ONLY:-}" = 1 ]; then inspect_modules; fi

sdk=.exact/sdk
(cd "$sdk" && CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked -p exact-apple-tool)
"$sdk/target/debug/exact-apple-tool" build device --app "$PWD/app.contract"
app="$tmp/Payload/Tornante.app"
mkdir "$tmp/Payload"
cp -R "$sdk/target/skelios/device-companion-core-release/Tornante.app" "$app"
if [ "$(uname -s)" = Linux ]; then
    for scale in 2 3; do
        magick assets/icon.png -resize "$((60 * scale))x$((60 * scale))" "$app/AppIcon60x60@${scale}x.png"
    done
fi
python3 - "$app/Info.plist" <<'PY'
import json, pathlib, plistlib, sys, time
path = pathlib.Path(sys.argv[1])
info = plistlib.loads(path.read_bytes())
info.update(json.loads(pathlib.Path("ios-plist.json").read_text()))
info["CFBundleVersion"] = str(int(time.time()))
if (path.parent / "AppIcon60x60@2x.png").exists():
    info["CFBundleIcons"] = {"CFBundlePrimaryIcon": {"CFBundleIconFiles": ["AppIcon60x60"]}}
path.write_bytes(plistlib.dumps(info))
PY
if [ "$(uname -s)" = Linux ]; then
    python3 ios_project.py "$TORNANTE_INPUTS" "$app"
    exit 0
fi
(cd "$tmp" && zip -qry Tornante.ipa Payload)
mkdir -p .exact/build/ios/device
mv "$tmp/Tornante.ipa" .exact/build/ios/device/
echo .exact/build/ios/device/Tornante.ipa
