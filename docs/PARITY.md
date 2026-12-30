# Ptyxis Rust 改寫功能對照矩陣（PARITY）

> 上游基準：Ptyxis `fb36d7d`（`52.alpha`，見 `meson.build` 的 `version: '52.alpha'`）。
> 本文件區分三種來源：**原版有**（上游已存在）、**第一期新增**（上游沒有、Rust 版第一期加入，主要是 split panes）、**後續待補**（原版有但第一期不做或只做部分）。
> 第一期範圍：視窗 / tabs / 遞迴 split panes / 每 pane 獨立 PTY / 基本 copy-paste-select / new tab・window / split・close・focus 快捷鍵與選單 / scrollback 10000 / session layout model 序列化 / benchmark 骨架。
> 第二期範圍：profiles（UUID/label/預設/CRUD、每 pane 指派、session 保存）、相容 `.palette` parser/selector/匯入/使用者與已安裝 Ptyxis 使用者 palette 唯讀發現、AdwPreferencesWindow（General/Appearance/Profiles）、自有 GSettings schema `dev.ptyxis.Rust`（build 時編譯並嵌入，`cargo run` 不需系統安裝 schema）、唯讀匯入已安裝 Ptyxis profiles。Palette 權利結論：上游 244 個 palette 中 217 個標示衍生自 Gogh、27 個無來源、檔內無 Author/Source/License 欄位、樹內無 Gogh 授權文本，證據不足以逐項確認權利，因此不整批複製；只內建既有 GNOME 色票與自製 Ptyxis Rust palette；0.2.2 起執行時唯讀解析已安裝原版 binary 的 ELF `.gresource.ptyxis` section（0.2.6：apply 後 default/session/live pane 必切到套用結果（同 UUID 已自訂 profile 碰撞 regression 覆蓋），Preferences 依上游層級簡化（常用項在前、進階收 expander）。0.2.5 修正：gnome.compile_resources 以 c_name 命名 section，先前只找 `.gresource` 導致實機找不到；現接受 `.gresource`/`.gresource.*` 並在 section headers 被 strip 時掃描 GResource magic fallback）（`/org/gnome/Ptyxis/palettes/`），在記憶體載入其內建 palette 供 selector 與主題套用，不複製到磁碟、不進 repo/deb。搜尋路徑含 PATH、/usr/bin、/usr/local/bin、Flatpak user/system（org.gnome.Ptyxis 與 app.devsuite.Ptyxis），排除自家 binary；找不到安靜降級並在 Preferences/CLI 報告。優先序 user > installed > builtin，同 id 去重。
> 狀態欄是第二期實作狀態：`done` = 已實作並經編譯/煙霧或單元測試驗證；`partial` = 只做子集（備註寫明子集）；`todo` = 尚未做、後續補齊。本表不宣稱完整對齊已完成。
> 證據欄為上游相對路徑；「—」表示第一期新增、無上游對應。介面技術前提：原版為 GTK 4 + libadwaita + VTE（`README.md`、`meson.build`：GLib ≥ 2.90、GTK ≥ 4.14、libadwaita ≥ 1.8、VTE ≥ 0.79、JSON-GLib ≥ 1.6、libdex ≥ 1.3）；Rust 版續用 gtk4 / libadwaita / vte4，不重寫 VTE。

## 1. 視窗、Tabs 與 Panes

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| 應用視窗（AdwApplicationWindow）、header bar、主選單 | 原版有 | done | `src/ptyxis-window.ui`、`src/ptyxis-window.c` | 主選單含 interface style、zoom、new tab/window、tab overview、fullscreen、preferences、shortcuts、about；第一期選單只保留已實作項 |
| 多視窗 | 原版有 | partial | `src/ptyxis-window.ui`（`win.new-window`）、`src/ptyxis-application.c` | 每視窗獨立 tab 集合與 layout |
| Tabs（AdwTabView / AdwTabBar） | 原版有 | done | `src/ptyxis-window.ui`、`src/ptyxis-tab.ui`、`src/ptyxis-tab.c` | tab 內含 banner + scrolled window + terminal（原版一 tab 一 terminal） |
| 新 tab / 新視窗按鈕與 split button 下拉（profiles + containers 可搜尋選單） | 原版有 | partial | `src/ptyxis-window.ui`（`new_tab_box`、`profiles_popover`、`menu_search`）、`src/ptyxis-profiles-menu.c` | 第二期：header Profiles 選單可切換目前 pane profile、以 profile 開新 tab；containers 與搜尋過濾 todo |
| 新 tab 位置（last / next） | 原版有 | done | `src/org.gnome.Ptyxis.gschema.xml.in`（`new-tab-position`）、`src/ptyxis-preferences-window.ui` | 第二期 GSettings 設定即時套用於新 tab 插入位置 |
| Tab 切換（前/後、Alt+1..0、last）、移動左右、detach 到新視窗 | 原版有 | partial | `src/ptyxis-shortcuts.defs`、`src/ptyxis-window.ui`（`tab_menu`、`tab.focus`、`page.move-left/right`、`page.detach`） | 第一期：點選切換 + 基本快捷鍵（見 §8）；detach、move、focus-tab-N 視快捷鍵表決定，預設 todo |
| Tab 右鍵選單（move、pin/unpin、set title、close others、close） | 原版有 | partial | `src/ptyxis-window.ui`（`tab_menu`） | 第一期只做 close（與 split 選單共用）；其餘 todo |
| Tab 中鍵行為（close / paste / nothing） | 原版有 | todo | `src/org.gnome.Ptyxis.gschema.xml.in`（`tab-middle-click`） | |
| Tab 標題 / 副標題（OSC title、cwd/file URI、執行中命令）、手動 set title、ignore-osc-title、disable-dynamic-title | 原版有 | partial | `src/ptyxis-tab.ui`（`window-title`、`current-*-uri-changed`）、`src/ptyxis-title-dialog.ui`、gschema `ignore-osc-title`/`disable-dynamic-title` | 第一期：VTE 預設標題顯示即可；手動改名與兩個開關 todo |
| Tab 圖示（容器 runtime/name、進度 hint/value） | 原版有 | todo | `src/ptyxis-tab.ui`（`termprop-changed::vte.container.*`、`vte.progress.*`） | 含 OSC 進度顯示 |
| 窄視窗適配（≤400px breakpoint、底部列、bottom sheet 選單） | 原版有 | todo | `src/ptyxis-window.ui`（`narrow_breakpoint`、`narrow_bottom_bar`）、`NEWS` 52.alpha | |
| 全螢幕切換與 fullscreen header 收合、leave-fullscreen 按鈕 | 原版有 | partial | `src/ptyxis-window.ui`（`PtyxisFullscreenBox`、`restore_button`）、`src/ptyxis-fullscreen-box.c` | CLI `--fullscreen` 一併 todo（§13） |
| 視窗尺寸還原 / 預設 columns×rows（80×24） | 原版有 | partial | gschema `restore-window-size`/`window-size`/`default-columns`/`default-rows`、`src/ptyxis-preferences-window.ui` | 第一期固定 1100×700；視窗尺寸還原 todo |
| 遞迴 split panes（水平/垂直分割、巢狀） | 第一期新增 | done | —（上游無 split；`src/ptyxis-tab.ui` 一 tab 只有一個 `PtyxisTerminal`） | pane tree 模型；分割繼承 profile/cwd 的規則需在設計文件定案 |
| Split 分隔線拖曳調整比例、focus pane 視覺指示 | 第一期新增 | partial | — | 比例寫入 layout model |
| 關閉 pane（最後一個 pane 關閉時關 tab）、關 tab/視窗 | 第一期新增＋原版有 | partial | 原版 close 見 `src/ptyxis-window.ui`（`page.close`、`window.close`） | 含前景程序時的確認對話框見 §9，第一期 partial |
| Pane focus 切換（方向鍵式快捷鍵 + 點選） | 第一期新增 | partial | — | 快捷鍵定義見 §8 |

