#!/bin/sh
# Builds rbb-trackmod.app (a real app bundle, so macOS's Accessibility
# permission is granted to the app itself rather than to your terminal).
set -e
cd "$(dirname "$0")"
cargo build --release
APP=rbb-trackmod.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
mkdir -p "$APP/Contents/Resources"
cp target/release/rbb-trackmod "$APP/Contents/MacOS/rbb-trackmod"
cp assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>rbb-trackmod</string>
  <key>CFBundleDisplayName</key><string>rbb-trackmod</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleIdentifier</key><string>xyz.robboborben.rbb-trackmod</string>
  <key>CFBundleExecutable</key><string>rbb-trackmod</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>1.0</string>
  <key>CFBundleShortVersionString</key><string>1.0</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
</dict></plist>
PLIST
# Sign with your Apple Development certificate when there is one: macOS then keeps the
# Accessibility and Keychain permissions across rebuilds. Otherwise sign ad hoc (permissions
# have to be granted again after each build).
IDENTITY=$(security find-identity -v -p codesigning 2>/dev/null | awk '/Apple Development/ {print $2; exit}')
codesign --force --sign "${IDENTITY:--}" --identifier xyz.robboborben.rbb-trackmod "$APP"
echo "Built $(pwd)/$APP"
