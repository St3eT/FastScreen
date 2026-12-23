#!/bin/bash
# Builds the previews for Linux and Mac. The files end up in the folder dist.
set -euo pipefail
mkdir -p dist
if [ "$(uname)" = Linux ]; then
  cargo build --locked --release
  tar -C target/release -czf dist/FastScreen-linux-x86_64.tar.gz FastScreen
  exit
fi

export MACOSX_DEPLOYMENT_TARGET=15.0
rustup target add x86_64-apple-darwin aarch64-apple-darwin
cargo build --locked --release --target aarch64-apple-darwin --target x86_64-apple-darwin
app=dist/FastScreen.app/Contents
mkdir -p $app/MacOS $app/Resources /tmp/icon.iconset
lipo -create -output $app/MacOS/FastScreen target/{aarch64,x86_64}-apple-darwin/release/FastScreen
for s in 16 32 128 256; do
  sips -z $s $s assets/icon.png --out /tmp/icon.iconset/icon_${s}x$s.png > /dev/null
done
iconutil -c icns -o $app/Resources/icon.icns /tmp/icon.iconset
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cat > $app/Info.plist <<END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>io.github.st3et.fastscreen</string>
<key>CFBundleName</key><string>FastScreen</string>
<key>CFBundleExecutable</key><string>FastScreen</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>15.0</string>
<key>LSUIElement</key><true/>
<key>NSHighResolutionCapable</key><true/>
<key>NSMicrophoneUsageDescription</key><string>The microphone is recorded into the video when you choose it.</string>
</dict></plist>
END
plutil -lint $app/Info.plist
codesign --force --sign - dist/FastScreen.app
codesign --verify --strict dist/FastScreen.app
ditto -c -k --keepParent dist/FastScreen.app dist/FastScreen-macos.zip
rm -r dist/FastScreen.app