## 2. 終端核心（VTE）

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| VTE 終端渲染、輸入、resize（SIGWINCH）、像素捲動 | 原版有 | partial | `src/ptyxis-terminal.ui`（`VteTerminal`、`scroll-unit-is-pixels`）、`src/ptyxis-tab.ui` | 每 pane 一個 VTE widget |
| 每 tab/pane 獨立 PTY 與子程序 | 原版有（經 agent） | done | `agent/org.gnome.Ptyxis.Agent.xml`（`CreatePty`/`CreatePtyProducer`/`Spawn`）、`src/ptyxis-client.c` | 第一期改為程序內直接建立 PTY（不經 agent）；agent 架構 todo（§10） |
| 啟動 shell（偏好 shell 偵測、login shell、custom command） | 原版有 | partial | `agent/org.gnome.Ptyxis.Agent.xml`（`GetPreferredShell`）、gschema profile `login-shell`/`use-custom-command`/`custom-command` | 第二期：profile login shell/custom command 已套用於新 pane/tab；偏好 shell 偵測仍為 `$SHELL`/bash |
| Scrollback 10000 行 | 原版有 | done | gschema profile `scrollback-lines` 預設 10000、`limit-scrollback` | 第二期 profile limit/lines 即時套用，含無上限 |
| Scroll on keystroke / on output | 原版有 | done | gschema profile `scroll-on-keystroke`（預設 true）/`scroll-on-output` | 第二期 profile 開關即時套用 |
| 捲軸政策（never/system/always） | 原版有 | done | gschema `scrollbar-policy`、`src/ptyxis-preferences-window.ui` | 第二期 General 設定即時套用 |
| Reset / Reset and Clear | 原版有 | done | `src/ptyxis-terminal.ui`（`tab.reset`）、gschema shortcuts `reset`/`reset-and-clear` | |
| Read-only 模式 | 原版有 | todo | `src/ptyxis-terminal.ui`（`win.tab.read-only`） | |
| Zoom（in/out/one、Ctrl+scroll 縮放、字型大小增減訊號） | 原版有 | done | gschema shortcuts `zoom-*`、`enable-zoom-scroll-ctrl`、`src/ptyxis-tab.ui`（`increase/decrease-font-size`） | |
| 視窗尺寸 popup（columns×rows overlay、可關閉） | 原版有 | todo | `src/ptyxis-terminal.ui`（`size_revealer`）、gschema `show-window-size`、`NEWS` 52.alpha | |
| 指標自動隱藏、padding 開關 | 原版有 | partial | `src/ptyxis-terminal.ui`（`pointer-autohide`）、gschema `disable-padding` | 第二期 profile cursor shape/blink 即時套用（上游為全域，Rust 版 per-profile）。0.2.3：VTE padded 7px 6px 3px 6px 對齊上游，disable-padding 即時移除；pointer-autohide todo |
| 字型（系統等寬 / 自訂字型選擇） | 原版有 | partial | gschema `use-system-font`/`font-name`、`src/ptyxis-preferences-window.ui`（`settings.select-custom-font`） | 第二期：profile font family/size 即時套用（上游為全域設定，Rust 版擴充為 per-profile）。0.2.3：use-system-font 讀 org.gnome.desktop.interface monospace-font-name（family+size，schema 缺失 fallback Monospace 10），不再固定 Monospace family 混搭 profile size；apply-theme 報告顯示實際字型。字型選擇對話框、桌面 monospace 設定變更即時監聽 todo |
| 游標形狀（block/ibeam/underline）與閃爍模式 | 原版有 | done | gschema `cursor-shape`/`cursor-blink-mode` | 第二期 profile cursor shape/blink 即時套用（上游為全域，Rust 版 per-profile）。0.2.3：VTE padded 7px 6px 3px 6px 對齊上游，disable-padding 即時移除；pointer-autohide todo |
| 文字閃爍模式（never/focused/unfocused/always） | 原版有 | done | gschema `text-blink-mode` | |
| Backspace/Delete erase binding、CJK ambiguous width、bold-is-bright、cell width/height scale | 原版有 | partial | gschema profile `backspace-binding`/`delete-binding`/`cjk-ambiguous-width`/`bold-is-bright`/`cell-*-scale`、`src/ptyxis-tab.ui` bindings | 註：bold-is-bright 已自偏好 UI 移除但保留 GSetting（`NEWS` 49.alpha） |
| Word char exceptions（選字邊界） | 原版有 | todo | gschema `word-char-exceptions` | |
| Shell integration（OSC 7 cwd、OSC 777 container、shell-precmd/preexec、legacy OSC777） | 原版有 | partial | `src/ptyxis-terminal.ui`（`enable-legacy-osc777`）、`src/ptyxis-tab-notify.h`、`README.md`（JHBuild OSC 777 範例） | 第一期已接 OSC 7 cwd 並用於 split/new tab 繼承與 session；無 OSC 7 時繼承啟動 cwd。OSC 777/precmd/preexec todo |
| 子程序環境變數 `PTYXIS_VERSION` / `PTYXIS_PROFILE` / `PTYXIS_TAB` | 原版有 | todo | `man/ptyxis.1.in` ENVIRONMENT | 第一期 pane 是否需要對應變數待定 |
| 程序結束行為（exit-action：none/restart/close） | 原版有 | partial | gschema profile `exit-action`（預設 close） | 第一期：shell 結束關 pane/tab；restart/none 與 banner 提示 todo（banner 見 `src/ptyxis-tab.ui` `AdwBanner`） |

