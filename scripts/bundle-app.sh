#!/bin/zsh
# Wrap the duckypad-studio binary in a .app bundle (DPS-007).
# Usage: scripts/bundle-app.sh [debug|release]   (default: debug)
# Debug bundles use the ".dev" bundle ID so they never clash with a release install.
# Signing (DPS-007, DEC-012): SIGN_IDENTITY if set (e.g. "Developer ID
# Application: ..."), else the self-signed "duckyPad Studio Development"
# identity if it is in the keychain, else ad-hoc. A stable identity keeps the
# Input Monitoring grant across rebuilds; ad-hoc loses it on every build.
set -euo pipefail
profile=${1:-debug}
root=${0:A:h:h}
bin="$root/target/$profile/duckypad-studio"
[[ -x "$bin" ]] || { echo "build first: cargo build -p duckypad-studio${profile:#debug:+ --release}" >&2; exit 1; }
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)
if [[ $profile == debug ]]; then id=io.github.nilesh.duckypad-studio.dev; name="duckyPad Studio Dev"
else id=io.github.nilesh.duckypad-studio; name="duckyPad Studio"; fi
app="$root/target/$profile/$name.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/duckypad-studio"
# DPS-102: icon from the C2 iconset.
iconutil -c icns "$root/assets/icon/AppIcon.iconset" -o "$app/Contents/Resources/AppIcon.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleExecutable</key><string>duckypad-studio</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
</dict></plist>
PLIST
# DPS-122, DEC-015: the login agent. SMAppService.agent(plistName:) finds it
# in Contents/Library/LaunchAgents; it starts this app's own executable with
# --launched-at-login, which opens no window. No KeepAlive: quitting stays quit.
mkdir -p "$app/Contents/Library/LaunchAgents"
cat > "$app/Contents/Library/LaunchAgents/$id.login.plist" <<AGENT
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$id.login</string>
  <key>BundleProgram</key><string>Contents/MacOS/duckypad-studio</string>
  <key>ProgramArguments</key><array>
    <string>Contents/MacOS/duckypad-studio</string>
    <string>--launched-at-login</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>LimitLoadToSessionType</key><string>Aqua</string>
</dict></plist>
AGENT
plutil -lint "$app/Contents/Library/LaunchAgents/$id.login.plist" >&2

if [[ -z "${SIGN_IDENTITY:-}" ]] && security find-certificate -c "duckyPad Studio Development" >/dev/null 2>&1; then
  SIGN_IDENTITY="duckyPad Studio Development"
fi
codesign --force --options runtime --timestamp=none --sign "${SIGN_IDENTITY:--}" "$app" >&2
codesign --verify --strict "$app" >&2
echo "$app"
