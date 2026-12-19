#!/bin/bash
# HTC Home v3（Rust + GPUI）一鍵封裝 script：在 Mac 上執行，
# 產生四個平台的發行封裝並分資料夾存放。
#
# 產物（預設放在 ~/Desktop，可用 --out 改目錄）：
#   HTC-Home-macOS-ARM64/HTC-Home-macOS-ARM64.dmg
#   HTC-Home-macOS-x86_64/HTC-Home-macOS-x86_64.dmg
#   HTC-Home-Windows-x64/HTC-Home-Windows-x64.zip
#   HTC-Home-Windows-ARM64/HTC-Home-Windows-ARM64.zip
#
# 重要：Windows 版必須在 Windows VM 上以原生 MSVC 編譯，絕不可在
# Mac 上交叉編譯。原因是交叉編譯（llvm-mingw + vkd3d）產生的
# DirectX shader（.cso）與真實 Windows 的 D3D11 不相容，exe 在
# Windows 上啟動時 DirectX renderer 初始化會失敗、開不起來
# （2026-12-18 實測）。所以本 script 的 Windows 部分是把原始碼
# 同步到 VM、在 VM 內執行 scripts/package-windows.ps1 原生編譯
# 打包，再把 ZIP 取回 Mac。
#
# Windows VM 連線設定（環境變數，皆可覆寫）：
#   WINVM_SSH   SSH 目標；未設時自動偵測：~/.ssh/config 有 winvm
#               alias 就用 winvm，否則用 TGi@100.105.132.51。
#               需事先把 Mac 的 SSH 公鑰加入 VM 的 authorized_keys
#               （一次性設定見 README「一鍵封裝」），本 script 用
#               BatchMode，不會跳密碼提示。
#   WINVM_DIR   VM 上的專案目錄，預設 C:/Users/TGi/htchome-v3-rust
# VM 連不上時本 script 會明確報錯並以非零狀態結束，
# 不會產出或複製舊 ZIP 冒充新版；此時可改在 VM 內手動執行
# scripts/package-windows.ps1 -Build -CopyToDesktop（見 README）。
#
# 注意：所有產物皆未簽章/未公證。macOS 首次開啟需右鍵「打開」
# 或 xattr -dr com.apple.quarantine；Windows SmartScreen 可能警告，
# 選「其他資訊 -> 仍要執行」。Weather/News/Photos 目前為骨架佔位，
# Clock 功能完整。
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT="$PWD"
OUT_DIR="$HOME/Desktop"
DO_MAC=1
DO_WINDOWS=1
SKIP_TESTS=0
if [ -z "${WINVM_SSH:-}" ]; then
  # ~/.ssh/config 有 winvm alias 時 ssh -G 會解析出真正的 hostname
  if [ "$(ssh -G winvm 2>/dev/null | awk '$1=="hostname"{print $2}')" != "winvm" ]; then
    WINVM_SSH="winvm"
  else
    WINVM_SSH="TGi@100.105.132.51"
  fi
fi
WINVM_DIR="${WINVM_DIR:-C:/Users/TGi/htchome-v3-rust}"