## 3. 剪貼簿、選取、連結與拖放

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| Copy / Paste（快捷鍵 + 右鍵選單） | 原版有 | partial | `src/ptyxis-terminal.ui`（`clipboard.copy/paste`）、gschema shortcuts `copy-clipboard`/`paste-clipboard` | 基本 copy-paste-select 為第一期範圍 |
| 滑鼠選取、Select All / Select None | 原版有 | partial | `src/ptyxis-terminal.ui`（`terminal.select-all`）、gschema shortcuts `select-all`/`select-none` | VTE 內建選取 |
| Copy as HTML | 原版有 | todo | `src/ptyxis-terminal.ui`（`clipboard.copy-as-html`） | |
| 複製後 toast 提示 | 原版有 | done | gschema `toast-on-copy-clipboard`、`src/ptyxis-window.ui`（`AdwToastOverlay`） | |
| 貼上保護 / bracketed paste 等 VTE 行為 | 原版有（VTE） | partial | `src/ptyxis-terminal.c`（細節未逐行盤點） | 第一期採 VTE 預設；原版額外處理待查證後補列 |
| OSC 8 hyperlink、hover URI 標籤、開啟/複製連結 | 原版有 | todo | `src/ptyxis-terminal.ui`（`allow-hyperlink`、`hover_uri_revealer`、`terminal.open-link`、`clipboard.copy-link`）、`NEWS` 52.alpha | |
| 內建連結 regex（URL/file/www-ftp/voip/email/news-man、mailto） | 原版有 | todo | `src/terminal-regex.h`、`NEWS` 49.alpha（mailto） | match-clicked 處理見 `src/ptyxis-tab.ui` |
| Custom links（regex pattern + `$1` 目標 URL、編輯器 UI） | 原版有 | todo | gschema profile `custom-links`（`a(ss)`）、`src/ptyxis-custom-link*.c/.ui`、`src/ptyxis-custom-link-editor.ui` | 偏好與 profile 編輯器皆有清單入口 |
| 拖放（檔案/URI 拖入終端、drop highlight、document portal 路徑處理） | 原版有 | todo | `src/ptyxis-terminal.ui`（`GtkDropTargetAsync`、`drop_highlight`）、`NEWS` 50.alpha/52.alpha | |
| 右鍵/鍵盤 context menu（popup-menu、Menu 鍵） | 原版有 | partial | `src/ptyxis-terminal.ui`（`menu.popup`、`terminal_menu`） | 第一期選單只含 copy/paste/select-all 與 split/close 項 |

## 4. 尋找（Find）

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| Find bar（搜尋 scrollback、上/下一個、Enter/Shift+Enter） | 原版有 | done | `src/ptyxis-find-bar.ui`、`src/ptyxis-find-bar.c`、`src/ptyxis-window.ui`（`find_bar_revealer`） | |
| 搜尋選項（match case、whole words、regex） | 原版有 | done | `src/ptyxis-find-bar.ui`（`search_options` popover） | |
| Search 快捷鍵（Ctrl+Shift+F）與選單入口 | 原版有 | done | gschema shortcuts `search`、`src/ptyxis-terminal.ui`（`win.search`） | 第一期不綁此鍵，避免與後續衝突需先保留 |

## 5. Profiles

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| Profile 模型（UUID、label、GSettings relocatable schema） | 原版有 | done | gschema profile schema、`src/ptyxis-profile.c`、`src/ptyxis-settings.c` | 第二期自有 schema `dev.ptyxis.Rust.Profile`，路徑 `/dev/ptyxis/Rust/Profiles/<uuid>/`；損壞/空清單回復預設 profile |
| Profiles 清單、新增/刪除、設為預設、複製 UUID | 原版有 | partial | `src/ptyxis-preferences-window.ui`（Profiles 頁）、`src/ptyxis-profile-row.ui`、`src/ptyxis-profile-editor.ui`（`profile.delete`、`uuid.copy`）、gschema `default-profile-uuid`/`profile-uuids` | |
| Profile 編輯器（palette、opacity、bold-is-bright、cell scale、proxy、custom command、login shell、default container、preserve container/directory、exit action、scroll、scrollback、erase binding、CJK width、custom links） | 原版有 | partial | `src/ptyxis-profile-editor.ui` | 注意 opacity 列在編輯器 UI 為 `visible=false`，偏好 Appearance 頁另有 opacity 控制 |
| 以 profile 開新 tab（選單、CLI `--tab-with-profile`） | 原版有 | partial | `src/ptyxis-window.ui` profiles 選單、`man/ptyxis.1.in` | |
| 變更現有 tab 的 profile（Change Profile 對話框） | 原版有 | done | `src/ptyxis-terminal.ui`（`win.set-profile`）、`src/ptyxis-profile-dialog.ui`、`NEWS` 50.alpha | |
| Profile 不存在時 fallback 預設 profile | 原版有 | done | `NEWS` 50.alpha | |

