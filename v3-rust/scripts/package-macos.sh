#!/bin/zsh
# HTC Home Rust 版 macOS 雙架構打包腳本（可重跑 / idempotent）。
#
# 用法：
#   scripts/package-macos.sh [app ...]
#   app 可為 clock（預設）、weather、news、photos，或 all。
#
# 產出：
#   dist/macos-arm64/<App>.app      （aarch64-apple-darwin）
#   dist/macos-x86_64/<App>.app     （x86_64-apple-darwin）
#   dist/macos-universal/<App>.app  （lipo 合併，Universal 2）
#
# 前置：rustup target add aarch64-apple-darwin x86_64-apple-darwin
# 只有 Command Line Tools 亦可（GPUI 使用 runtime_shaders，不需完整 Xcode）。
# 注意：未簽章/未公證，首次開啟需右鍵「打開」或 xattr -dr com.apple.quarantine。
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT="$PWD"

apps=("$@")
if (( ${#apps[@]} == 0 )); then
  apps=(clock)
fi
if [[ "${apps[1]}" == "all" ]]; then
  apps=(clock weather news photos)
fi

# app 名稱對照：binary / bundle 名 / bundle id / ico 來源
typeset -A BIN BUNDLE_ID ICO
BIN=(clock htchome-clock weather htchome-weather news htchome-news photos htchome-photos)
BUNDLE_ID=(clock tw.yrc.htchome.clock weather tw.yrc.htchome.weather news tw.yrc.htchome.news photos tw.yrc.htchome.photos)
ICO=(clock assets/icons/clock_icon.ico weather assets/icons/weather_icon.ico news assets/icons/news_icon.ico photos assets/icons/photos_icon.ico)

make_icns() {
  # 由原版 .ico 轉 .icns：sips 先轉 png，再組 iconset 以 iconutil 打包。
  local ico="$1" out="$2"
  local tmp
  tmp="$(mktemp -d)"
  if sips -s format png "$ico" --out "$tmp/icon.png" >/dev/null 2>&1; then
    mkdir -p "$tmp/AppIcon.iconset"
    for size in 16 32 64 128 256 512; do
      sips -z $size $size "$tmp/icon.png" --out "$tmp/AppIcon.iconset/icon_${size}x${size}.png" >/dev/null 2>&1 || true
      local size2=$((size * 2))
      sips -z $size2 $size2 "$tmp/icon.png" --out "$tmp/AppIcon.iconset/icon_${size}x${size}@2x.png" >/dev/null 2>&1 || true
    done
    iconutil -c icns "$tmp/AppIcon.iconset" -o "$out" 2>/dev/null || cp "$tmp/icon.png" "$out"
  else
    # ico 轉換失敗時退回 logo.png
    sips -s format png assets/logo.png --out "$tmp/icon.png" >/dev/null 2>&1 || true
    cp "$tmp/icon.png" "$out" 2>/dev/null || true
  fi
  rm -rf "$tmp"
}

make_bundle() {
  # $1=app $2=dist 子目錄 $3=binary 路徑
  local app="$1" dist="$2" binary="$3"
  local display="HTC Home ${(C)app}"
  local bundle="$ROOT/dist/$dist/$display.app"
  rm -rf "$bundle"
  mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
  cp "$binary" "$bundle/Contents/MacOS/${BIN[$app]}"
  chmod +x "$bundle/Contents/MacOS/${BIN[$app]}"
  # 資產同時複製進 Resources 供檢視（程式本身使用嵌入資產）。
  cp -R assets "$bundle/Contents/Resources/assets"
  cp LICENSE "$bundle/Contents/Resources/LICENSE"
  make_icns "${ICO[$app]}" "$bundle/Contents/Resources/AppIcon.icns"
  cat > "$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>$display</string>
    <key>CFBundleDisplayName</key>
    <string>$display</string>
    <key>CFBundleIdentifier</key>
    <string>${BUNDLE_ID[$app]}</string>
    <key>CFBundleVersion</key>
    <string>0.1.0</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.0</string>
    <key>CFBundleExecutable</key>
    <string>${BIN[$app]}</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
PLIST
  echo "  $bundle"
}

for app in "${apps[@]}"; do
  bin="${BIN[$app]:-}"
  if [[ -z "$bin" ]]; then
    echo "未知 app：$app（可用：clock weather news photos all）" >&2
    exit 1
  fi
  echo "==> $app：建置 aarch64-apple-darwin (release)"
  cargo build --release -p "htchome-$app" --target aarch64-apple-darwin
  echo "==> $app：建置 x86_64-apple-darwin (release)"
  cargo build --release -p "htchome-$app" --target x86_64-apple-darwin

  echo "==> $app：組裝 .app bundle"
  make_bundle "$app" "macos-arm64" "target/aarch64-apple-darwin/release/$bin"
  make_bundle "$app" "macos-x86_64" "target/x86_64-apple-darwin/release/$bin"

  echo "==> $app：lipo 合併 Universal"
  universal_bin="$(mktemp -d)/$bin"
  lipo -create \
    "target/aarch64-apple-darwin/release/$bin" \
    "target/x86_64-apple-darwin/release/$bin" \
    -output "$universal_bin"
  make_bundle "$app" "macos-universal" "$universal_bin"
  rm -rf "$(dirname "$universal_bin")"
done

echo "完成。產出位於 dist/macos-arm64、dist/macos-x86_64、dist/macos-universal"