usage() {
  cat <<'EOF'
用法：scripts/build-release.sh [選項]

在 Mac 上一鍵產生四個平台封裝並分資料夾存放：
  HTC-Home-macOS-ARM64/HTC-Home-macOS-ARM64.dmg
  HTC-Home-macOS-x86_64/HTC-Home-macOS-x86_64.dmg
  HTC-Home-Windows-x64/HTC-Home-Windows-x64.zip
  HTC-Home-Windows-ARM64/HTC-Home-Windows-ARM64.zip

選項：
  --all          全部產生（預設）
  --mac          只產生 macOS 兩個 DMG
  --windows      只產生 Windows 兩個 ZIP（在 VM 原生 MSVC 編譯）
  --out DIR      輸出目錄（預設 ~/Desktop；四個資料夾建在其下）
  --skip-tests   Windows 部分略過 cargo test（預設會跑）
  -h, --help     顯示本說明

環境變數：
  WINVM_SSH      Windows VM 的 SSH 目標（未設時自動偵測 winvm
                 alias，否則 TGi@100.105.132.51；需先設好金鑰登入）
  WINVM_DIR      VM 上專案目錄（預設 C:/Users/TGi/htchome-v3-rust）

範例：
  scripts/build-release.sh                 # 四個全產，放桌面
  scripts/build-release.sh --mac           # 只產 macOS DMG
  scripts/build-release.sh --windows --out ~/releases
  WINVM_SSH=TGi@100.105.132.51 scripts/build-release.sh --windows

注意：產物未簽章/未公證；Weather/News/Photos 為骨架佔位。
Windows 版必須在 VM 原生編譯（交叉編譯產物在真 Windows 開不起來，
原因見 script 開頭註解）。VM 連不上時會明確報錯、不產出舊 ZIP。
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --all) DO_MAC=1; DO_WINDOWS=1 ;;
    --mac) DO_MAC=1; DO_WINDOWS=0 ;;
    --windows) DO_MAC=0; DO_WINDOWS=1 ;;
    --out)
      shift
      if [ $# -eq 0 ]; then echo "錯誤：--out 需要目錄參數" >&2; exit 2; fi
      OUT_DIR="$1" ;;
    --skip-tests) SKIP_TESTS=1 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "未知選項：$1（用 --help 看用法）" >&2; exit 2 ;;
  esac
  shift
done

# 產物清單（最後統一印路徑/大小/SHA-256）
RESULTS=""
# 失敗清單（每行一項，註明平台/產物/步驟；結尾彙總據此歸因，
# build 失敗與桌面複製失敗分開記錄，不互相冒充）
FAILURES=""

record_failure() {
  # $1=失敗說明（繁中，含平台與步驟）
  if [ -z "$FAILURES" ]; then
    FAILURES="  ✗ $1"
  else
    FAILURES="$FAILURES
  ✗ $1"
  fi
}

report_file() {
  # $1=檔案路徑；不存在或為空回傳失敗（避免印出空大小/hash 的假成功）
  local f="$1" size hash
  if [ ! -s "$f" ]; then
    echo "錯誤：產物不存在或為空：$f" >&2
    return 1
  fi
  size="$(stat -f%z "$f")" || return 1
  hash="$(shasum -a 256 "$f" | awk '{print $1}')" || return 1
  if [ -z "$size" ] || [ -z "$hash" ]; then
    echo "錯誤：無法取得產物大小/hash：$f" >&2
    return 1
  fi
  RESULTS="${RESULTS}
  ${f}
    大小 ${size} bytes
    SHA-256 ${hash}"
}

check_mac_prereqs() {
  local missing=0
  for cmd in cargo rustc hdiutil ditto shasum; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
      echo "錯誤：找不到 $cmd" >&2
      missing=1
    fi
  done
  if ! command -v cargo >/dev/null 2>&1; then
    echo "  請先安裝 Rust：https://rustup.rs（curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh）" >&2
  fi
  if ! command -v hdiutil >/dev/null 2>&1; then
    echo "  hdiutil 是 macOS 內建工具，本 script 必須在 Mac 上執行。" >&2
  fi
  if command -v rustup >/dev/null 2>&1; then
    local installed
    installed="$(rustup target list --installed)"
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
      if ! printf '%s\n' "$installed" | grep -qx "$target"; then
        echo "錯誤：缺少 rustup target $target" >&2
        echo "  請執行：rustup target add $target" >&2
        missing=1
      fi
    done
  elif command -v cargo >/dev/null 2>&1; then
    echo "警告：找不到 rustup，無法確認 Apple 雙架構 target 是否已安裝。" >&2
  fi
  if [ "$missing" -ne 0 ]; then
    echo "前置檢查未通過，請依上面提示安裝後再重跑。" >&2
    exit 1
  fi
}