## 6. Palettes 與外觀

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| 內建 palettes（大量 `.palette` 檔、light/dark 雙色票） | 原版有 | partial | `src/palettes/*.palette`（約 240 個，含 `gnome.palette`、`linux.palette` 等）、`src/ptyxis-palette.c` | 內建 GNOME 與自製 Ptyxis Rust 兩組；0.2.2 起 selector 併入執行時自已安裝原版 binary GResource 唯讀讀取的全部內建 palette（origin=Installed Ptyxis，Primary/Show all/搜尋/預覽正常），不複製散布。未安裝原版時只有內建兩組，故仍 partial |
| Palette 選擇器（預覽格、Show All Palettes、primary 集合） | 原版有 | done | `src/ptyxis-preferences-window.ui`（Palette 群組）、`src/ptyxis-palette-preview.ui`、`man/ptyxis.1.in`（`Primary` 鍵） | |
| 套用已安裝 Ptyxis 主題（一鍵） | 原版無此功能（Rust 版新增） | done | — | 0.2.2：Preferences Appearance「Apply Installed Ptyxis Theme」與 `--apply-ptyxis-theme`；讀原版 default profile（palette/opacity/cursor/bold/scrollback 等）與 general 外觀（interface style/font/cursor/bell/scrollbar/text blink），以 merged/copied/idempotent 語意匯入、設為預設、GUI 切換所有 pane；palette 先驗證可解析，失敗不改設定並報告。0.2.3 起 window dressing 隨主題套用（見下） |
| 使用者 palettes（`~/.local/share/<app-id>/palettes/`、user palettes 載入） | 原版有 | done | `README.md`、`man/ptyxis.1.in` PALETTE FILES、`src/ptyxis-user-palettes.c` | 第二期 parser 相容上游容錯（單面複製雙槽、只給一面失敗、選填壞色多半吞掉、SelectedTab 壞色整檔失敗）；selector 開啟才延遲載入/快取；自有目錄優先於上游使用者目錄與內建，同 id 去重 |
| `--import-palette=FILE` 匯入 | 原版有 | done | `README.md`、`src/ptyxis-early-options-private.h`（`palette` 欄位）、`NEWS` 49.alpha | |
| Palette 進階鍵（UseSystemAccent、selected tab background、superuser/remote/bell 色） | 原版有 | partial | `man/ptyxis.1.in`、`NEWS` 50.alpha/52.alpha | 0.2.3：parser 讀 SelectedTabHover/ActiveBackground，dressing 套用 accent（system accent 不覆寫）/selected tab/bell/scarf 色；sudo/SSH 程序偵測觸發 scarf 仍 todo（§11），故 partial |
| Window dressing（palette 色套用到視窗/titlebar） | 原版有 | partial | `src/ptyxis-window-dressing.c`、`README.md` | 0.2.3：per-window 唯一 class + CssProvider（idle coalesce），依 focused pane profile palette/opacity/明暗產生 CSS；window `alpha(bg,opacity)`、fullscreen 不透明、容器鏈與 VTE 透明（alpha 只疊一次）、header/tabbar/windowhandle titlebar 色、selected tab（缺值以 titlebar fg wash 協調）、popover contents/arrow、banner、visual bell keyframes、accent、superuser/remote scarf CSS；缺值照上游 shade/mix 公式衍生並有單元測試。未完：tab overview dressing（overview 本身 todo）、scarf 觸發偵測、split 非聚焦 pane 背景跟隨 focused pane、KDE 合成透明/blur 實機未驗證。0.2.4：修 backdrop header 白色（CSS mix 語意），VM 功能矩陣見 docs/QA.md |
| 透明度（profile opacity 0–1）與背景模糊 | 原版有 | partial | gschema profile `opacity`、gschema `blur-background`、`src/ptyxis-preferences-window.ui` | 0.2.3：opacity 套到 window background alpha（不再疊 VTE alpha 變黑），<1 加 `transparent-background`、>=1 移除；blur 開且透明時 GTK 4.24+ 送 `backdrop-filter: blur(24px)`（舊 GTK 不送以免 parser warning），實際模糊由 compositor 決定，KDE 實機未驗證 |
| Interface style（system/light/dark 主題選擇器） | 原版有 | done | gschema `interface-style`、`src/ptyxis-theme-selector.ui`、`src/ptyxis-window.ui`（`interface-style` custom menu item） | 第二期 General/Appearance 可選 system/light/dark，palette face 跟隨 StyleManager |

## 7. Preferences（全域偏好）

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| Preferences 對話框（Appearance / Behavior / Shortcuts / Profiles 四頁、可搜尋） | 原版有 | partial | `src/ptyxis-preferences-window.ui`（`search-enabled`）、`src/ptyxis-preferences-window.c` | 第二期 AdwPreferencesWindow 三頁 General/Appearance/Profiles、可搜尋、延遲建立、關閉釋放；Shortcuts 頁已做（0.2.7，錄製/Esc/Backspace 清除/衝突清除） |
| Appearance：palette、opacity、blur、字型、cell scale、blinking text、cursor | 原版有 | partial | `src/ptyxis-preferences-window.ui` Appearance 頁 | 細項見 §2/§6 |
| Behavior：new tab position、restore session/window size、a11y、bell、dynamic title、scrollbar、scroll on keystroke/output、scrollback、login shell、preserve directory、exit action、erase binding、CJK width、custom links | 原版有 | partial | `src/ptyxis-preferences-window.ui` Behavior 頁 | 部分項目實際綁 profile 設定（scrollback、login shell 等），全域/ profile 分工需照原版查證 |
| Set as Default Terminal | 原版有 | todo | `src/ptyxis-preferences-window.ui`（`app.make-default`） | 涉及 portal/桌面整合，機制未逐行盤點 |
| GSettings 持久化（app / profile / shortcuts 三組 schema） | 原版有 | partial | `src/org.gnome.Ptyxis.gschema.xml.in`、`src/ptyxis-settings.c` | 第二期自有 `dev.ptyxis.Rust` schema（不與原版衝突），build 時以 glib-compile-schemas 編譯並嵌入 binary，啟動時 materialize 到 user cache，`cargo run` 與安裝後皆可載入；shortcuts schema 全表（上游 40 鍵 + split 7 鍵），apply/import 匯入上游自訂值；session layout 仍自訂 JSON |

## 8. Shortcuts（快捷鍵）

原版快捷鍵全部可自訂、存於 GSettings shortcuts schema（`src/ptyxis-shortcuts.defs` 共 39 個、`src/ptyxis-shortcut-row.ui`、`src/ptyxis-shortcut-accel-dialog.ui`，含重設為預設、見 `NEWS` 50.beta）。0.2.7 起全部綁定讀 Shortcuts 設定即時生效，Preferences Shortcuts 頁可錄製，apply/import 匯入上游自訂值；未實作 action（tab-overview/detach/set-title/undo-close-tab）的鍵值保存不遺失；下表「第一期」指該動作是否在第一期可用。

