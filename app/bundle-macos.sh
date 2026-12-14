#!/bin/sh
# Build a local app. Keep the signing choice private to this checkout.
set -eu
cd "$(dirname "$0")"
identity=${NEURON_SIGNING_IDENTITY:-}
if [ -z "$identity" ]; then
    if [ -f .signing-identity ]; then
        identity=$(cat .signing-identity)
        if [ -z "$identity" ]; then
            echo "Empty .signing-identity" >&2
            exit 1
        fi
    else
        identity=-
        echo "Warning: ad hoc signing may invalidate macOS input permissions after each build." >&2
    fi
fi
cd ..
cargo build -p neuron --locked --release --target-dir target
# A cancelled Keychain prompt must leave the working app intact.
app="${NEURON_BUNDLE_DIR:-target/release}/Neuron.app"
mkdir -p "$(dirname "$app")"
stage=$(mktemp -d "target/release/.neuron.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
contents="$stage/Neuron.app/Contents"
icons="$stage/Neuron.iconset"
mkdir -p "$contents/MacOS" "$contents/Resources" "$icons"
cp target/release/neuron "$contents/MacOS/neuron"
cat > "$contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Neuron</string>
  <key>CFBundleIdentifier</key><string>com.aplikali.neuron</string>
  <key>CFBundleExecutable</key><string>neuron</string>
  <key>CFBundleIconFile</key><string>Neuron.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>NSBluetoothAlwaysUsageDescription</key><string>Neuron lit tes souris Razer en Bluetooth et modifie leurs profils à ta demande.</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
sips -s format png app/desktop/assets/icon.svg --out "$stage/Neuron.png" >/dev/null
for size in 16 32 128 256 512; do
    sips -Z "$size" "$stage/Neuron.png" --out "$icons/icon_${size}x${size}.png" >/dev/null
    sips -Z "$((size * 2))" "$stage/Neuron.png" --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$contents/Resources/Neuron.icns"
codesign --force --timestamp=none --sign "$identity" "${contents%/Contents}"
codesign --verify --strict "${contents%/Contents}"
if [ -e "$app" ]; then
    mv "$app" "$stage/previous.app"
fi
if ! mv "${contents%/Contents}" "$app"; then
    if [ -e "$stage/previous.app" ]; then
        trap - EXIT
        mv "$stage/previous.app" "$app"
    fi
    exit 1
fi
printf 'Built %s/%s\n' "$PWD" "$app"