build_mac() {
  # 注意：本函式在條件式中呼叫，set -e 不生效，每步都要顯式檢查。
  # 回傳值：全部成功 0、任一步失敗 1；失敗細節記入 FAILURES，
  # 單份 DMG 複製失敗不中斷另一份。
  local rc=0
  echo "==> [macOS] 打包四個 widget .app（ARM64 + x86_64 + Universal）"
  if ! zsh "$ROOT/scripts/package-macos.sh" all; then
    record_failure "macOS：.app 打包失敗（package-macos.sh），兩個 DMG 均未產生"
    return 1
  fi
  echo "==> [macOS] 產生 DMG（Applications 捷徑 + LICENSE + README）"
  if ! zsh "$ROOT/scripts/package-macos-dmg.sh"; then
    record_failure "macOS：DMG 產生失敗（package-macos-dmg.sh），兩個 DMG 均未產生"
    return 1
  fi
  local pair arch dmg dest_dir
  for pair in "ARM64 HTC-Home-macOS-ARM64.dmg" "x86_64 HTC-Home-macOS-x86_64.dmg"; do
    arch="${pair%% *}"
    dmg="${pair##* }"
    dest_dir="$OUT_DIR/HTC-Home-macOS-$arch"
    if ! mkdir -p "$dest_dir"; then
      echo "錯誤：無法建立資料夾 $dest_dir（macOS 桌面權限 TCC？）" >&2
      record_failure "macOS $arch DMG：已產生於 dist/$dmg，但無法建立輸出資料夾 $dest_dir（TCC 權限？），未複製"
      rc=1
      continue
    fi
    if ! ditto "$ROOT/dist/$dmg" "$dest_dir/$dmg"; then
      echo "錯誤：複製 $dmg 到 $dest_dir 失敗（macOS 桌面權限 TCC？）" >&2
      record_failure "macOS $arch DMG：已產生於 dist/$dmg，但複製到 $dest_dir/$dmg 失敗（TCC 權限？）"
      rc=1
      continue
    fi
    echo "  $dest_dir/$dmg"
    if ! report_file "$dest_dir/$dmg"; then
      record_failure "macOS $arch DMG：已複製到 $dest_dir/$dmg，但產物檢查（大小/hash）失敗"
      rc=1
    fi
  done
  return $rc
}