| 動作 | 原版預設 | 第一期 | 證據 |
|---|---|---|---|
| copy-clipboard / paste-clipboard | Ctrl+Shift+C / V | partial | gschema shortcuts、`src/ptyxis-terminal.ui` |
| new-tab / new-window | Ctrl+Shift+T / N | partial | gschema shortcuts、`src/ptyxis-window.ui` |
| close-tab / close-window | Ctrl+Shift+W / Q | partial | close-tab 關整個 tab；close-pane 另用 Ctrl+Shift+X |
| split 右 / split 下（`split-right`/`split-down`） | —（原版無） | partial | Ctrl+Shift+D / Ctrl+Shift+E |
| close-pane | —（原版無） | partial | Ctrl+Shift+X；最後一個 pane 關閉時關 tab |
| focus pane next/previous | —（原版無） | partial | Ctrl+Alt+Tab / Ctrl+Alt+Shift+Tab；方向式 focus todo |
| select-all / select-none | Ctrl+Shift+A / （未綁） | partial | select-all done；select-none todo |
| search | Ctrl+Shift+F | todo | §4 |
| tab-overview | Ctrl+Shift+O | todo | §9 |
| preferences / show-keyboard-shortcuts | Ctrl+, / Ctrl+? | partial | §7；show-keyboard-shortcuts 開偏好 Shortcuts 頁 |
| zoom-in / zoom-out / zoom-one | Ctrl++ / Ctrl+- / Ctrl+0 | done | per-tab level -14..14、Ctrl+scroll、enable-zoom-scroll-ctrl |
| toggle-fullscreen | F11 | partial | fullscreen header 收合 todo |
| reset / reset-and-clear | （未綁） | todo | §2 |
| popup-menu / primary-menu / tab-menu | Shift+F10 / F10 / Alt+, | partial | 第一期 context menu 以滑鼠右鍵為主；鍵盤入口 todo |
| move-previous/next-tab | Ctrl+Page_Up/Down | todo | |
| move-tab-left/right、detach-tab | Ctrl+Shift+Page_Up/Down、（未綁） | todo | |
| close-other-tabs、undo-close-tab | （未綁）、Ctrl+Shift+Alt+T | todo | undo-close 需保存已關 tab 狀態 |
| focus-tab-1..10、focus-tab-last | Alt+1..9、Alt+0、（未綁；NEWS 50.beta 另提 Alt+9 為 last，待查證） | todo | gschema 與 NEWS 描述不一致，列入不確定項 |
| set-title | （未綁） | todo | §1 |
| 快捷鍵自訂 UI 與持久化 | — | done | `src/ptyxis-preferences-window.ui` Shortcuts 頁 |

## 9. Tab Overview、Pinned 與 Session

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| Tab overview（AdwTabOverview、預覽、新 tab 按鈕） | 原版有 | todo | `src/ptyxis-window.ui`（`tab_overview`、`enable-new-tab`）、`README.md` | |
| Pin / unpin tab | 原版有 | todo | `src/ptyxis-window.ui`（`tab.pin`/`tab.unpin`）、`README.md`（pinned tabs 可還原） | |
| Session 儲存/還原（tabs、profile、cwd、container、pinned、視窗） | 原版有 | partial | `src/ptyxis-session.c/.h`（load/save/flush/restore）、gschema `restore-session`、`NEWS` 52.alpha（dock 開新視窗還原） | 第二期 session v2 保存每 pane profile UUID，v1 舊 session 相容（還原為預設 profile）；container、pinned、視窗尺寸還原 todo |
| 關閉確認（前景程序執行中 prompt-on-close、close dialog） | 原版有 | partial | gschema `prompt-on-close`、`src/ptyxis-close-dialog.c`、`agent/org.gnome.Ptyxis.Agent.xml`（`HasForegroundProcess`） | 第一期若無前景程序偵測，至少 close window/tab 行為需定案；完整版 todo |
| Logout inhibitor（前景程序時抑制登出、可關閉） | 原版有 | todo | gschema `inhibit-logout`、`NEWS` 50.alpha | 涉及 GtkApplication inhibit |
| Needs-attention 標記（tab 需注意狀態） | 原版有 | todo | `src/ptyxis-tab-notify.h`（`ptyxis_tab_set_needs_attention`） | 與通知連動（§17） |

## 10. 容器與 Agent（Podman / Toolbox / Distrobox）

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| `ptyxis-agent` 獨立程序（host 上建立 PTY、spawn、程序監控） | 原版有 | todo | `agent/ptyxis-agent.c`、`agent/ptyxis-agent-impl.c`、`README.md`（agent 架構） | 第一期程序內 PTY 取代；後續是否保留 agent 架構（含 Flatpak host 執行）為架構決策，見不確定項 |
| Agent D-Bus 介面（OsName、UserDataDir、GetPreferredShell、ListContainers/ContainersChanged、CreatePty、DiscoverCurrentContainer、DiscoverProxyEnvironment、ProcessExited） | 原版有 | todo | `agent/org.gnome.Ptyxis.Agent.xml` | |
| Container 介面（Provider/Id/IconName/DisplayName、Spawn、FindProgramInPath、TranslateURI） | 原版有 | todo | `agent/org.gnome.Ptyxis.Agent.xml` | TranslateURI 供連結/路徑跨容器轉換 |
| Process 介面（HasForegroundProcess、Exited/Signaled、SendSignal、GetWorkingDirectory） | 原版有 | todo | `agent/org.gnome.Ptyxis.Agent.xml`、`agent/ptyxis-process-impl.c` | leader_kind 供 sudo/SSH 判定 |
| Podman provider（探索、在容器開 shell、init 容器處理） | 原版有 | todo | `agent/ptyxis-podman-provider.c`、`agent/ptyxis-podman-container.c`、`testsuite/test-podman.c` | |
| Toolbox container | 原版有 | todo | `agent/ptyxis-toolbox-container.c` | |
| Distrobox container（含 apx 支援、unshare_groups 處理） | 原版有 | todo | `agent/ptyxis-distrobox-container.c`、`NEWS` 50.beta | apx 歸類於 distrobox 路徑待查證 |
| Session/host container（本機） | 原版有 | partial | `agent/ptyxis-session-container.c`、gschema profile `default-container` 預設 `'session'` | 第一期等同本機 shell；容器抽象 todo |
| JHBuild 環境辨識（OSC 777 push/pop） | 原版有 | todo | `README.md`、`man/ptyxis.1.in` | Docker 不列入選單、systemd-nspawn 無專門整合（README 明示） |
| 容器選單（探索結果、可搜尋、圖示、排序）與 profile default container、preserve-container | 原版有 | todo | `src/ptyxis-window.ui`（containers filter/sort models）、gschema profile `preserve-container` | |
| 新 tab 繼承容器與 cwd（preserve-directory never/safe/always） | 原版有 | partial | gschema profile `preserve-directory`、`README.md` | 第一期 split/new tab 繼承 cwd（若可得）；容器繼承 todo |
| Proxy 環境套用到容器（use-proxy、DiscoverProxyEnvironment） | 原版有 | todo | gschema profile `use-proxy`、`agent/org.gnome.Ptyxis.Agent.xml` | |
| systemd user scope 放置 tab 程序（systemd-run、--expand-environment=no） | 原版有 | todo | `README.md`、`NEWS` 52.alpha、`agent/ptyxis-run-context.c` | 與 systemd user service（§14）不同 |
| Command plan（spawn 命令組裝與測試） | 原版有 | todo | `src/ptyxis-command-plan.c`、`testsuite/test-command-plan.c` | |

