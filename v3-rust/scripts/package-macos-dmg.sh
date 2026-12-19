#!/bin/zsh
# HTC Home Rust 版 macOS DMG 打包（ARM64 / x86_64 各一份，可重跑）。
#
# 前置：先執行 scripts/package-macos.sh all，產出
#   dist/macos-arm64/*.app、dist/macos-x86_64/*.app（四個 widget）。
# 用法：
#   scripts/package-macos-dmg.sh            # 只產出 dist/*.dmg
#   scripts/package-macos-dmg.sh --desktop  # 另複製到桌面分資料夾
# 產出：
#   dist/HTC-Home-macOS-ARM64.dmg
#   dist/HTC-Home-macOS-x86_64.dmg
#   （--desktop 時另放 ~/Desktop/HTC-Home-macOS-ARM64/ 與
#     ~/Desktop/HTC-Home-macOS-x86_64/）
# DMG 內容：四個 widget .app + LICENSE + README.txt + Applications 捷徑。
# 注意：未簽章/未公證，首次開啟需右鍵「打開」或 xattr -dr com.apple.quarantine。
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT="$PWD"
COPY_DESKTOP=0
if [[ "${1:-}" == "--desktop" ]]; then
  COPY_DESKTOP=1
fi

make_dmg() {
  # $1=dist 子目錄 $2=架構標示 $3=dmg 檔名 $4=適用說明
  local dist="$1" arch="$2" dmg_name="$3" note="$4"
  local src="$ROOT/dist/$dist"
  local apps=("HTC Home Clock.app" "HTC Home Weather.app" "HTC Home News.app" "HTC Home Photos.app")
  for app in "${apps[@]}"; do
    if [[ ! -d "$src/$app" ]]; then
      echo "缺少 $src/$app，請先執行 scripts/package-macos.sh all" >&2
      exit 1
    fi
  done
  local stage
  stage="$(mktemp -d)"
  for app in "${apps[@]}"; do
    ditto "$src/$app" "$stage/$app"
  done
  cp "$ROOT/LICENSE" "$stage/LICENSE"
  cp "$ROOT/NOTICE.md" "$stage/NOTICE.md"
  cat > "$stage/README.txt" <<EOF
HTC Home v3 - Rust + GPUI 重寫（macOS ${arch} 版）

${note}

內容：
- HTC Home Clock.app   Clock widget（功能完整：多種樣式、設定頁、天氣、動畫）
- HTC Home Weather.app Weather widget（目前為骨架佔位）
- HTC Home News.app    News widget（目前為骨架佔位）
- HTC Home Photos.app  Photos widget（目前為骨架佔位）
- LICENSE              Apache License 2.0
- NOTICE.md            第三方授權註記（rf-glass / MIT）
- Applications         拖放安裝捷徑（把 .app 拖到 Applications 即可）

注意：
- .app 未簽章、未公證，首次開啟 macOS Gatekeeper 可能阻擋：
  請在 .app 上按右鍵選「打開」，或在終端機執行
  xattr -dr com.apple.quarantine "/Applications/HTC Home Clock.app"
  （其餘 widget 比照辦理）。
- Clock 設定存於 ~/Library/Application Support/HTC Home/clock.json，
  亦支援 -c <config> 自訂設定檔參數。
EOF
  ln -s /Applications "$stage/Applications"
  local dmg="$ROOT/dist/$dmg_name"
  rm -f "$dmg"
  hdiutil create -volname "HTC Home macOS ${arch}" -srcfolder "$stage" \
    -format UDZO -ov "$dmg" >/dev/null
  rm -rf "$stage"
  echo "$dmg $(stat -f%z "$dmg") bytes"
  if (( COPY_DESKTOP )); then
    local dest_dir="$HOME/Desktop/HTC-Home-macOS-${arch}"
    mkdir -p "$dest_dir"
    ditto "$dmg" "$dest_dir/$dmg_name"
    echo "$dest_dir/$dmg_name $(stat -f%z "$dest_dir/$dmg_name") bytes"
  fi
}

make_dmg "macos-arm64" "ARM64" "HTC-Home-macOS-ARM64.dmg" \
  "適用於 Apple Silicon（M 系列）Mac。"
make_dmg "macos-x86_64" "x86_64" "HTC-Home-macOS-x86_64.dmg" \
  "適用於 Intel Mac；Apple Silicon 請改用 ARM64 版。"

echo "DMG_OK"
