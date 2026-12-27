"""Discover, describe and package the app-authored accessory extensions (iOS 26.5)."""

import json
import plistlib
import re
import shutil
import subprocess
from pathlib import Path

SPECS = [
    {
        "directory": "modules/apple/accessory-data-provider",
        "suffix": "accessory-data",
        "name": "ExactAccessoryData",
        "module": "ExactAccessoryData",
        "point": "com.apple.accessory-data-provider",
        "capabilities": ["AccessoryNotifications.NotificationsForwarding"],
        "entitlement": "com.apple.developer.accessory-data-provider",
    },
    {
        "directory": "modules/apple/accessory-transport-security",
        "suffix": "accessory-security",
        "name": "ExactAccessorySecurity",
        "module": "ExactAccessorySecurity",
        "point": "com.apple.accessory-transport-security",
        "entitlement": "com.apple.developer.accessory-transport-security",
    },
    {
        "directory": "modules/apple/accessory-transport",
        "suffix": "accessory-transport",
        "name": "ExactAccessoryTransport",
        "module": "ExactAccessoryTransport",
        "point": "com.apple.accessory-transport-extension",
        "entitlement": "com.apple.developer.accessory-transport-extension",
    },
]


def discover(app_id):
    """Return the accessory extensions declared by convention in modules/apple."""
    found = []
    for spec in SPECS:
        directory = Path(spec["directory"])
        if not directory.is_dir():
            continue
        files = sorted(p for p in directory.rglob("*") if p.is_file() and not p.is_symlink())
        swift = [p for p in files if p.suffix == ".swift"]
        if not swift:
            raise SystemExit(f"{spec['directory']}: no Swift sources")
        found.append({**spec, "id": f"{app_id}.{spec['suffix']}", "files": files, "swift": swift})
    return found


def info_plist(extension, app_info):
    versions = {
        key: app_info[key]
        for key in ("CFBundleVersion", "CFBundleShortVersionString", "MinimumOSVersion")
        if key in app_info
    }
    versions["MinimumOSVersion"] = "26.5"
    return {
        "CFBundleIdentifier": extension["id"],
        "CFBundleName": extension["name"],
        "CFBundleDisplayName": app_info.get("CFBundleDisplayName") or app_info.get("CFBundleName") or extension["name"],
        "CFBundleExecutable": extension["name"],
        "CFBundlePackageType": "XPC!",
        "CFBundleInfoDictionaryVersion": "6.0",
        **versions,
        "UIDeviceFamily": app_info.get("UIDeviceFamily", [1]),
        "CFBundleSupportedPlatforms": app_info.get("CFBundleSupportedPlatforms", ["iPhoneOS"]),
        **({"DTPlatformName": app_info["DTPlatformName"]} if "DTPlatformName" in app_info else {}),
        "NSAccessorySetupKitSupports": app_info.get("NSAccessorySetupKitSupports", ["Bluetooth"]),
        "NSAccessorySetupBluetoothServices": app_info.get(
            "NSAccessorySetupBluetoothServices", ["56414E41-0001-4C69-6E6B-C606C606C606"]
        ),
        "NSBluetoothAlwaysUsageDescription": app_info.get(
            "NSBluetoothAlwaysUsageDescription", "Tornante forwards phone notifications to your bike computer."
        ),
        "EXAppExtensionAttributes": {
            "EXExtensionPointIdentifier": extension["point"],
            **({"EXCapabilities": extension["capabilities"]} if extension.get("capabilities") else {}),
        },
    }


def write_info_plist(extension, app_info, path):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(plistlib.dumps(info_plist(extension, app_info)))


def package_macos(app, cache):
    """Compile each accessory extension and copy it into app/Extensions on macOS."""
    app = Path(app)
    app_info = plistlib.loads((app / "Info.plist").read_bytes())
    sdk = subprocess.check_output(["xcrun", "--sdk", "iphoneos", "--show-sdk-path"], text=True).strip()
    cache = Path(cache)
    cache.mkdir(parents=True, exist_ok=True)
    for extension in discover(app_info["CFBundleIdentifier"]):
        directory = app / "Extensions" / f"{extension['name']}.appex"
        if directory.exists():
            shutil.rmtree(directory)
        directory.mkdir(parents=True)
        write_info_plist(extension, app_info, directory / "Info.plist")
        for source in extension["files"]:
            if source.name == "PrivacyInfo.xcprivacy":
                shutil.copyfile(source, directory / "PrivacyInfo.xcprivacy")
        subprocess.run(
            [
                "xcrun", "--sdk", "iphoneos", "swiftc",
                "-parse-as-library", "-Osize", "-application-extension",
                "-Xlinker", "-e", "-Xlinker", "_NSExtensionMain",
                "-module-name", extension["module"],
                "-target", "arm64-apple-ios26.5", "-sdk", sdk,
                "-module-cache-path", str(cache),
                *[str(source) for source in extension["swift"]],
                "-o", str(directory / extension["name"]),
            ],
            check=True,
        )


if __name__ == "__main__":
    import sys

    if len(sys.argv) != 3:
        raise SystemExit("usage: ios_extensions.py <Tornante.app> <module-cache-dir>")
    package_macos(sys.argv[1], sys.argv[2])