## 11. sudo / SSH 與程序狀態

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| Visual process leader（sudo/SSH 時視窗高亮、superuser/remote palette 色） | 原版有 | todo | gschema `visual-process-leader`、`man/ptyxis.1.in`（Superuser/Remote 色）、`README.md` 截圖 | |
| 前景程序偵測與 leader_kind 分類 | 原版有 | todo | `agent/org.gnome.Ptyxis.Agent.xml`（`HasForegroundProcess`）、`src/ptyxis-tab-monitor.c` | 第一期無 agent，偵測方式待設計 |
| Tab 標題顯示執行中命令（dynamic title） | 原版有 | todo | gschema `disable-dynamic-title`、`NEWS` 52.alpha | |
| 程序結束/訊號監控與 exit 處理 | 原版有 | partial | `agent/org.gnome.Ptyxis.Agent.xml`（`Exited`/`Signaled`/`ProcessExited`） | 第一期以子程序 wait 取得結束狀態關 pane；訊號細節 todo |

## 12. Inspector

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| Terminal inspector 視窗（Process：前景程序/PID、window title、cwd、current file、container runtime/name） | 原版有 | todo | `src/ptyxis-inspector.ui`、`src/ptyxis-inspector.c`、`src/ptyxis-terminal.ui`（`tab.inspect`） | README 稱可檢視 terminal sequences，UI 盤點以屬性頁為主，序列檢視細節待查證 |
| Inspector Appearance（grid size、palette 16 色、字型、cell size） | 原版有 | todo | `src/ptyxis-inspector.ui` | |
| Inspector Input（cursor 位置、pointer 位置、hyperlink hover） | 原版有 | todo | `src/ptyxis-inspector.ui` | |

## 13. CLI、環境與桌面整合

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| `--version` / `-h,--help` | 原版有 | partial | `man/ptyxis.1.in`、`src/ptyxis-early-options.c` | 第一期已實作 `--help`/`--version` |
| `--new-window` / `--tab` / `--tab-with-profile=UUID`（互斥規則） | 原版有 | partial | `man/ptyxis.1.in`、`README.md` | 涉及單例（single instance）轉交既有程序 |
| `-x,--execute CMD` / `-- PROGRAM ARGS...` | 原版有 | partial | `man/ptyxis.1.in` | `--` 隱含 standalone |
| `-d,--working-directory DIR` / `--title=TITLE` | 原版有 | partial | `man/ptyxis.1.in` | |
| `--maximize` / `--fullscreen` | 原版有 | todo | `man/ptyxis.1.in`、`NEWS` 49.alpha | |
| `--preferences`（不可與啟動選項併用） | 原版有 | partial | `man/ptyxis.1.in` | |
| `--import-palette=FILE` | 原版有 | done | §6 | |
| `-s,--standalone` / `--gapplication-app-id=ID` | 原版有 | partial | `man/ptyxis.1.in`、`src/ptyxis-early-options-private.h` | 單例與 app-id 覆寫 |
| 單例行為（既有實例開新 tab/window、preferences 單例） | 原版有 | partial | `NEWS` 50.alpha、`man/ptyxis.1.in` | 第一期每啟動一程序 |
| Early options 解析與測試 | 原版有 | todo | `src/ptyxis-early-options.c`、`testsuite/test-early-options.c` | |
| `.desktop`（DBusActivatable、Actions new-window/new-tab/preferences、Implements Terminal1、X-TerminalArg*、KDE shell_access） | 原版有 | partial | `data/org.gnome.Ptyxis.desktop.in.in` | 0.2.1 deb：`dev.ptyxis.Rust.desktop` 含英/繁中 Name/GenericName/Comment/Keywords、Icon、StartupWMClass、Actions new-window（`--standalone`）/preferences（`--standalone --preferences`）；無 D-Bus service 檔故不寫 DBusActivatable，Implements Terminal1/X-TerminalArg*/KDE shell_access 仍 todo |
| AppStream metainfo、圖示（一般/devel/generic 變體） | 原版有 | partial | `data/org.gnome.Ptyxis.metainfo.xml.in.in`、`data/icons/` | 0.2.1 deb：原創 split-pane SVG 圖示（不抄上游）+ `dev.ptyxis.Rust.metainfo.xml`（launchable/provides binary/授權/版本，無假 homepage/screenshot）；devel/generic 變體 todo，Discover/Kickoff 實機顯示待驗證 |
| Man page `ptyxis(1)` | 原版有 | todo | `man/ptyxis.1.in` | 含 palette 格式與環境變數文件 |
| About 對話框、troubleshooting 資訊（APP_ID/DESKTOP_SESSION 等） | 原版有 | partial | `src/ptyxis-window.ui`（`app.about`）、`NEWS` 50.alpha | 細節未逐行盤點 |

## 14. D-Bus、systemd 與 Portal

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| `org.freedesktop.Terminal1` LaunchCommand（terminal intent） | 原版有 | todo | `src/org.freedesktop.Terminal1.xml`、`src/ptyxis-terminal-intent.c`、`NEWS` 52.alpha、`data/org.gnome.Ptyxis.desktop.in.in`（Implements） | |
| GApplication actions 經 D-Bus 啟動（`app.focus-tab-by-uuid` 等） | 原版有 | todo | `man/ptyxis.1.in`（PTYXIS_TAB 範例）、`src/ptyxis-tab-notify.h` | 通知點擊聚焦 tab 依賴此 |
| D-Bus activation service 檔 | 原版有 | todo | `data/org.gnome.Ptyxis.service.in`、`data/meson.build` | |
| systemd user service（D-Bus 啟動、降低記憶體壓力被殺機率） | 原版有 | todo | `data/ptyxis.service.in`、`meson_options.txt`（`systemd` 選項）、`NEWS` 52.alpha | |
| libportal（portal 路徑、拖放 document portal、Flatpak host 溝通輔助） | 原版有 | todo | `meson.build`/`README.md`（libportal-gtk4 依賴）、`NEWS` 50.alpha | 實際使用點未逐行盤點 |
| Flatpak 內以 `flatpak-spawn --host` 啟動 agent、失敗時 sandbox 內 fallback | 原版有 | todo | `README.md`（Flatpak and the Agent） | |

