# Ptyxis Rust

> **非官方衍生專案。** Ptyxis Rust 是
> [Ptyxis](https://gitlab.gnome.org/chergert/ptyxis) 應用邏輯的獨立、非官方
> Rust 改寫版；Ptyxis 是由 Christian Hergert 與其貢獻者開發的 GNOME 終端機。
> 本專案與 Ptyxis 專案、其作者或 GNOME 無任何隸屬、背書或發布關係。
> 此處使用「Ptyxis」一名，僅用於指明本改寫所依據的上游專案。
> 與上游相同，本專案以 GPL-3.0-or-later 授權；授權全文見 [COPYING](COPYING)，
> 貢獻時適用的歸屬與授權規則見 [CONTRIBUTING.md](CONTRIBUTING.md)。
> English version: [README.md](README.md)。

Ptyxis Rust 是 Ptyxis 終端機應用邏輯的分階段 Rust 改寫。它刻意沿用與上游
相同的原生技術棧：GTK4、libadwaita 與 VTE。終端機的解析器／渲染器
**不會**以 Rust 重寫，也不會在 libadwaita 之上疊加自訂 GTK 主題。

開發用應用程式 ID 為 `dev.ptyxis.Rust`。這個中性 ID 可避免與已安裝的
Ptyxis 衝突，也不代表這是 GNOME 的官方發布版本。

> 狀態：第二期 0.2.6（profiles、palettes、preferences、一鍵套用已安裝 Ptyxis 主題、window dressing）。目前還不是上游的完整替代品。
> 逐項對照狀態見 [docs/PARITY.md](docs/PARITY.md)。

Window dressing 煙霧測試截圖（Xvfb，fake palette opacity 0.85；
header／分頁列與 terminal 背景同為 palette 色）：

![Ptyxis Rust window dressing](docs/assets/phase2.3-dressing.png)

## 功能

- 原生 GTK4/libadwaita 視窗與 `AdwTabView` 分頁
- 每個分頁內的遞迴分割窗格（split panes）
  - 向右分割與向下分割
  - 可拖曳的分隔線
  - 關閉窗格、聚焦下一個／上一個、均分大小
  - 最大化／還原單一窗格
  - 每個窗格都有獨立的 VTE 元件與 PTY
  - shell 透過 OSC 7 回報工作目錄時，新窗格與新分頁會繼承聚焦窗格的
    工作目錄
- 分頁與視窗標題跟隨聚焦窗格
- 複製、貼上、全選、新分頁、新視窗、關閉分頁／視窗
- 標頭列、分頁列、主選單、分割選單與終端機右鍵選單項目
- 10,000 行捲動緩衝（scrollback），預設字型 Monospace 10，可縮放
- 內建 GNOME 終端機色票（palette），明暗選擇跟隨 libadwaita 的
  `StyleManager`
- 工作階段版面儲存／還原：分頁、窗格樹、分割比例、聚焦與最大化窗格、
  每個窗格的工作目錄
- Benchmark 掛鉤與 `scripts/benchmark.sh`
- Profiles：UUID、預設 profile、建立／複製／重新命名／刪除（至少保留一個；
  使用被刪 profile 的 pane 自動改用預設）、每 pane 指派、新 tab/pane 繼承、
  header Profiles 選單、session 保存每 pane profile UUID（第一期 session
  仍可還原）
- 每 profile 字型、palette、透明度、scrollback 上限／行數、游標形狀／閃爍、
  audible/visual bell、bold/bright-bold、scroll on output/keystroke、
  login shell、custom command、initial directory 與 preserve-directory、
  exit action、cell scale、CJK ambiguous width、erase binding，皆即時套用、
  不重啟 shell
- 相容 `.palette` parser（light/dark、cursor/highlight/titlebar 等選填色、
  metadata）、palette selector（搜尋、預覽色票、明暗與來源標示）、使用者
  palette 目錄、`--import-palette=FILE`、唯讀發現已安裝 Ptyxis 的使用者
  palette，以及執行時唯讀讀取已安裝 Ptyxis binary 內建的 palette：解析
  ELF `.gresource.ptyxis` section（`.gresource`／`.gresource.*`）後在
  記憶體載入，不複製到磁碟、不散布；section headers 被 strip 時改掃描
  GResource blob magic 並驗證後採用。
  palette 發現是延遲的：selector 開啟、profile 引用非內建 palette、或套用
  已安裝主題時才執行，一般啟動不解析。上游
  244 個內建 palette 不整批複製進本專案：逐檔權利證據不完整（見 docs/PARITY.md），
- `AdwPreferencesWindow`（Ctrl+comma）：General、Appearance、Profiles 三頁，
  延遲建立、關閉釋放
- 設定使用自有 GSettings schema `dev.ptyxis.Rust`，build 時編譯並嵌入
  binary，`cargo run` 不需把 schema 安裝到系統，也不與已安裝 Ptyxis 衝突
- 唯讀匯入已安裝 Ptyxis 的 profiles（`--import-ptyxis-profiles` 或
  Preferences 入口），只複製使用者設過的值。匯入永不覆寫已自訂的
  profile：未自訂的出廠預設 profile 會合併匯入值；已自訂的 UUID 碰撞
  會建立可辨識的 `(Imported)` 副本（deterministic derived UUID）；重複
  匯入 idempotent，不會無限複製。結果報告 imported/merged/copied/skipped
  計數
- 一鍵 **Apply Installed Ptyxis Theme**（Preferences → Appearance，或
  `--apply-ptyxis-theme`）：以上述語意匯入已安裝 Ptyxis 的 profiles，把
  匯入的預設 profile 設為預設（GUI 會切換目前所有 pane；CLI 會遷移已存 session，執行中的 GUI 也會即時跟上外部 default 變更），並套用已支援
  的外觀設定：palette、透明度、字型、游標形狀／閃爍、bell、scrollback、
  interface style、scrollbar policy、text blink。palette 必須先能解析
  （內建、使用者、或自已安裝 binary 讀取）；找不到已安裝 Ptyxis 或其
  palette 時不改任何設定並報告原因
- Window dressing：每個視窗依 focused pane 的 profile palette、opacity
  與明暗 face 產生 CSS。視窗本身以 `alpha(palette background, opacity)`
  上色（fullscreen 不透明），中間容器與 VTE 背景保持透明，alpha 只疊
  一次；header／分頁列使用 titlebar 色（palette 有 `Titlebar*`／
  `SelectedTab*` 用之，缺值時照上游等效 shade/mix 公式衍生）。Popover、
  banner、visual bell keyframes、accent（`UseSystemAccent=false` 時
  Color4 mix background；system accent 不覆寫）、superuser/remote scarf（前景程序追蹤：sudo/SSH 執行中標題列與 tab bar 反紅/變色，結束回復）
  色同理衍生。opacity < 1 加 `transparent-background` class；開啟 blur
  且 GTK 4.24+ 時加 `backdrop-filter: blur(24px)`（是否真的模糊由
  compositor 決定）。切換 pane／tab／profile／palette／interface style／
  opacity 即時更新；split 不同 profile 時以 focused pane 為準，非聚焦
  pane 顯示聚焦 pane 的背景。Terminal padding 對齊上游
  `7px 6px 3px 6px`（Disable Padding 可移除），header 按鈕 flat，
  Split/Profiles 入口保留在 header
- 系統字型：profile 使用系統字型時讀 `org.gnome.desktop.interface`
  的 `monospace-font-name`（family 與 size），schema 不存在時 fallback
  Monospace 10；自訂字型用 profile font-name。Zoom delta 行為不變，
  apply-theme 報告顯示實際字型

## 在 Kubuntu / Ubuntu 上建置

安裝目前的 stable Rust 工具鏈（GTK 綁定需要 Rust 1.83 或更新版本；
Ubuntu 24.04 套件庫中的 Rust 版本太舊）與原生開發函式庫：

```bash
sudo apt update
sudo apt install build-essential pkg-config \
  libgtk-4-dev libadwaita-1-dev libvte-2.91-gtk4-dev libglib2.0-dev-bin
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

建置與執行：

```bash
cargo build --release
./target/release/ptyxis-rust
```

常用啟動方式：

```bash
./target/release/ptyxis-rust --working-directory "$HOME"
./target/release/ptyxis-rust --no-restore
./target/release/ptyxis-rust -- htop
./target/release/ptyxis-rust --standalone
./target/release/ptyxis-rust --present
./target/release/ptyxis-rust --preferences
./target/release/ptyxis-rust --tab-with-profile=UUID
./target/release/ptyxis-rust --import-palette=FILE.palette
./target/release/ptyxis-rust --import-ptyxis-profiles
./target/release/ptyxis-rust --apply-ptyxis-theme
```

工作階段版面儲存在 XDG 設定目錄下的 `dev.ptyxis.Rust/session.json`。
`--no-restore` 既不讀取也不儲存該檔案。Profiles 與 preferences 透過
GSettings 的 `dev.ptyxis.Rust` schema 儲存；使用者 palette 位於 XDG 資料
目錄下的 `dev.ptyxis.Rust/palettes/`。

## 安裝 .deb 套件（Kubuntu / Ubuntu）

可從本專案建置 Debian 套件：

```bash
scripts/build-deb.sh
sudo apt install ./dist/ptyxis-rust_0.2.14_amd64.deb
```

移除：

```bash
sudo apt remove ptyxis-rust
```

套件安裝 `/usr/bin/ptyxis-rust`、desktop entry（`dev.ptyxis.Rust`，含
「新視窗」與「偏好設定」動作）、原創 split-pane 圖示與 AppStream
metainfo，可在 KDE Kickoff／KRunner 與 Discover 中顯示。它與原版
Ptyxis 並存：binary 名稱、應用程式 ID 與設定皆獨立，因此不宣告衝突。
GSettings schema 仍嵌入 binary，套件不需系統 schema 或 maintainer
script。執行期相依（GTK4、libadwaita、VTE、GLib）在組包時以
`dpkg-shlibdeps` 推導。

## 全域快捷鍵（Meta+Return）與喚醒

本 app 為單一實例：再次啟動會喚醒既有視窗，不開新視窗。`--present`
把這個行為明示化，是全域快捷鍵的建議指令（app 沒在跑時也會啟動）：

```bash
/usr/bin/ptyxis-rust --present
```

KDE Plasma 6 可靠的綁定方式：

1. desktop entry 宣告了 `X-KDE-Shortcuts=Meta+Return`（與 Konsole
   相同機制），且為 `DBusActivatable` 並安裝 D-Bus service 檔。
   安裝 .deb 後開啟 System Settings > Shortcuts，搜尋
   「Ptyxis Rust」，啟動快捷鍵會出現在清單中，可重新綁定，KDE 也會
   提示衝突（例如 Meta+Return 已被 KWin 視窗操作佔用）。
2. 或手動新增：System Settings > Shortcuts > Add New > Command or
   Script，指令填 `/usr/bin/ptyxis-rust --present`，再指派
   Meta+Return，立即生效。用 `kwriteconfig6` 手寫
   `kglobalshortcutsrc` 要登出登入後才生效。

檢查既有綁定／衝突：

```bash
grep -rn 'Meta+Return' ~/.config/kglobalshortcutsrc
grep -i return ~/.config/kglobalshortcutsrc
```

另外，app 啟動時會向執行中的 KDE daemon 自行註冊 KGlobalAccel
component/action（「present」，預設 Meta+Return）。這是直接跟執行中
的 compositor 溝通，所以只要 app 在跑，就算 `kglobalshortcutsrc`
裡的 `_launch` service 綁定是舊的、KWin 從沒載入（手改設定檔與
`reloadConfig` 都已知會漏），Meta+Return 仍能喚醒視窗。它不會搶
daemon 裡已被其他 action 佔用的鍵，會尊重既有綁定與在 System
Settings 刻意解綁，可用 `PTYXIS_RUST_NO_GLOBAL_SHORTCUT=1` 停用。
它本身無法冷啟動 app，冷啟動仍靠上面的 `_launch` 綁定（方式 1
或 2）。註冊結果會寫進 `launch.log`（見下）。

已在執行時的 D-Bus 備援喚醒（`org.gtk.Actions`）：

```bash
gdbus call --session --dest dev.ptyxis.Rust \
  --object-path /dev/ptyxis/Rust \
  --method org.gtk.Actions.Activate present '[]' '{}'
```

### 診斷「按快捷鍵沒反應」

每次啟動都會把時間戳記的階段紀錄（args、renderer、session type、
activation token、registry 視窗數、KWin fallback 結果、panic）append
到 `~/.local/state/dev.ptyxis.Rust/launch.log`（同時輸出 stderr，
超過 256 KiB 輪替）。按快捷鍵後 log 沒有新行，代表快捷鍵根本沒觸發
（綁定／衝突問題，見上）；有新行但沒視窗，log 會顯示啟動停在哪一步。
前台對照檢查：

```bash
ptyxis-rust                 # 在終端看 stderr
GSK_RENDERER=gl ptyxis-rust # renderer 對照（預設 cairo）
ptyxis-rust --no-restore    # session restore 對照
ldd /usr/bin/ptyxis-rust    # 函式庫解析
tail -n 50 ~/.local/state/dev.ptyxis.Rust/launch.log
```

## 鍵盤快捷鍵

快捷鍵採用原版 Ptyxis 的鍵名與預設，可在 Preferences → Shortcuts 完整
自訂（點選列、按下新鍵，Esc 取消、Backspace 清除，衝突會清除另一綁定）。
`--apply-ptyxis-theme` 與 `--import-ptyxis-profiles` 也會匯入你在原版
Ptyxis 自訂的快捷鍵，Ctrl+C 複製／Ctrl+V 貼上／Ctrl+F 搜尋等規則照單
全收。複製語意照原版：有選取時複製、無選取時按鍵送進 shell（Ctrl+C
仍可中斷）。啟用「Ctrl-scroll Zoom」（原版預設）時 Ctrl+滾輪縮放目前
分頁，zoom level 為原版 -14..+14（倍率 1.2^(level/2)）、每分頁獨立，
新分頁繼承目前分頁的 zoom。搜尋（預設 Ctrl+Shift+F）開啟 find bar，
含上一個／下一個、Match Case、Whole Words、Regex。分割窗格快捷鍵為
新增，使用 Ctrl+Shift 組合。

| 動作 | 快捷鍵 |
|---|---|
| 新分頁 | Ctrl+Shift+T |
| 新視窗 | Ctrl+Shift+N |
| 關閉分頁 | Ctrl+Shift+W |
| 關閉視窗 | Ctrl+Shift+Q |
| 複製 | Ctrl+Shift+C |
| 貼上 | Ctrl+Shift+V |
| 全選 | Ctrl+Shift+A |
| 向右分割 | Ctrl+Shift+D |
| 向下分割 | Ctrl+Shift+E |
| 關閉窗格 | Ctrl+Shift+X |
| 聚焦下一個窗格 | Ctrl+Alt+Tab |
| 聚焦上一個窗格 | Ctrl+Alt+Shift+Tab |
| 等分窗格 | Ctrl+Shift+0 |
| 最大化／還原窗格 | Ctrl+Shift+Enter |
| 放大／縮小／重設縮放 | Ctrl+Plus / Ctrl+Minus / Ctrl+0、Ctrl+滾輪 |
| 搜尋 | Ctrl+Shift+F |
| 全螢幕 | F11 |
| 偏好設定 | Ctrl+comma |

AdwTabView 內建的分頁導覽快捷鍵同樣可以使用。

## 效能與記憶體

光靠 Rust 不會讓 GTK/VTE 終端機變快：GTK、libadwaita、VTE、字型、
捲動緩衝與 GPU 資源才是主要成本。因此第一期避免在未聚焦窗格輪詢、
共用視窗層級的字型／色彩狀態、延後非核心功能、在關閉時釋放窗格／分頁
參照，並在關閉後排程延遲的 `malloc_trim`。完整 palette catalog（自
原版 binary 讀入的數百個 palette）在 selector／Preferences 關閉後卸載，
只保留使用中的 palette；Preferences 視窗樹關閉時真正釋放。Release
build 使用 fat LTO 與 panic=abort，縮小常駐 text/unwind 頁面。捲動緩衝維持上游預設的
10,000 行，不以縮減它來美化記憶體數字。

在 Xvfb 下執行 smoke／相對 benchmark：

```bash
cargo build --release
scripts/benchmark.sh
```

它會回報應用程式的首幀時間戳、多種分頁／窗格形狀下的閒置 PSS/RSS，
以及一次大量輸出測試。Xvfb／VM 數字僅供 smoke 與相對量測；最終效能
宣稱需要在目標筆電與桌面工作階段上，與上游 Ptyxis 做同條件量測。

## 測試

```bash
cargo test
cargo build --release
```

窗格樹、工作階段版面、profile store、palette parser 與 GSettings 持久化模型有單元測試。GUI smoke 測試可用：

```bash
PTYXIS_RUST_STANDALONE=1 \
PTYXIS_RUST_BENCH_PANES=2 \
PTYXIS_RUST_EXIT_AFTER_MS=3000 \
xvfb-run -a ./target/release/ptyxis-rust --no-restore
```

## 0.2.1 已修復／仍未驗證

- 修復 Preferences 點「Import Profiles from Installed Ptyxis」時的 crash
  （`RefCell already mutably borrowed`）：匯入結果先取出、settings borrow
  先釋放，才執行任何 callback。同類 borrow 跨 callback pattern 已一併
  從 profile 複製／刪除、tab/pane 套用、paned 位置更新、視窗／分頁
  拆除路徑移除。
- 修復上游 default profile UUID 與出廠預設碰撞時匯入被默默 skip 的
  問題（語意見上方功能列表）。
- Preferences 三頁改為只建立一次；只有 Appearance 的 palette group 與
  Profiles groups 會刷新，並以 idle coalesce 合併，不再每次 profile
  操作重建三頁。勾選標記改用文字 label 取代 `GtkImage`；tab bar 不再
  expand tabs（與上游一致），處理 `AdwTabBox` 負 min-width warning。
- 仍未在目標筆電（Kubuntu、GTK 4.24／libadwaita 1.10）驗證：大量重複
  的 `GtkImage` baseline warnings 是否消失。VM 的 GTK 4.14／libadwaita
  1.5 同操作序列前後皆為 0 次、無法重現；其他 GTK/libadwaita app 也有
  相同 warning 回報，可能是上游／icon theme 行為。無論如何，重建放大
  已消除。
- MESA Xe「experimental platform」與 at-spi accessibility bus 訊息來自
  執行環境，不是本 app 的 bug。

## 上游與授權

本專案是依據 [Ptyxis](https://gitlab.gnome.org/chergert/ptyxis) 的設計與
行為進行的衍生改寫，審計基準為上游 commit `fb36d7d`。內建 GNOME 色票
已安裝 Ptyxis 的 palette 只在執行時自使用者自己的 binary 讀入記憶體，不複製進本 repo 或套件。數值沿用上游的 `src/palettes/gnome.palette`。

本專案以 GPL-3.0-or-later 授權，見 [COPYING](COPYING)。複製上游素材、
應用程式 ID 與發布本 repo 的規則記錄於 [CONTRIBUTING.md](CONTRIBUTING.md)。

功能矩陣：[docs/QA.md](docs/QA.md)（`scripts/qa-matrix.py`，可在 Xvfb 重跑）。