build_windows() {
  echo "==> [Windows] 檢查 VM 連通性（SSH 目標：$WINVM_SSH）"
  if ! ssh -o BatchMode=yes -o ConnectTimeout=10 "$WINVM_SSH" hostname >/dev/null 2>&1; then
    echo "錯誤：連不上 Windows VM（ssh $WINVM_SSH 失敗）。" >&2
    echo "  請確認 VM 已開機、Tailscale 已連線、SSH alias/金鑰正確；" >&2
    echo "  或改設 WINVM_SSH=TGi@<VM 的 Tailscale IP> 後重跑。" >&2
    echo "  備援：進 VM 後在專案目錄手動執行" >&2
    echo "    powershell -ExecutionPolicy Bypass -File scripts\\package-windows.ps1 -Build -CopyToDesktop" >&2
    echo "  本次不產出 Windows ZIP（不會拿舊 ZIP 冒充新版）。" >&2
    record_failure "Windows：連不上 VM（ssh $WINVM_SSH），兩個 ZIP 均未產生"
    return 1
  fi
  echo "==> [Windows] 同步原始碼到 VM（$WINVM_DIR，排除 target/dist/.git）"
  # 用 tar 經 SSH 傳送，不依賴 Parallels share 或 VM 上的 rsync。
  # 注意：此方式只覆寫/新增檔案，不會刪除 VM 上已移除的舊檔；
  # 若曾刪除原始碼檔案，請先在 VM 手動清掉對應檔案。
  ssh -o BatchMode=yes "$WINVM_SSH" \
    "powershell -NoProfile -Command \"New-Item -ItemType Directory -Path '$WINVM_DIR' -Force | Out-Null\"" \
    || { echo "錯誤：在 VM 建立目錄失敗" >&2; record_failure "Windows：在 VM 建立目錄 $WINVM_DIR 失敗，兩個 ZIP 均未產生"; return 1; }
  tar -czf - --exclude='./target' --exclude='./dist' --exclude='./.git' . \
    | ssh -o BatchMode=yes "$WINVM_SSH" "tar -xzf - -C $WINVM_DIR" \
    || { echo "錯誤：同步原始碼到 VM 失敗" >&2; record_failure "Windows：同步原始碼到 VM 失敗，兩個 ZIP 均未產生"; return 1; }
  echo "==> [Windows] 在 VM 原生 MSVC 編譯 + 打包（package-windows.ps1 -Build）"
  local ps_args="-Build"
  if [ "$SKIP_TESTS" -eq 1 ]; then ps_args="-Build -SkipTests"; fi
  # VM 路徑轉反斜線供 PowerShell 使用
  local win_dir_bs
  win_dir_bs="$(printf '%s' "$WINVM_DIR" | tr '/' '\\')"
  # 編譯/打包失敗就停在這裡，絕不取回 VM 上舊的 ZIP 冒充新版。
  ssh -o BatchMode=yes "$WINVM_SSH" \
    "powershell -NoProfile -ExecutionPolicy Bypass -File \"$win_dir_bs\\scripts\\package-windows.ps1\" $ps_args" \
    || { echo "錯誤：VM 上 package-windows.ps1 執行失敗，不取回舊 ZIP" >&2; record_failure "Windows：VM 原生編譯/打包失敗（package-windows.ps1），不取回舊 ZIP"; return 1; }
  echo "==> [Windows] 取回 ZIP 到輸出資料夾"
  local rc=0 pair folder zip dest_dir
  for pair in "HTC-Home-Windows-x64 HTC-Home-Windows-x64.zip" \
              "HTC-Home-Windows-ARM64 HTC-Home-Windows-ARM64.zip"; do
    folder="${pair%% *}"
    zip="${pair##* }"
    dest_dir="$OUT_DIR/$folder"
    if ! mkdir -p "$dest_dir"; then
      echo "錯誤：無法建立資料夾 $dest_dir（macOS 桌面權限 TCC？稍後重跑即可）" >&2
      record_failure "Windows $zip：已在 VM 打包完成，但無法建立輸出資料夾 $dest_dir（TCC 權限？），未取回"
      rc=1
      continue
    fi
    if ! scp -o BatchMode=yes "$WINVM_SSH:$WINVM_DIR/dist/windows/$zip" "$dest_dir/$zip"; then
      echo "錯誤：取回 $zip 失敗" >&2
      record_failure "Windows $zip：已在 VM 打包完成，但取回到 $dest_dir/$zip 失敗"
      rc=1
      continue
    fi
    echo "  $dest_dir/$zip"
    if ! report_file "$dest_dir/$zip"; then
      record_failure "Windows $zip：已取回到 $dest_dir/$zip，但產物檢查（大小/hash）失敗"
      rc=1
    fi
  done
  return $rc
}

if ! mkdir -p "$OUT_DIR"; then
  echo "錯誤：無法建立輸出目錄 $OUT_DIR（macOS 桌面權限 TCC？）" >&2
  echo "尚未開始任何平台的封裝；請確認輸出目錄可寫後重跑，或用 --out 指定其他目錄。" >&2
  exit 1
fi
# 各平台獨立執行：一邊失敗不跳過另一邊，成敗逐項記入 FAILURES。
if [ "$DO_MAC" -eq 1 ]; then
  check_mac_prereqs
  build_mac || true
fi
if [ "$DO_WINDOWS" -eq 1 ]; then
  build_windows || true
fi

echo ""
echo "==================== 封裝結果 ===================="
if [ -n "$RESULTS" ]; then
  echo "成功產物："
  printf '%s\n' "$RESULTS"
else
  echo "  （無成功產物）"
fi
if [ -n "$FAILURES" ]; then
  echo "失敗項目：" >&2
  printf '%s\n' "$FAILURES" >&2
  echo "有失敗項目（見上），成功產物如上；修正後重跑即可，不會拿舊產物冒充。" >&2
  exit 1
fi
echo "全部完成。提醒：產物未簽章/未公證；Weather/News/Photos 為骨架佔位。"