## 15. Flatpak、打包與建置變體

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| Meson 建置（data/agent/src/po/man/testsuite 子目錄、post-install schema/icon/desktop） | 原版有 | todo | `meson.build`、`src/meson.build`、`agent/meson.build` | Rust 版改 Cargo；0.2.1 起 `scripts/build-deb.sh` 可重現組 deb（binary/desktop/icon/metainfo/doc，Depends 以 dpkg-shlibdeps 推導並對齊 Cargo API 等級下限）；GSettings schema 嵌入 binary，deb 不裝系統 schema、無 maintainer script；與原版並存不宣告 Conflicts/Replaces |
| Debian 套件（.deb，apt/Discover 管理） | 後續待補 | partial | `scripts/build-deb.sh`、`packaging/debian/` | 0.2.1 amd64 deb 已組包並以 dpkg-deb/解包執行驗證；lintian/desktop-file-validate/appstreamcli 在 VM 未安裝未跑，KDE Discover/Kickoff 實機顯示待使用者確認 |
| Flatpak devel manifest（GNOME Platform master、權限：home/host filesystem、network、wayland/fallback-x11、dri、org.freedesktop.Flatpak talk-name） | 原版有 | todo | `org.gnome.Ptyxis.Devel.json` | 穩定版 Flathub app-id 為 `app.devsuite.Ptyxis`（`README.md`），manifest 不在此 repo 盤點範圍 |
| 建置選項：development、generic（ptyxis/terminal/builder 三種命名）、app-id、gschema-id/path、systemd、libc-compat | 原版有 | todo | `meson_options.txt`、`meson.build` | generic 變體供 GNOME Builder 等內嵌（`data/meson.build` app_name） |
| Agent libc-compat（舊 glibc 符號、x86_64 force_link） | 原版有 | todo | `meson_options.txt`、`agent/x86_64/force_link_glibc_2.17.h`、`agent/libc-compat.h` | 僅 Flatpak host agent 需要 |
| GResource（UI、CSS、palettes、icons 打包） | 原版有 | partial | `src/ptyxis.gresource.xml`、`src/style.css`、`src/icons/` | 第一期 UI 以程式碼建構為主；資源打包方式待定 |
| 授權 GPL-3.0-or-later | 原版有 | done | `COPYING`、`README.md` | Rust 版沿用並保留上游著作權標示；自寫檔案已加 SPDX 標頭；上游複製檔案保留原標頭規則見 CONTRIBUTING.md |
| CI（.gitlab-ci.yml、foundry） | 原版有 | todo | `.gitlab-ci.yml`、`.foundry/` | |

## 16. i18n 與 a11y

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| gettext i18n（`ptyxis` domain、POTFILES、LINGUAS、約 40 語系 .po，含 zh_TW/zh_CN/ja） | 原版有 | todo | `po/`、`meson.build`（i18n import）、gschema `gettext-domain` | 第一期字串先以英文（或專案定案語言）寫死，但應預留 i18n 標記方式 |
| Desktop/metainfo 翻譯合併 | 原版有 | todo | `data/meson.build`（i18n.merge_file） | |
| 螢幕閱讀器支援（enable-a11y 實驗開關、Orca 讀終端內容與輸入） | 原版有 | todo | gschema `enable-a11y`、`src/ptyxis-preferences-window.ui`（Accessibility 群組） | 預設關閉 |
| 視窗尺寸變更 a11y announcement | 原版有 | todo | `NEWS` 50.alpha | |
| UI 元件 accessibility label（find bar close、theme selector 等） | 原版有 | partial | `src/ptyxis-find-bar.ui`、`src/ptyxis-theme-selector.ui` | 第一期新 UI（split 選單等）應直接加 label |

## 17. 通知、Bell 與狀態提示

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| 命令完成通知（shell preexec/precmd、≥250ms、非作用中視窗才發 GNotification、點擊聚焦 tab、X11 urgency hint） | 原版有 | todo | `src/ptyxis-tab-notify.h`（`TIME_WATERMARK_MSEC 250`）、`README.md`（vte.sh shell integration） | |
| Audible bell / visual bell | 原版有 | partial | gschema `audible-bell`/`visual-bell`、`src/ptyxis-window.ui`（`visual_bell` 區）、`src/ptyxis-tab.ui`（`bell` signal） | 第一期 VTE 預設 bell 行為 |
| Toast（複製提示等） | 原版有 | partial | §3、`src/ptyxis-window.ui`（`AdwToastOverlay`） | |
| Tab banner（程序結束等提示列） | 原版有 | todo | `src/ptyxis-tab.ui`（`AdwBanner`） | 觸發條件未逐行盤點 |
| 進度顯示（OSC progress hint/value） | 原版有 | todo | §1 tab 圖示 | |

## 18. 測試與 Benchmark

| 功能 | 來源 | 第一期 | 證據 | 備註 |
|---|---|---|---|---|
| 上游 testsuite（command-plan、early-options、podman provider + JSON fixtures） | 原版有 | todo | `testsuite/test-*.c`、`testsuite/podman/test1.json`、`testsuite/meson.build` | 對應功能實作時再移植等價測試 |
| Desktop/appstream/schema 驗證測試 | 原版有 | todo | `data/meson.build`（desktop-file-validate、appstreamcli、glib-compile-schemas） | |
| Layout model 序列化單元測試（pane tree round-trip） | 第一期新增 | done | — | 第一期範圍明列 |
| Benchmark 骨架（首幀 / idle PSS・RSS / 每 pane・tab 增量 / 大量輸出；輸入延遲與原版同條件量測待實機） | 第一期新增 | partial | —（上游無 benchmark） | 只做骨架與量測方法；不得宣稱 Rust 自動較快，數據以同條件實測為準 |
| GUI 啟動煙霧檢查（視窗開啟、tab/pane 建立、PTY echo） | 第一期新增 | done | — | 防「merge 後打不開」類回歸 |

## 19. 第一期新增 Split 的對照缺口（原版無、需自訂規格）

| 項目 | 第一期 | 備註 |
|---|---|---|
| Pane tree 模型（leaf = terminal、split = 方向 + 比例 + 兩子樹） | done | session layout 序列化的核心 |
| Split 繼承規則（profile、cwd、容器） | partial | 第二期 split/new tab 繼承 focused pane profile 與 cwd（preserve-directory=never 時用 initial directory/home）；容器繼承 todo |
| Focus pane 指示與鍵盤導航順序 | partial | 已做循環 focus（next/prev pane）；方向式 focus 待補，視覺指示目前只有游標 |
| 關閉 pane/tab/視窗的層級規則與確認 | done | 最後 pane → 關 tab；最後 tab 關閉時關視窗 |
| Pane 標題/狀態在 tab 標題的呈現 | partial | 第一期以 focused pane 的 OSC title/cwd 為準 |
| Split 與 tab overview / pinned / session 還原的整合 | todo | overview/pinned 本身 todo；layout 序列化先行 |
| Split 快捷鍵預設值與未來自訂快捷鍵系統的命名 | done | 名稱先定案，避免後續 GSettings key 遷移 |

## 20. 上游欄位與預設值盤點（第二期）

證據：`src/org.gnome.Ptyxis.gschema.xml.in`。上游 app schema 主要預設：
`default-profile-uuid=''`、`profile-uuids=[]`、`new-tab-position=last`、
`audible-bell=true`、`visual-bell=true`、`blur-background=false`、
`visual-process-leader=true`、`use-system-font=true`、`font-name='Monospace 10'`、
`cursor-shape=block`、`cursor-blink-mode=system`、`scrollbar-policy=system`、
`show-window-size=true`、`tab-middle-click=close`、`text-blink-mode=always`、
`interface-style=dark`（Rust 版同預設）、`restore-session=true`、
`restore-window-size=true`、`window-size=(0,0)`、`default-columns=80`、
`default-rows=24`、`toast-on-copy-clipboard=true`、`enable-a11y=false`、
`enable-zoom-scroll-ctrl=true`、`disable-padding=false`、`prompt-on-close=true`、
`ignore-osc-title=false`、`disable-dynamic-title=false`、`inhibit-logout=true`。

上游 relocatable profile schema 預設：`label=''`、`login-shell=false`、
`limit-scrollback=true`、`scrollback-lines=10000`、`scroll-on-output=false`、
`scroll-on-keystroke=true`、`use-custom-command=false`、`use-proxy=true`、
`custom-command=''`、`default-container='session'`、`preserve-container=always`、
`exit-action=close`、`preserve-directory=safe`、`palette='gnome'`、`opacity=1.0`、
`bold-is-bright=false`、`cell-height-scale=1.0`、`cell-width-scale=1.0`、
`cjk-ambiguous-width=narrow`、`backspace-binding=ascii-delete`、
`delete-binding=delete-sequence`、`custom-links=[]`。

Rust 版第二期擴充：上游 font/cursor/bell 為全域設定；依第二期需求，Rust 版
profile 另含 `use-system-font`、`font-name`、`cursor-shape`、`cursor-blink-mode`、
`audible-bell`、`visual-bell`、`allow-bold`、`initial-directory`，並即時套用到
使用該 profile 的 pane。`default-container`/`preserve-container`/`use-proxy`/
`custom-links` 已建模與持久化、匯入時映射，但容器/custom-link 執行行為仍 todo。
目前 VTE 不再提供 allow-bold 開關，`allow-bold=false` 以固定 bold 色近似，列 partial。

## 不確定項（盤點邊界）

- 本草稿以 README、NEWS、gschema、.ui、man、D-Bus XML、目錄結構為主要證據，未逐行審 `src/*.c` 與 `agent/*.c`；下列細節標記為待查證：貼上保護的原版額外處理、inspector 的 terminal sequences 檢視、Set as Default Terminal 與 libportal 的實際機制、tab banner 觸發條件、about/troubleshooting 內容、apx 容器歸類、偏好 Behavior 部分項目綁全域或 profile 的分工。
- `focus-tab-last` 預設鍵：gschema 為未綁定，`NEWS` 50.beta 稱「Switch to Last Tab (Alt+9)」，兩者不一致，需查 `src/ptyxis-shortcuts.c` 或實機確認。
- 第一期 split/new tab 的 cwd 繼承：無 shell integration（OSC 7）與 agent `GetWorkingDirectory` 時，只能繼承啟動 cwd 或讀子程序 cwd（平台相依），需設計定案。
- 後續是否保留 `ptyxis-agent` 分離架構（影響容器、Flatpak、前景程序偵測、sudo/SSH 判定）為架構決策，本表僅標 todo，不預設結論。
- 內建 palettes：已定案不整批散布（見檔首權利結論）；GSettings 使用自有 schema，遷移靠唯讀匯入已安裝 Ptyxis profiles（只複製 user value；0.2.1 起：pristine 出廠預設合併匯入值、已自訂 UUID 碰撞建立 deterministic derived UUID 的 `(Imported)` 副本、重複匯入 idempotent、報告 imported/merged/copied/skipped；Flatpak 版 schema 仍為 org.gnome.Ptyxis 但 dconf 在 sandbox 內，host 直接讀不到，僅 palette 目錄可唯讀發現）與 palette 匯入/唯讀發現。
- 穩定版 Flatpak（`app.devsuite.Ptyxis`）manifest 不在此 repo，未盤點其權限與原版差異。

## 21. 0.2.1 bug 修復（筆電實測 crash）

- 根因：Preferences「Import Profiles」按鈕以
  `match shared.settings.borrow_mut().import_upstream_profiles()` 持有
  `RefMut` 跨越整個 match，成功分支 `on_change()` →
  `apply_settings_to_all()` → `settings.borrow()` panic
  （`RefCell already mutably borrowed`，GTK callback 重入）。
- 同類 pattern 全域掃描並修復：profile duplicate/delete 的 if-let
  scrutinee borrow、Preferences 全頁 rebuild 的 `pages.borrow_mut().drain`
  與 callback slot borrow、palette catalog 分支 borrow、`TabState`
  rebuild/apply_paned_positions/update_title、apply_settings/apply_font
  迭代 borrow、remove_tab/WINDOWS 拆除時在 borrow 內 drop、split_widgets
  clear、close_pane remove、present_preferences existing window、
  add_tab new-tab-position 條件 borrow 等；原則一律先取結果／snapshot、
  drop borrow、再 callback／GTK 操作。
- Import collision 語意（0.2.0 為已存在即 skip，導致上游 default UUID
  與出廠預設相同時設定沒匯入）：無碰撞 imported；pristine 出廠預設
  merged；上游 default 合併進 pristine 本地 default（UUID 不同亦然）；
  已自訂碰撞 copied 為 `(Imported)` 副本（deterministic derived UUID）；
  相同內容或已存在副本 skipped；重複匯入 idempotent。單元測試涵蓋
  default merge、placeholder merge、custom copy+repeat、no-schema failure。
- Warning 處理：Preferences 三頁只建一次，Appearance palette group 與
  Profiles groups 局部刷新 + idle coalesce；勾選標記 `GtkImage` 改文字
  label；`AdwTabBar expand-tabs` 改回上游預設 false（疑似
  `AdwTabBox min width -6` 來源）。VM（GTK 4.14/libadwaita 1.5）同操作
  序列前後 GtkImage baseline 與 AdwTabBox warning 皆 0，無法重現筆電
  GTK 4.24/libadwaita 1.10 的 flood；相同 warning 在其他
  GTK/libadwaita app 亦有回報，可能是上游／icon theme 行為。筆電重測
  前不宣稱 warning 已根除，只宣稱重建放大已消除。
- MESA Xe experimental platform 與 at-spi bus critical 為環境訊息，
  非 app bug。
- 未驗證（需筆電重測）：Import Profiles crash 路徑、GtkImage warning
  數量、AdwTabBox warning、真實上游 profile 匯入結果、KDE/Wayland
  fractional scaling／clipboard／divider drag／輸入延遲。
