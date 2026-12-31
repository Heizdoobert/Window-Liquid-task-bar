# Bàn giao liquid-taskbar

Tài liệu này dành cho người (hoặc coding agent) tiếp tục dự án trên máy Windows mà chưa biết gì về nó.

**Điều quan trọng nhất: phiên bản này chưa từng chạy thường trên Windows 11 thật.** Code chủ yếu được viết trên Linux và cross-build sang Windows; trên Windows mới build, chạy unit test và chạy ở chế độ `--qa` (người dùng thử tay một lần; `qa\qa.ps1`, kết quả ở phần 7).

**`main` đã có toàn bộ phần việc của branch `integrate` và đợt polish** (PR #16, `aca169b`). Việc hiện tại là đợt đóng gói trên branch `feature/packaging` (phần 2).

Việc tiếp theo, theo thứ tự:

1. Thử trên Windows 11 theo phần 8 (đường lui trước), ghi kết quả vào đó.
2. Sửa những gì hỏng.
3. Làm các mục còn mở ở phần 6.

PR #2 (`lt/dock`) đã được `integrate` thay thế, không merge riêng.

## 1. Mục tiêu

Thay hoàn toàn taskbar của Windows 11 cho việc dùng hằng ngày: đủ chức năng như bản gốc, giao diện "liquid glass" lấy hình trực tiếp từ những gì nằm phía sau. `explorer.exe` vẫn chạy, không inject. Dự án fork từ [Glassbar](https://github.com/AGregDev/glassbar) 1.0.0 (MIT), commit gốc `b48ae25`. Tên exe, thư mục cài đặt và chữ trong menu vẫn là "Glassbar"; chưa đổi tên.

## 2. Trạng thái hiện tại

- Đã gộp vào `integrate`: `lt/shell` (`42667ce`), `lt/config` (`59b3acf`), `lt/tasks` (`aad5750`), `lt/taskband` (`7d31e29`), kịch bản `app` của harness (`b617523`), `lt/render` kèm bản sửa lỗi (`7c19349`, `d17b3e4`), `lt/dock` (`1536054`).
- Kiểm tra trên Linux tại `6cc7468`, target `x86_64-pc-windows-gnu`: release build, clippy và build test cho Windows đều exit 0; test chạy trên Linux: 82 (app) + 27 (`liquid-look`) + 6 (`taskband`) passed. Test phía Windows chạy trên Wine 10: 105 passed, 0 failed, 1 ignored.
- **Lần build đầu trên Windows** (Windows 11 build 26300, GNU host, rustc 1.100.1), tại `891c987`: `cargo build --locked --release`, `cargo clippy --locked --workspace --all-targets` (0 warning) và `cargo test --locked --workspace` đều exit 0. Test: 108 passed, 1 ignored (`glassbar`, mục bỏ qua là `mixer::tests::reads_this_pc`) + 27 (`liquid-look`) + 6 (`liquid-taskband`) passed, 0 failed. `roundtrip` tự bỏ qua vì không đặt `LIQUID_TASKBAND_LIVE_TEST`. Sáu commit sửa lỗi từ `89b855f` đến `891c987` đều qua clippy riêng từng commit.
- **Đợt sửa tiếp theo** (từ `cd67f35` đến `81656c3`): ở mỗi commit, `cargo build --locked --release`, `cargo clippy --locked --workspace --all-targets` (0 warning) và `cargo test --locked --workspace` đều exit 0. Tại `81656c3`: 112 passed, 1 ignored (app) + 27 + 6 passed, 0 failed.
- Người dùng đã chạy app với `--qa` và báo click bị trễ (phần 7). Chạy thường (không `--qa`) chưa có lần nào được ghi nhận. `qa\qa.ps1` đã chạy (phần 7); `qa\desktop.ps1` chưa chạy. "Xong" trong tài liệu này nghĩa là xong phía code.
- **Sau dọn C4 và render bước 5** (cùng máy, GNU host): `cargo build --locked --release`, `cargo clippy --locked --workspace --all-targets` (0 warning) và `cargo test --locked --workspace` đều exit 0: 108 passed, 1 ignored (`glassbar`) + 27 (`liquid-look`) + 6 (`liquid-taskband`) passed; `roundtrip` tự bỏ qua. App không được chạy.
- **Nối `theme`, `size`, `docked`** (đọc lúc khởi động và mỗi khi một thiết lập trong `config.toml` đổi; `size`, `docked` hoặc số đo của theme đổi thì dựng lại dock): `cargo build --locked --release`, `cargo clippy --locked --workspace --all-targets -- -D warnings` và `cargo test --locked --workspace` đều exit 0: 121 passed, 1 ignored (app) + 30 (`liquid-look`) + 6 (`liquid-taskband`). App không được chạy.
- **Nối `edge`** (`"top"` hoặc `"bottom"`, lúc khởi động và khi đổi trong `config.toml`; đổi cạnh thì dựng lại dock): `cargo build --locked --release`, `cargo clippy --locked --workspace --all-targets -- -D warnings` và `cargo test --locked --workspace` đều exit 0: 121 passed, 1 ignored (app) + 31 (`liquid-look`) + 6 (`liquid-taskband`). App và `qa\*.ps1` không được chạy.
- **Danh sách nút riêng cho từng dock** (`Bar::items`, chưa đổi hành vi: mọi dock vẫn hiện mọi cửa sổ, gộp theo app): `cargo build --locked --release`, `cargo clippy --locked --workspace --all-targets -- -D warnings` và `cargo test --locked --workspace` đều exit 0: 124 passed, 1 ignored (app) + 31 (`liquid-look`) + 6 (`liquid-taskband`). App và `qa\*.ps1` không được chạy.
- **Nối `windows_on`, `combine`**: `cargo build --locked --release`, `cargo clippy --locked --workspace --all-targets -- -D warnings` và `cargo test --locked --workspace` đều exit 0: 129 passed, 1 ignored (app) + 31 (`liquid-look`) + 6 (`liquid-taskband`). App và `qa\*.ps1` không được chạy.
- **Gộp `wip/fix-glass`, `wip/monitor-trigger`, `wip/fix-overflow`, `wip/docs` vào `integrate`**, rồi dựng lại dock thì bỏ lần nhấn, lần kéo và pop-up đang mở (menu overflow cũng đóng khi dock của nó chưa được vẽ): sau mỗi lần gộp và sau sửa, `cargo build --locked --release`, `cargo clippy --locked --workspace --all-targets -- -D warnings` và `cargo test --locked --workspace` đều exit 0. Cuối cùng: 132 passed, 1 ignored (app) + 31 (`liquid-look`) + 6 (`liquid-taskband`). App và `qa\*.ps1` không được chạy trong lượt này. Chưa kiểm trên Windows.

- **Gộp `feat/media-wheel`, `feat/pixel-theme`, `feat/mini-player` và thêm mục menu "Mini player"** (chi tiết ở phần 6a): kết quả gate và QA ở phần 7.
- **Đã merge vào `main`, chưa phần nào chạy trên Windows thật:**
  1. **Panel liquid glass** (branch `feat/liquid-panels`, từ `35bfb2d` đến `2a08e88`; PR #11, vào `main` cùng `perf/smooth-panels` ở PR #12): kính mặc định là biến thể B (dock dùng cùng vật liệu), pop-up tự vẽ kính, góc và bóng; `glass_panels` mặc định bật, Win+A và Win+N mở panel của app; ẩn taskbar sớm hơn lúc đăng nhập và ẩn lại sau khi đổi màn hình; lần cài đầu bật khởi động cùng Windows (phần 6).
  2. **Độ mượt của panel và dock** (PR #12; phần 6, "Panel và dock mượt hơn").
  3. **Bộ nhớ của mini player khi ẩn** (PR #12 và #13; phần 6a).
  4. **Esc đóng panel và menu** (PR #14).
  5. **Decor: tranh pixel trên dock** (branch `feature/decor`, PR #15; phần 6c).
- **Đợt polish: đã merge vào `main` (PR #16, `aca169b`), chưa chạy trên Windows 11.** Sửa lỗi và làm dock phản hồi nhanh hơn (phần 6, "Đợt polish"; mục cần thử ở phần 8).

### Đợt đóng gói 1.1.0 (branch `feature/packaging`)

Chưa phần nào chạy trên Windows 11 thật. Tài liệu này không ghi kết quả CI: xem lượt chạy trên pull request.

**Đã làm:**

| Việc | Ở đâu |
| --- | --- |
| `Glassbar-Setup-1.1.0.exe`: một file, mang theo `liquid-mini.exe`, `WebView2Loader.dll` và licence text | `app/build.rs` (`LIQUID_BUNDLE`), `app/src/install.rs`, `app/src/setup.rs` (luật thuần, có test), `run_setup` và nhánh `--uninstall` trong `app/src/host.rs` |
| `liquid-taskbar_1.1.0_amd64.deb`, bật extension một lần ở lần đăng nhập đầu | `linux/build-deb.sh`, `linux/liquid-dock-enable`, `linux/liquid-dock-enable.desktop` |
| Licence text của crate, thư viện chuẩn Rust và runtime MinGW-w64 | `licenses/`, `about.toml`, `about.hbs`, `THIRD-PARTY-NOTICES.md` |
| Một số phiên bản cho cả workspace: 1.1.0 | `Cargo.toml` gốc |
| CI đóng gói và kiểm; release nháp từ tag | `.github/workflows/ci.yml`, `release.yml`, `.github/release-notes.md`, `qa/setup.ps1`, `linux/test/deb.sh` |

**Setup làm gì:** mỗi lúc chỉ một setup chạy. Cài lần đầu hỏi một câu, mặc định là No. Yes: chạy dock, và chỉ bật Start with Windows sau khi dock sống đủ 10 giây. No: không chạy gì; mở từ Start menu (chạy lại setup lúc này tính là cập nhật, không hỏi). Cập nhật: không hỏi, giữ lựa chọn khởi động cùng Windows, chạy dock mới. Không đóng được mini player thì dừng trước khi đụng dock cũ. Gỡ cài đặt còn sót file thì báo.

**CI kiểm gì** (mỗi pull request): Windows build, clippy, test, build file setup, `licenses/check.sh`, `qa/setup.ps1` (cài `--quiet`, cập nhật, gỡ; không bao giờ chạy dock); Linux build, clippy, test `liquid-mini`, build .deb, `check.sh`, rồi `linux/test/deb.sh` trong container Ubuntu 24.04, 26.04 và GNOME headless.

**Các bước phát hành:**

1. Merge `feature/packaging` vào `main`.
2. Trên commit đó: `git tag v1.1.0`, rồi push tag. Tag phải bằng `v` + phiên bản trong `Cargo.toml`.
3. `release.yml` build lại và tạo release **nháp** (pre-release) gồm hai file và `SHA256SUMS`.
4. Xem bản nháp, rồi bấm **Publish**.

**File phát hành chỉ lấy từ CI:** licence text khớp toolchain của CI, phần thư viện chuẩn Rust ghim ở 1.98.1. Khi `stable` của CI lên bản mới thì sinh lại (`THIRD-PARTY-NOTICES.md`, mục Regenerating); `check.sh` không phát hiện việc này.

**Giới hạn:** file không ký số (SmartScreen cảnh báo mỗi phiên bản; Smart App Control chặn hẳn); dock Linux chỉ cho GNOME Shell 50; bản cài tay trong `~/.local` thắng bản trong gói (README, mục Install); không có tự cập nhật, không có bản ARM64.

**Chưa kiểm trên Windows thật:** SmartScreen và Smart App Control; câu hỏi khi cài lần đầu; dock hiện và taskbar trở lại; cập nhật khi dock đang chạy; Run key lúc đăng nhập; gỡ từ Installed apps; mini player từ menu của dock (mục 13 đến 13f phần 8). Trên Ubuntu desktop thật: double-click .deb, đăng xuất rồi đăng nhập.

**Agent đọc file này:** làm theo [AGENTS.md](AGENTS.md) (cách bắt đầu, luật an toàn, việc phải làm sau mỗi bước). Sau mỗi bước, cập nhật phần 2, 6 và 8 trong cùng commit.

### Kết quả trên Wine 10

- Self-test của harness: exit 0.
- Test của Glassbar gốc: 34 passed, 2 ignored. Test đơn vị của phần `lt/dock` trước khi gộp: 52 passed, 2 ignored.
- **App thoát sớm trên Wine, đã rõ nguyên nhân:** Wine 10 chưa có `DCompositionCreateDevice` (trả `E_NOTIMPL`, gọi trong `gfx.rs`). Sau 21 lần thử, app trả taskbar rồi thoát. Vì vậy Wine không kiểm được dock, menu hay phần vẽ.
- Kịch bản `app` trong `tools/harness/run.sh`, chạy hai lần trên bản đã gộp `6cc7468`: cả hai lần 0 failed, 4 skipped. Đạt: giấu taskbar và lưu thiết lập; trả lại taskbar và xóa file sau khi khởi động lỗi, sau khi giết tiến trình chính, sau khi giết cả app và guard rồi `--restore`. Bỏ qua: dock hiện, thoát bình thường, giá trị auto-hide (Wine bỏ qua `ABM_SETSTATE`).

Wine cũng không kiểm được: tray, shell hook, `TaskbarButtonCreated`, trạng thái app bar.

## 3. Kiến trúc

Một file exe, nhiều chế độ: dock, `--guard <pid>`, `--recover`, `--restore`, `--uninstall [--quiet]`, `--quiet` (chỉ cho setup: không hộp thoại, không chạy dock), `--signin`, `--scan <cache>`, `--qa`, `--standin <name>`. Tên file có chữ "setup" thì tự cài đặt khi chạy. `--log` ghi vào `%TEMP%\glassbar.log`.

Luồng chính: UI thread giữ `App` và message loop. Các thread phụ (keyboard hook, tray, icon, media, status, screen capture, ghi thiết lập, và hai thread ngắn hạn `wallpaper`, `frames`) chỉ `post` message về UI thread. `status` làm mọi lời gọi âm thanh. Chỉ vẽ khi có thay đổi (`dirty`, `WM_DRAW`).

| Module (`app/src/`) | Việc | Từ branch |
| --- | --- | --- |
| `main.rs`, `lib.rs` | Khởi động; danh sách module: thuần logic trước, `#[cfg(windows)]` sau | core |
| `host.rs` | Cửa sổ, `wndproc`, `handle`, timer, app bar, các chế độ chạy | core |
| `logic.rs`, `perf.rs` | Quyết định không dính Win32; dòng đo thời gian `perf` trong log | core |
| `messages.rs` | Mọi message ID tính từ `WM_APP`, có test không trùng | integrate |
| `ui.rs`, `ui/dock.rs`, `ui/popup.rs`, `ui/launcher.rs`, `ui/reach.rs` | `App`, nút, preview, menu, launcher; menu More và phím tới dock | core, dock |
| `config.rs`, `store.rs`, `pins.rs` | `config.toml`, `state.json`, pins; import `glassbar.json` một lần | config |
| `status.rs`, `controls.rs` | Mạng, âm lượng, pin, đồng hồ, ngôn ngữ nhập; Wi-Fi, độ sáng | config |
| `tasks.rs`, `taskgroup.rs` | Danh sách cửa sổ; nhóm và `ButtonId` | tasks |
| `badges.rs` | Badge và progress theo cửa sổ, nối với crate `taskband/` | taskband |
| `tray.rs`, `traydata.rs` | Nhận `Shell_NotifyIcon`, chuyển tiếp cho Explorer; parser | tasks |
| `jumplist.rs` | File gần đây của app, đọc ngoài UI thread | tasks |
| `taskbar.rs`, `rescue.rs` | Giấu và trả taskbar; luật an toàn có test | shell |
| `winkey.rs`, `keys.rs`, `startwatch.rs` | Keyboard hook; luật phím có test; theo dõi Start | shell |
| `install.rs` | Cài, gỡ, Run key | shell |
| `gfx.rs`, `glass.rs`, `liquid.rs` | Direct2D/DirectComposition, capture, trạng thái hệ thống, ghép kính | render |
| `draw.rs`, `icons.rs` | Kiểu màu, hình và icon đường nét | dock, core |
| `view.rs`, `panels.rs`, `layout.rs`, `uia.rs` | Vẽ; vị trí và phím; UI Automation | dock |
| `search.rs`, `apps.rs`, `media.rs`, `mixer.rs`, `pad.rs`, `platform.rs`, `startmenu.rs` | Kế thừa từ Glassbar, sửa ít | |

Crate khác: `look/` (theme và màu, bản đồ khúc xạ, chọn glass mode, motion, wallpaper, luật theo dõi màn hình; không có `unsafe`, không Win32), `taskband/` (nhận message của `ITaskbarList3`), `tools/harness/` (workspace riêng).

Dữ liệu trên máy người dùng:

- `%APPDATA%\liquid-taskbar\`: `config.toml` (thiết lập và pins; lưu là áp dụng ngay, file sai thì giữ thiết lập tốt gần nhất), `state.json` (app mở gần đây từ launcher), và `taskbar.txt` chứa thiết lập auto-hide gốc khi taskbar đang bị giấu. Thư mục cũ `%APPDATA%\glassbar\` chỉ còn được đọc để import.
- `%LOCALAPPDATA%\Programs\Glassbar\Glassbar.exe`: bản đã cài.
- `%LOCALAPPDATA%\glassbar\cache`: cache icon.

Quy tắc phải giữ:

1. Chỉ giấu taskbar khi thiết lập gốc đã ghi xuống đĩa và guard đang chạy (`taskbar::hide`).
2. Chế độ `--qa` không được đụng taskbar, bàn phím hay thiết lập thật. Code mới có side effect phải kiểm tra `app.qa`, kể cả `Taskband::install`.
3. Không giữ `App` khi gọi hàm có thể pump message.
4. Release dùng `panic = "abort"`: mọi panic làm app chết ngay, `Drop` không chạy.
5. Logic mới viết thành module không có kiểu Win32 để test được ở mọi nơi.

## 4. Build và test trên Windows

| Cách build | Trạng thái |
| --- | --- |
| GNU, cross-build từ Linux bằng `cargo-zigbuild` | Đã build được `integrate` (phần 2) |
| GNU, ngay trên Windows | Đã build và chạy unit test (phần 2). Glassbar gốc dùng cách này |
| MSVC, ngay trên Windows | Chưa thử với code này |

Cần Rust 1.97 trở lên (máy Linux đã dùng 1.98.1 và Zig 0.13.0).

**MSVC**: cài Visual Studio Build Tools, chọn "Desktop development with C++" (có Windows SDK).

```powershell
rustup default stable-x86_64-pc-windows-msvc
cargo build --locked --release
```

**GNU**: cài MinGW-w64 (ví dụ WinLibs), thêm thư mục `bin` vào `PATH`.

```powershell
rustup default stable-x86_64-pc-windows-gnu
cargo build --locked --release
```

**Icon và manifest** (`app/build.rs`): script chạy `zig rc` trước (biến `ZIG` hoặc `zig` trên `PATH`), không được thì chạy `windres`. Script không thử `rc.exe` của Visual Studio.

- WinLibs có sẵn `windres`, nên GNU không cần cài thêm.
- Với MSVC, cần cài Zig.
- Thiếu cả hai: build vẫn thành công, kèm warning `zig rc and windres both missing or failed`. File exe không có icon, thông tin phiên bản và manifest. DPI vẫn được đặt trong code (`host::main`).

**Test và kiểm tra**

```powershell
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets
```

- Trên Windows, `cargo test` chạy thêm nhiều test mà Linux bỏ qua.
- `taskband/tests/roundtrip.rs` luôn tự bỏ qua (in lý do, exit 0), trừ khi `LIQUID_TASKBAND_LIVE_TEST` đúng bằng `1`, để không chiếm taskbar thật. Chỉ đặt biến này trên Wine hoặc máy dùng rồi bỏ; `tools/harness/run.sh tests` đã tự đặt.
- `qa\qa.ps1` và `qa\desktop.ps1` đã cập nhật theo app hiện tại (`config.toml` trong `%APPDATA%\liquid-taskbar`, Run key thay sign-in task) `desktop.ps1` chưa chạy lần nào; về `qa.ps1` xem mục 7. Bản script hiện tại của cả hai chưa chạy. `QA.md` vẫn mô tả Glassbar gốc.
- App hoặc guard còn chạy sẽ khóa `glassbar.exe`, khiến link thất bại. Thoát app trước khi build lại.
- Khi taskbar đang ẩn, value RunOnce trỏ tới đúng file exe đang chạy. Sau khi mất điện hoặc bị kill, đừng xóa hay chuyển file đó (kể cả `cargo clean`) trước khi taskbar trở lại.
- Phần lớn `QA.md`, `PRODUCT.md`, `CLAUDE.md`, cùng `docs/screenshots/` và `docs/demo.webp`, là của Glassbar gốc. Số liệu và ảnh trong đó không áp dụng cho phiên bản này.

Khóa trong `config.toml` (mẫu và giá trị mặc định ở `app/src/config.rs`, `TEMPLATE`):

- Đã nối: `monitors`, `autohide`, `over_full_screen`, `taskbar_labels`, `glass_panels`, `own_launcher`, `web_search`, `clock_format`, `glass.mode` (mặc định `wallpaper`), `glass.max_fps`, `glass.on_battery`, `preview.delay_ms`, `tray.show_all`, `size`, `docked`, `theme`, `edge`, `windows_on`, `combine`.

Cross-build từ Linux: `cargo zigbuild --locked --release --target x86_64-pc-windows-gnu`.

### Dùng harness trên Windows thật

```powershell
cd tools\harness
cargo build --release
.\target\release\test-app.exe --title "Test window"
.\target\release\probe.exe snapshot class=Shell_TrayWnd
```

- Chỉ dùng `test-app` và `probe` với taskbar của Explorer. Mở mỗi chương trình trong một terminal rồi gõ lệnh; danh sách lệnh ở đầu các file trong `src/bin/`. Mặc định chúng tự thoát sau 120 giây.
- **Không chạy `fake-shell` trên Windows thật.** Nó đứng trước tray của Explorer và lấy icon của chương trình khác; icon chỉ trở lại khi Explorer khởi động lại.
- `probe hide` và `probe autohide on` thay đổi taskbar thật. Hoàn tác bằng:

```powershell
.\target\release\probe.exe show class=Shell_TrayWnd
.\target\release\probe.exe show class=Shell_SecondaryTrayWnd
.\target\release\probe.exe autohide off
```

`run.sh` và `box.sh` chỉ dành cho Linux.

## 5. Chạy lần đầu an toàn

1. Dùng máy ảo có snapshot, hoặc một tài khoản Windows phụ. Máy ảo thường không có GPU thật, nên phần kính phải kiểm lại trên máy thật sau.
2. Ghi lại thiết lập auto-hide hiện tại của taskbar.
3. Mở sẵn Task Manager và một cửa sổ PowerShell tại thư mục repo. Thử lệnh `--restore` một lần trước.
4. Chạy `.\target\release\glassbar.exe --qa`. Xem dock có hiện không, rồi thoát bằng menu chuột phải. Log nằm ở `%TEMP%\glassbar-qa\qa.log`.
5. Chạy `.\target\release\glassbar.exe --log`. Không đặt tên file có chữ "setup", chưa bật khởi động cùng Windows.
6. Trong vài phút đầu, thử ngay: phím khẩn cấp, Quit, rồi End task. Taskbar gốc phải trở lại cả ba lần.
7. Chỉ khi bước 6 đạt mới thử cài đặt, sign-out và gỡ cài đặt.

### Các đường khôi phục

Thử theo thứ tự này. Chưa đường nào được kiểm trên Windows.

1. **Ctrl+Alt+Shift+R** (Alt trái): trả taskbar và thoát app, kể cả khi UI thread bị treo.
2. **Quit Glassbar** trong menu chuột phải của dock.
3. **End task** tiến trình Glassbar trong Task Manager (Ctrl+Shift+Esc). Guard, một tiến trình Glassbar thứ hai, sẽ trả taskbar. `taskkill /IM glassbar.exe` giết cả guard, khi đó cần bước 4.
4. **`--restore`** từ Task Manager > Run new task, hoặc PowerShell, bằng đúng tài khoản đó:
   - Bản đã cài: `"%LOCALAPPDATA%\Programs\Glassbar\Glassbar.exe" --restore` (PowerShell: `& "$env:LOCALAPPDATA\Programs\Glassbar\Glassbar.exe" --restore`)
   - Bản tự build: `.\target\release\glassbar.exe --restore`, tại thư mục repo. Với `--target` hoặc `CARGO_TARGET_DIR` thì đường dẫn khác.
   - Lệnh không in gì. Nếu thành công, `%APPDATA%\liquid-taskbar\taskbar.txt` biến mất.
5. **Khởi động lại Explorer**: Task Manager > Windows Explorer > Restart. Thoát app trước, nếu không app sẽ giấu taskbar lại. Cách này không xóa auto-hide.
6. **Đăng nhập lại**: value RunOnce chạy `--recover` một lần, trả taskbar nếu Glassbar không chạy.
7. **Tắt auto-hide**: Settings (Win+I) > Personalization > Taskbar > Taskbar behaviors > bỏ chọn "Automatically hide the taskbar".

## 6. Việc còn lại

"Xong" là xong phía code, chưa mục nào được kiểm bằng cách chạy app trên Windows.

### Còn mở

- **C4 (còn phần nhìn).** Theme sáng và high contrast chưa từng được nhìn thấy.
- **C15 (giảm, chưa hết).** Màn hình đứng yên vẫn đánh thức watcher mỗi giây một lần (`watch::FRAME_WAIT`), trước đây 4 lần.
- **Cả ba phần của `perf/smooth-panels`**: chưa kiểm trên Windows thật (toàn bộ phần 8).
- **Giới hạn của panel**: chưa điều hướng được bằng phím mũi tên (chỉ menu có). Khi cửa sổ quyền admin ở phía trước, Win+A và Win+N vẫn mở flyout của Windows. Hai pop-up ở quá xa nhau thì vùng wallpaper đã đọc thay thế nhau, không gộp. Menu có file gần đây, cao hơn dải của dock, phải đọc vùng wallpaper của pop-up. Taskbar vẫn thấy được từ lúc đăng nhập đến khi Windows chạy mục Run.

### Đã xong

- **B12** (`size`, `docked`, `theme`, `edge` đã nối): xong code, chưa kiểm trên Windows (mục 49 đến 52 phần 8).
- **A1, A2** (một guard; trả taskbar khi sign-out): `84c87a5`; từ `d171b27` sign-out luôn trả taskbar rồi thoát, kể cả khi autostart bật.
- **A3, A4** (một thư mục dữ liệu `store::data_dir()`, mang theo `taskbar.txt`; autostart chỉ là Run key; lần cài đầu chỉ bật khi trả lời Yes và dock sống đủ 10 giây (đợt đóng gói, phần 2), và mục đã tắt trong Task Manager vẫn tắt; cập nhật giữ lựa chọn; bản debug không tự đăng ký. Việc này đảo lại quyết định cũ "mặc định tắt", commit `2a08e88`): `59b3acf`, `07463d6`.
- **A5, A6** (message ID ở `messages.rs`, không dùng +60 đến +71 là message QA; lỗi khi gỡ): `777ba41`.
- **A7** (RunOnce `--recover` sau mất điện hoặc khi app và guard cùng bị giết): `1cab159`.
- **B1 đến B8, B10, B11** (nút Search, More, ngôn ngữ nhập, thông báo, show desktop; layout; UI Automation; phím tới dock; thumbnail): `1536054`.
- **B9** (`glass_panels` tắt: mạng, âm lượng, pin gửi Win+A, đồng hồ gửi Win+N; bật: mở panel của app và có thêm nút control center): `1536054`, khóa có từ `59b3acf`.
- **C1 đến C3, C5 đến C11, C13, C14, C16** (vẽ theo sự kiện, đổi look, mất GPU, màn hình đổi, khóa máy, loại khỏi capture, các lỗi review): `7c19349`, `d17b3e4`. `glass.mode` mặc định `wallpaper`; giữ vậy cho đến khi C5 đến C8 được kiểm trên Windows.
- **D1 đến D3** (tray trên thread riêng, `ButtonId`, jump list): `aad5750`.
- **D4, D5, D6, D8** (config theo dõi file, status theo thông báo, `own_launcher`, giữ pin khi đích vắng mặt): `59b3acf`, `1536054`.
- **D7** (`windows_on`, `combine`): mỗi dock có danh sách nút riêng (`Bar::items` là phần của nó trong `App::items`), áp dụng lúc khởi động và khi lưu `config.toml`. Nút của một cửa sổ mang tiêu đề cửa sổ đó (nhãn, UI Automation); menu của nó chỉ đóng cửa sổ đó. `when-full` chia lại nút khi chỗ trống đổi vì tray, đồng hồ, pin, ngôn ngữ nhập hoặc scale (`App::check_room`, gửi `WM_REFRESH`). Kéo nút dời cả app (`taskgroup::drop_slot`). Xong code, chưa kiểm trên Windows (mục 53 và 54 phần 8). Với windows_on = "same-monitor", chuyển cửa sổ sang màn hình khác (kéo hoặc Win+Shift+mũi tên) sẽ làm mới các dock; chưa thử trên hai màn hình thật.
- **D9, D10** (nối `taskband/`, vẽ badge và progress; một bản crate `windows`): `7d31e29`, `1536054`, `6cc7468`.
- **`--qa` không còn đụng bàn phím hay luồng nhập**: `platform::focus` chỉ ghi log `action focus-tap` thay cho cú gõ Alt, và không `AttachThreadInput` (`logic::joins_input`, có test). Chưa kiểm trên Windows. Commit `89b855f`.
- **C12** (`status::watch` đăng ký thêm `GUID_POWER_SAVING_STATUS`, nên bật tắt battery saver gửi `WM_POWERBROADCAST`): xong code, chưa kiểm trên Windows (mục 39 phần 8). Commit `714f42c`.
- **Test roundtrip của `taskband` an toàn mặc định**: chỉ chạy khi có `LIQUID_TASKBAND_LIVE_TEST=1`, và tiến trình Explorer giả luôn bị kết thúc kể cả khi test hỏng (`Drop`). Commit `916c649`.
- **Vùng bóng không còn nhận click** (window region theo `layout::Frame::click_area`, đặt trong `host.rs` `limit_clicks`): chưa kiểm trên Windows (mục 47 phần 8). Region cũng cắt đuôi bóng (khoảng 3% alpha) phía trên lề 6 DIP. Commit `5cd8299`.
- **Tray theo danh tính** (`TrayId` trong `traydata.rs`: GUID, hoặc cửa sổ và số của icon): click, hover, bàn phím và UI Automation không còn dùng số thứ tự. Menu của dock mở `taskmgr.exe` bằng đường dẫn tuyệt đối trong System32. Chưa kiểm trên Windows. Commit `1f531c9`.
- **`qa/qa.ps1`, `qa/desktop.ps1`** đọc `config.toml` và kiểm tra theo hành vi hiện tại: lúc commit chỉ parse, chưa chạy. Commit `891c987`.
- **Công cụ của launcher mở bằng đường dẫn đầy đủ** (`platform::tool_path`, gắn khi dựng danh sách kết quả nên cả "Run as administrator" cũng dùng; công cụ không có trên máy thì không hiện): xong code, chưa kiểm trên Windows. `cargo build --locked --release`, clippy (0 warning) và test đều exit 0: 109 passed, 1 ignored (app) + 27 + 6 passed. Commit `cd67f35`.
- **`preview.delay_ms`** (thời gian trỏ vào nút trước khi preview hiện): đã nối, xong code, chưa kiểm trên Windows. `cargo build --locked --release`, clippy (0 warning) và test đều exit 0: 109 passed, 1 ignored (app) + 27 + 6 passed. Commit `f8aee56`.
- **Live glass lỗi được thử lại** bằng timer `T_BEHIND` sau 2, 4, 8, 16, 32 và 60 giây (`watch::again`), kể cả khi dock đứng yên; dock đang ẩn thì không. Sau 6 lần thì timer dừng (nguyên nhân cố định như màn hình HDR hay màn hình thuộc adapter khác), chỉ còn thử lại khi dock được vẽ lại vì việc khác, hoặc khi màn hình thay đổi. Xong code, chưa kiểm trên Windows. `cargo build --locked --release`, clippy (0 warning) và test đều exit 0: 109 passed, 1 ignored (app) + 27 + 6 passed. Commit `12621d5`.
- **`Taskband::install` lỗi được thử lại** thêm 6 lần (2 đến 60 giây, timer `T_BAND`), và một đợt mới khi Explorer khởi động lại; không thử trong `--qa`. Xong code, chưa kiểm trên Windows. `cargo build --locked --release`, clippy (0 warning) và test đều exit 0: 109 passed, 1 ignored (app) + 27 + 6 passed. Commit `7e3d520`.
- **`tray.show_all`** (không icon nào nằm sau mũi tên): đã nối; mở overflow cũng đọc tray qua `tray_changed`. Xong code, chưa kiểm trên Windows. `cargo build --locked --release`, clippy (0 warning) và test đều exit 0: 109 passed, 1 ignored (app) + 27 + 6 passed. Commit `c60b413`.
- **Giữ focus bàn phím** khi nút tray, pin, ngôn ngữ nhập hoặc media đang được chọn biến mất: chuyển sang nút bên cạnh (`layout::refocus`, có test). Xong code, chưa kiểm trên Windows. `cargo build --locked --release`, clippy (0 warning) và test đều exit 0: 110 passed, 1 ignored (app) + 27 + 6 passed. Commit `e2fa119`.
- **Icon tray không vừa dock nằm trong mũi tên** (review): overflow liệt kê icon ẩn và cả icon được ghim nhưng bị gập vì dock hẹp (`layout::overflow`, có test); menu tự đóng khi danh sách rỗng. Xong code, chưa kiểm trên Windows. `cargo build --locked --release`, clippy (0 warning) và test đều exit 0: 111 passed, 1 ignored (app) + 27 + 6 passed. Commit `6773792`.

- **Menu overflow đang mở theo kịp dock**: kích thước được tính lại, hoặc menu đóng khi danh sách rỗng, cả khi app, media hay trạng thái đổi (trước đây chỉ khi tray đổi). Xong code, chưa kiểm trên Windows. `cargo build --locked --release`, clippy `-D warnings` và test đều exit 0: 122 passed, 1 ignored (app) + 31 + 6 passed.

- **Focus bàn phím sau hai lần rebuild liền nhau**: hàng cũ được dàn lại từ các nút cũ thay vì lấy `hits` của lần vẽ trước, nên focus sang đúng nút bên cạnh. Lỗi suy từ đường code và có test cho `after_rebuild` (`layout.rs`); chưa tái hiện và chưa kiểm trên Windows.
- **Focus bàn phím được giữ cả khi danh sách app đổi** (review): nút đang chọn đóng đi thì sang nút bên cạnh, bị gập vào menu More thì sang More (`layout::after_rebuild`, có test). Xong code, chưa kiểm trên Windows. `cargo build --locked --release`, clippy (0 warning) và test đều exit 0: 112 passed, 1 ignored (app) + 27 + 6 passed. Commit `c71dfab`.
- **Live glass chập chờn không còn bị mở lại mỗi 2 giây** (review): chỉ tính lại từ đầu khi mất hình sau hơn 60 giây kể từ lần mở (`watch::lost_again`, có test). Xong code, chưa kiểm trên Windows. `cargo build --locked --release`, clippy (0 warning) và test đều exit 0: 112 passed, 1 ignored (app) + 27 + 6 passed. Commit `40ba009`.
- **Timer thử lại live glass có giới hạn** (review): `BEHIND_RETRIES` = 6. Xong code, chưa kiểm trên Windows. `cargo build --locked --release`, clippy (0 warning) và test đều exit 0: 112 passed, 1 ignored (app) + 27 + 6 passed. Commit `81656c3`.
- **C4 (dọn code).** Đã xóa `view::TINT` và tham số thừa của `glass::make_glass`, `gfx::Look`, `gfx::Warp` và hai tham số của `draw_glass`, `view::step_weight`, `SWELL`, `Shape::swell`/`at`, `liquid::swell_maps`, `rest_maps`, các trường con trỏ/sức nặng của `Bar` và mục `weight` trong QA state. Di chuột trên dock không còn vẽ lại mỗi lần chuột nhúc nhích hay mỗi 15 ms (nghi là nguyên nhân lag khi bấm, chưa xác nhận vì chưa chạy app). `view::glass_surface` giữ lại có chủ ý: là phần dự phòng của launcher và pop-up. Các check D12 đến D16 trong `qa\qa.ps1` và phần quay hiệu ứng phồng (`docs/demo.webp`) trong `qa\media.ps1` đã bỏ; lúc đó hai script mới chỉ được parse. `CLAUDE.md` và `PRODUCT.md` còn nhắc tới hiệu ứng cũ.
- **Render bước 5.** Kính wallpaper/solid vẽ bằng `liquid::picture` cho cả cửa sổ (cao `h + room`), nên có bóng ở phần trên dock như live mode. Window region (`limit_clicks`) không đổi, vẫn cắt đuôi bóng phía trên lề 6 DIP ở cả hai chế độ. Chưa kiểm trên Windows (mục 48 phần 8).

### Panel liquid glass (xong code, chưa chạy trên Windows)

- **Kính** (`35bfb2d`, `76d33ba`): biến thể B (phần 9); accent, paused và error đậm hơn để đạt 3,0:1. Panel dùng `glass.panel_tint_ramp` (14, tối đa 16), `tint_ramp` vẫn tối đa 5. Ở tint 0,68 chữ phụ dùng màu chữ chính; ngày ngoài tháng dùng `MUTED` (0,70). Sheen và viền sáng chỉ có ở panel, high contrast không vẽ.
- **Esc đóng panel và menu** (`fix(panels): close on Esc`; chưa chạy trên Windows thật): pop-up không nhận focus nên hook bàn phím lấy Esc (không kèm Ctrl/Shift/Alt/Win) khi đang mở panel hoặc menu; chương trình phía sau không nhận phím đó. Cờ được đặt lại từ trạng thái thật sau mỗi message, và hook tự xóa cờ khi lấy một Esc. Hook chỉ chạy khi không có `--qa`. Cửa sổ quyền admin ở phía trước thì Esc không đóng panel.
- **Cửa sổ pop-up** (`549c212`, `fb32935`, `140f0d2`): panel cộng 20 DIP mỗi phía cho bóng, cắt theo màn hình và mép dock; không còn acrylic hay bo góc DWM. Bấm vào viền này trên chương trình khác chỉ đóng panel, không xuyên xuống. `Gfx::origin` dời gốc vẽ theo pixel nguyên cho nội dung.
- **Nguồn kính pop-up** (`76d33ba`, `109ace4`): live khi có khung hình; nếu không thì từ wallpaper (dải của dock, `DOCK_REACH` 264 DIP phía trong, hoặc `popup_backdrop`) hay nền đặc. `popup_backdrop` chỉ gộp vùng khi không quá 2 x 520 x 720 DIP². Bộ nhớ thêm, **tính chứ chưa đo**: dải wallpaper của dock sâu hơn spec 16 DIP (264 thay vì 248), thêm khoảng 0,25 MB ở 1920 px, 100 %; `popup_backdrop` tối đa 6 MB ở 100 %, 24 MB ở 200 % (kiểm lại F1).
- **`glass_panels` mặc định bật** (`a217084`, `de056ce`): dòng `false` do lần chạy đầu cũ ghi được hỏi một lần; `false` do người dùng viết thì giữ nguyên; `config.toml` lỗi lúc khởi động thì panel tắt. Win+A mở control center, Win+N mở lịch, bấm lại để đóng.
- **Taskbar gốc** (`5a8a4a9`): lần ẩn đầu thất bại thì một luồng riêng chờ taskbar của Explorer rồi ẩn ngay; khởi động lỗi thì luồng dừng hẳn trước khi trả taskbar. Sau khi đổi màn hình, độ phân giải, tỉ lệ, sleep/unlock hoặc `TaskbarCreated` cùng handle, app ẩn lại (0,3 / 1 / 3 s). Đã trả taskbar thì tiến trình không ẩn lại; lần ẩn đang chạy dở tự hoàn tác.
- **Khởi động cùng Windows** (`2a08e88`): xem A4 ở trên. Cập nhật đè lên mục đã tắt trong Task Manager thì xóa value Run (hành vi sẵn có). Từ đợt đóng gói, luật này nằm ở `app/src/setup.rs` và test chạy được trên mọi hệ điều hành.
- **`qa/media.ps1`** tách nền pop-up như dock; chưa chạy.
- **Bài test mới, chưa chạy và chưa parse** (không có PowerShell trên Linux): `qa\qa.ps1` thêm C25 đến C29, M7 và ảnh `label`; `qa\desktop.ps1` thêm K18 đến K20. Trạng thái QA có `popup.panel` và `popup.window`. K20 chỉ gửi `WM_DISPLAYCHANGE`: đổi màn hình, tỉ lệ hay độ phân giải thật vẫn kiểm bằng tay.
- **Chờ luồng ẩn taskbar sớm**: luồng UI vẫn trả lời message gửi đồng bộ (`taskbar::join_answering`); chưa kiểm trên Windows. Câu hỏi bật panel và câu hỏi gỡ cài đặt mở ở trên cùng.
- **Còn mở**: lần cài đầu bị ngắt trước `set_autostart` thì lần sau tính là cập nhật, autostart vẫn tắt.
- **Harness Wine** (`run.sh app`) tại `5a8a4a9`: 0 lỗi, 4 SKIP (Wine không vẽ được và bỏ qua `ABM_SETSTATE`); không đi qua luồng ẩn sớm.
- **Gate Linux** (sau khi sửa tài liệu và comment): `cargo test --locked` 198 passed, 0 failed (138 app + 37 `liquid-look` + 17 `liquid-mini` + 6 `liquid-taskband`); clippy `-D warnings` (host và `x86_64-pc-windows-gnu`) và release `cargo zigbuild` đều exit 0.


### Panel và dock mượt hơn (xong code, chưa chạy trên Windows)

Lý do: panel hiện và tắt trong một khung hình, wallpaper và âm thanh được đọc trên UI thread, dock trượt theo timer 10 ms.

- **Chuyển động pop-up**: compositor của Windows (DirectComposition) trượt 8 DIP từ phía dock và mờ dần, 250 ms vào, 167 ms ra. Cửa sổ đã ở chỗ cuối nên nhận click từ khung đầu. Trạng thái đóng ngay; cửa sổ đang mờ không nhận click và được timer ẩn sau khoảng 187 ms. Ẩn ngay, không chuyển động: đổi màn hình, tỉ lệ, thiết bị đồ họa, theme, khóa máy, sleep, chương trình che màn hình, chụp màn hình, mở app (`ShellExecuteExW` chặn UI thread), thoát. Trang khác của panel đang mở không trượt lại; nhãn và preview không chuyển động. Tắt "Animation effects", Remote Desktop hoặc không có GPU: hiện và ẩn như cũ. Icon đến trễ giờ hiện đủ đậm (bỏ fade icon).
- **Wallpaper**: thread `wallpaper` đọc trước vùng cho control center, lịch, mạng, âm thanh sau khi dock được vẽ (chỉ ở chế độ wallpaper), và khi pop-up cần vùng chưa có; trong lúc chờ pop-up chỉ có tint. Dock tạo lại trên cùng màn hình giữ ảnh đã đọc, nên bật tắt auto-hide không đọc lại (đổi `edge` thì đọc lại). Dải wallpaper của chính dock cũng đọc trên thread `wallpaper`: kính cũ giữ đến khi có dải mới; lúc khởi động chỉ có tint; đọc hỏng thì tint, chỉ hỏi lại khi wallpaper, look hoặc vị trí dock đổi.
- **Kính nhanh hơn, byte giống hệt** (bản cũ giữ dưới `cfg(test)` để so): trên Linux, compose 400x430 còn khoảng 40 % thời gian cũ, blur còn 54 đến 69 %. **Chưa đo trên Windows.**
- **Âm thanh**: mọi lời gọi chạy trên thread `status`; UI chỉ gửi lệnh, hiện giá trị mong muốn và không chờ; nhiều lệnh đặt cùng đích được gộp. Thanh âm lượng đang giữ không bị kéo ngược. Audio service khởi động lại thì thiết bị được lấy lại.
- **Dock trượt**: thread `frames` chờ `DwmFlush` rồi post `WM_FRAME`, mỗi khung hình một bước, chỉ sống khi dock đang chạy; chờ hỏng ba lần liền thì ngủ 8 ms; quá 500 ms thì đặt dock vào đích. Progress "busy" vẽ mỗi 33 ms.
- **Đo và script**: log `--log`/`--qa` có dòng `perf ...`; thêm `qa\smooth.ps1`, `qa\mini-memory.ps1`; `qa.ps1`, `desktop.ps1`, `media.ps1` không đụng tiến trình và cửa sổ của người dùng; CI (job Windows) parse các `qa\*.ps1` bằng Windows PowerShell 5.1 và biên dịch C# của chúng (chi tiết ở `QA.md`).

### Đợt polish (xong code, chưa chạy trên Windows)

Sửa lỗi và làm dock phản hồi nhanh hơn. Chưa mục nào dưới đây được kiểm trên Windows 11.

- **Hình**: nét icon dày 1,5 DIP ở mọi scale (trước đây bị nhân scale hai lần); icon dưới 12 DIP mảnh hơn, nét tối đa 3/24 cạnh icon. Ảnh và icon app được giải mã đúng kích thước vẽ, đặt trên pixel nguyên.
- **Chữ**: hai cấp phân biệt bằng độ đậm (giờ và tiêu đề 600, dòng phụ 400; giờ cỡ 13), không còn chữ dưới 12. Trang Decor rộng 528.
- **Pin và đồng hồ**: ở cỡ compact mức pin không còn dính viền; badge sạc 9 DIP, nét tối đa 3/24; cột đồng hồ giữ nguyên độ rộng trong ngày (giờ kiểu 12 tiếng); ảnh cắt Cover bắt đầu trên pixel nguyên.
- **Phản hồi**: icon cửa sổ (`window_icon`) được hỏi trên luồng `icons`, chỉ khi các nguồn trước thất bại; dấu cửa sổ đang chọn đổi ngay khi có sự kiện foreground; rê chuột chỉ vẽ lại dock liên quan.
- **Thao tác**: con lăn trên loa hoặc trên "đang phát" hiện mức âm lượng mới, trong panel thì chỉnh slider dưới con trỏ; dòng mạng báo Connecting / Could not connect / Not changed; menu dock ghi Ctrl+Alt+Shift+R cạnh Quit Glassbar. Lăn xuống không bao giờ bỏ tắt tiếng ứng dụng, kể cả khi chỉ một số phiên âm thanh của nó đang tắt.
- **Vườn hiện và mờ**: hiện dần 160 ms, mờ dần 120 ms (chỉ đổi alpha của cửa sổ, không vẽ lại). Ẩn ngay khi có chương trình toàn màn hình, khi tắt animation, phiên remote, không có GPU hoặc khoá máy.
- **Trạng thái nút trên khung gỗ**: ô lõm, góc bậc 1 ô (đang chọn, rê chuột, cần chú ý); dấu đang chạy 2x2, dấu đang chọn hoặc cần chú ý 8x2 ô. Tắt khung thì như cũ.
- **Bấm mèo, đèn lồng trên kệ** (dock): đổi trạng thái tới buổi kế tiếp (hoặc quá 10 giờ), bấm lại thì trở về; không lưu vào config. Với UI Automation hai món là nút. QA: `WM_QA_SHELF` w = 5, l = bấm món thứ l; state có `shelfFlipped`.
- **Tranh theo buổi**: khung gỗ và mực đổi màu theo buổi (sáng dùng màu ngày, chạng vạng và đêm có bảng màu riêng, `frame::colours`); tấm nền icon tray giữ gỗ ban ngày. Tuyết trên mặt đất và người tuyết trắng xanh dịu từ chạng vạng. Vườn có dải cỏ trên đất (mùa đông không có), cây trồng theo cụm, thêm bó lúa; tắt khung thì cỏ và đất đi xuống theo hai đầu tròn của dock. Mèo thức và đèn lồng tắt giữ màu gốc ban đêm, chỉ tối đi.
- **Gate trên Linux** sau khi gộp `feature/polish-art`: `cargo test --locked`, clippy `--workspace --all-targets -D warnings` cho Linux và cho `x86_64-pc-windows-gnu`, `cargo zigbuild --locked --release --target x86_64-pc-windows-gnu` và `git diff --check` đều exit 0; 183 (app) + 74 (`liquid-look`) + 22 (`liquid-mini`) + 6 (`liquid-taskband`) passed, 0 failed. Test phía Windows không chạy.

### E. Sau khi chạy ổn

Đổi tên Glassbar; chạy và sửa tiếp `qa/*.ps1`; thêm đủ licence text của crate trước khi phát hành file exe.

## 6a. Con lăn âm lượng, theme homestead, liquid-mini

- **Con lăn trên "đang phát"**: chỉnh âm lượng của đúng app đó. Chưa thử với trình phát thật.
- **Theme `homestead`** (`theme = "homestead"`): có sẵn trong app, thêm tranh pixel nông trại ở hai đầu dock. File `themes\homestead.toml` của người dùng không còn được đọc. Mới chỉ xem ở 96 dpi.
- **`liquid-mini`** (crate `mini/`): cửa sổ nhỏ cho YouTube Music, đóng cửa sổ vẫn phát tiếp. Menu chuột phải của dock có mục "Mini player" khi `liquid-mini.exe` nằm cùng thư mục với exe đang chạy (`logic::beside`; `--qa` chỉ ghi log `action launch …`). File setup từ 1.1.0 cài kèm nó (phần 2).
  - Phải phát hành kèm `WebView2Loader.dll` (build tự đặt cạnh exe).
  - Bộ nhớ khoảng 343 MB private khi mở YouTube Music: **không** nhẹ hơn một tab trình duyệt.
  - Chưa kiểm: đăng nhập Google, bấm menu ở tray, vị trí cửa sổ khi dock đang chạy hoặc scale trên 100%.
  - **Giảm bộ nhớ khi ẩn (Windows)**: khi cửa sổ bị ẩn hoặc thu nhỏ, app đặt mức bộ nhớ của WebView2 xuống Low; khi hiện lại thì về Normal. Chỉ một chỗ quyết định: nhánh `MainEventsCleared` trong `mini/src/window.rs`, dựa vào trạng thái thật của cửa sổ. WebView2 cũ hơn 114 không có tính năng này: app chạy như trước, log `--qa` có dòng `memory level not set`. **Chưa đo trên Windows**: chưa biết giảm được bao nhiêu RAM, chưa biết nhạc và phím media có bị ảnh hưởng không.
  - Mức Low có thể chỉ chuyển bộ nhớ ra đĩa chứ không giải phóng. Khi đọc số đo phải xem cả private working set lẫn commit. Không thấy tiết kiệm rõ thì bỏ thay đổi này.
  - Không dùng `TrySuspend` (dừng script của trang) và không thêm tham số trình duyệt. Việc nên thử tiếp, ở commit riêng: đặt `IsVisible = false` khi ẩn hoặc thu nhỏ để giảm CPU và GPU.

## 6b. Linux (GNOME Shell 50)

Gồm extension `linux/liquid-dock@heizdoobert` (dải ở đáy màn hình chính: tranh pixel, chip "đang phát" có con lăn chỉnh âm lượng, nút Mini player, và nút app đã ghim cùng app đang chạy trong `apps.js`; không có cài đặt) và `liquid-mini` chạy trên Linux (WebKitGTK). Cách cài: README, mục Linux. CI có thêm job `linux` (`ubuntu-24.04`) chỉ build, clippy `-D warnings` và test `-p liquid-mini`.

`liquid-mini` trên Linux xóa cache HTTP (đĩa và bộ nhớ) của WebKit 5 giây sau khi sang bài mới, chỉ khi cửa sổ đang ẩn; không đụng cookie, localStorage, IndexedDB, service worker, HSTS. Việc này giữ đĩa gọn; **không** thấy giảm RAM. Trên Windows cũng vậy, nhưng chỉ xóa cache đĩa của WebView2 (`DISK_CACHE`), khi cửa sổ đang ẩn hoặc thu nhỏ. Bản Windows **chưa** chạy trên máy Windows thật: chưa kiểm cache có được xóa, dung lượng đĩa, việc giữ đăng nhập, và runtime cũ không có `ICoreWebView2Profile2`.

WebKit của `liquid-mini` trên Linux có giới hạn bộ nhớ 1500 MB (web process qua một phần ba thì bỏ bớt thứ tạo lại được, không bao giờ kết thúc trang). Dữ liệu và cookie vẫn ở đúng thư mục, đúng định dạng cũ. Chưa kiểm việc giữ đăng nhập bằng tài khoản thật.

### Đã kiểm, chỉ trong container (2026-12-24)

- **Ubuntu 26.04 và 24.04**: build `--locked --release`, clippy `-D warnings`, test `-p liquid-mini` đều exit 0 (12 passed). Job `linux` trên GitHub **chưa chạy lần nào**.
- **`linux/test/check_ext.py`** (GNOME Shell 50.1 headless, player MPRIS giả, stream `pacat`): 45/45 PASS.
- **`linux/test/check_apps.py`** (2026-12-24, GNOME Shell 50.1 headless trên Ubuntu 26.04, `RUNG=2`, thư mục HOME và bus riêng): 15/15 PASS. Kiểm nút app: mở, chuyển, thu nhỏ, đi qua các cửa sổ, chuột giữa, menu, ghim, tắt rồi bật extension. `check_ext.py` chưa chạy lại sau thay đổi này.
- **Trên desktop thật**: extension chạy được trên một máy Ubuntu 26.04, nhưng Ubuntu Dock ở đáy che mất dải, nên phải tắt Ubuntu Dock. Chưa có menu tràn: khoảng 25 nút là chạm tranh pixel trên màn hình 1920 px. Chưa có tên app khi rê chuột.
- **Đầu cuối với `liquid-mini` thật** (cùng GNOME Shell, PulseAudio null sink, `--qa` qua một script bọc tên `liquid-mini`, file `linux/liquid-mini.desktop` nguyên bản): 23/23 PASS. Nút trên dock mở app; đóng cửa sổ thì tiến trình vẫn chạy; chip hiện; mỗi nấc con lăn đổi đúng stream của nó 2 đơn vị, stream khác và loa giữ nguyên; bấm chip thì tạm dừng và phát tiếp. Script kiểm đầu cuối không nằm trong repo.
- **Tên thấy được ở trang `--qa`**: MPRIS `org.mpris.MediaPlayer2.org.webkit.app-<hash>.Sandboxed.instance-N`, Identity `YouTube Music`, DesktopEntry rỗng; stream `application.name` = `YouTube Music`, không có `application.id`, tiến trình `WebKitWebProcess` là con của `liquid-mini`. Cách khớp tên hiện tại dùng được.
- **Tên MPRIS và chip, ở trang `--qa`**: trong GNOME Wayland headless này, đóng cửa sổ rồi chờ 25 s (chưa đụng vào trang) thì **không** có tên MPRIS nào và chip không hiện. Tên xuất hiện sau khi bấm tạm dừng rồi phát trên trang, nên lượt kiểm đầu cuối phải làm thêm việc đó. Chưa rõ nguyên nhân (cần cú bấm của người dùng hay chỉ cần đổi trạng thái phát). Một lượt thử trước trên X11 đã thấy tên mà không bấm gì.
- **Chữ trên chip**: ở trang `--qa`, chip giữ tên cũ trong khi `Metadata` đọc trực tiếp đã đổi theo tiêu đề trang (WebKit không báo thay đổi). Với player giả có báo `PropertiesChanged`, chip đổi theo bài mới (`chip-follows-a-new-track`).
- **Link http(s) không tải được** (tên miền không tồn tại, chứng chỉ tự ký): giờ mở bằng trình duyệt đúng một lần, nhạc phát tiếp. Kiểm bằng bản build tạm cho trang `--qa` tự nhảy tới link; bản không có handler thì mất trang đang phát.
- **Thư mục `--qa`** nằm trong `XDG_RUNTIME_DIR`; khi không có biến này thì `/tmp/liquid-mini-qa` với quyền 0700, từ chối nếu là symlink hoặc của người khác (đã thử cả hai).
- **Extension và Chromium**: tên bus chỉ được dùng làm tên app khi player không có DesktopEntry lẫn Identity, vì Chrome, Chromium và app nhúng đều dùng `org.mpris.MediaPlayer2.chromium.instance<pid>`.

**Gate trên Windows** (2026-12-24, cùng mã Rust): `cargo build --locked --release`, `clippy --locked --workspace --all-targets -- -D warnings` và `test --locked --workspace` đều exit 0: 141 passed, 1 ignored (app) + 35 (`liquid-look`) + 11 (`liquid-mini`; Linux có thêm 1 test `cfg(unix)`) + 6 (`liquid-taskband`) passed. Không chạy lại `qa\qa.ps1`.

### Chưa kiểm

- Chip có đổi theo bài tiếp theo trên trang YouTube Music thật hay không.
- Đăng nhập GNOME thật (kể cả bước đăng xuất, đăng nhập rồi `gnome-extensions enable`), PipeWire, trình phát thật (Chrome, Firefox, Spotify...), con lăn và touchpad vật lý, HiDPI hay scale khác 100%, nhiều màn hình, khóa màn hình, đăng nhập Google, GPU thật.
- Trang YouTube Music thật với dock: chỉ mới chạy trang `--qa`.
- Icon tray của `liquid-mini` trên GNOME: chưa bấm.

**Extension dựa vào trường private của GNOME Shell**: `Main.panel.statusArea.dateMenu._messageList._messageView._mediaSource` (`MprisSource`), và `_playerProxy`, `_mprisProxy`, `_busName` của từng player. Bản GNOME khác có thể đổi; `metadata.json` chỉ khai báo `shell-version` 50.

## 6c. Decor: tranh pixel trên dock

Branch `feature/decor`, PR #15. Tranh "cosy farm pixel art" do dự án tự vẽ (`look/src/sprites.rs`); không chép hay vẽ lại hình của game nào.

- **Mùa và giờ**: mùa theo tuần trong tháng (ngày 1-7 xuân, 8-14 hè, 15-21 thu, 22 trở đi đông); buổi 5-7 sáng, 8-16 ngày, 17-18 chạng vạng, còn lại đêm. `GLASSBAR_DECOR_TIME=22-30` đặt giờ-ngày cho lượt `--qa` (mặc định 13-15). Không có timer; chuyển động duy nhất là vườn hiện và mờ dần (phần 6, "Đợt polish").
- **Vườn** (`garden`): cửa sổ riêng click xuyên qua, đứng trên mép trên của dock; chỉ khi dock ở đáy; ẩn dưới cửa sổ phóng to (`app/src/garden.rs`, `look/src/garden.rs`).
- **Kệ** (`shelf`, `shelf_items`): 12 món trong chỗ trống của dock. `layout::shelf` chỉ đặt món khi nó cách mọi nút, tranh hai đầu, cột khung và món trước đó ít nhất 1 ô; mở nhiều app thì món bị che biến mất, đóng bớt thì hiện lại. Tên kèm vị trí 0-1000 theo bề ngang dock, dùng chung cho mọi màn hình. Tắt công tắc không mất danh sách; bấm ô chỉ sửa đúng mục đó trong `shelf_items`, giữ dòng và chú thích viết tay. Món giữ màu xanh lá như mùa hè quanh năm (chỉ đổi theo buổi), và giữ chỗ theo dạng rộng nhất của nó (mèo ngủ rộng hơn mèo thức).
- **Khung gỗ** (`wood_frame`): thay kính của riêng dock bằng gỗ và giấy; panel, menu, launcher giữ kính. Icon tray có tấm nền gỗ (`frame::WOOD`) để cả icon trắng (dark mode) lẫn gần đen đều thấy. Tắt khi high contrast. Khung đổi màu theo buổi (phần 6, "Đợt polish").
- **Trang Decor**: từ liên kết "Decor" cuối dòng tiêu đề trang dock hoặc menu chuột phải của dock. Ba công tắc và lưới 6 x 2: bấm để thêm vào chỗ trống đầu tiên bên trái, bấm món đang có để bỏ; hết chỗ thì ô mờ, ghi "No room now".
- **Gate trên Linux** sau khi gộp và sau các bản sửa (vườn ẩn đúng lúc, kể cả console cổ điển; panel giữ kính dưới khung; kệ, icon tray và trang dock theo review; kéo món): `cargo test --locked --workspace`, clippy `-D warnings` cho Linux và cho `x86_64-pc-windows-gnu`, `cargo zigbuild --locked --release --target x86_64-pc-windows-gnu` và `git diff --check` đều exit 0; 165 (app) + 68 (`liquid-look`) + 22 (`liquid-mini`) + 6 (`liquid-taskband`) passed, 0 failed. Test phía Windows không chạy.
- **Kéo món** (`ui/shelfdrag.rs`, chỉ khi trang Decor mở): kéo từ lưới xuống dock hoặc dọc dock; khung nét đứt ở ô trống gần nhất (`layout::shelf_target`, lệch quá nửa bề ngang món thì không có khung), thả ra thì ghi `shelf_items`. Món đang trên dock thì chuyển chỗ, không nhân đôi. Bấm không kéo trên lưới vẫn thêm/bỏ như cũ. Thả ngoài dock, chỗ bị chiếm, mất capture, Esc (lần đầu chỉ huỷ kéo), đóng hoặc chuyển trang (cả Win+A), đổi màn hình, dock ẩn: giữ nguyên, và sau khi bị huỷ thì lần thả chuột kế tiếp không bấm gì. Thả trên lưới sửa tại chỗ mục trong `shelf_items` (tên trùng thì chỉ mục đầu). Trang đóng thì chỉ mèo và đèn lồng nhận bấm, không kéo. Ảnh dưới con trỏ là một cửa sổ layered nhỏ riêng (`garden::ghost`), vì không cửa sổ nào sẵn có phủ hết đường từ trang xuống dock.
- **Chưa làm**: Trang Decor, cũng như các panel khác, chỉ có Esc cho bàn phím: chưa có focus bằng phím và chưa công bố phần tử UI Automation.
- **Đã chạy trong container Wine** (bản `d398dba`, `--qa` trừ khi ghi khác): bốn cảnh 9-3, 13-10, 18-17, 22-25 với cả ba công tắc bật; trang Decor, công tắc và chú thích được giữ trong config.toml, 1366x768 (bản trước khi có kéo món, `c15c65a`); kéo bằng chuột thật: từ ô xuống dock, dọc dock, ra ngoài dock, lên chỗ đã bị chiếm, chuyển trang và mất capture; Esc giữa lúc kéo chỉ thử bằng message được post; hàng xóm của mèo giữ nguyên vào ban đêm; mở 16 app: món trên kệ từ 4 còn 2, đóng lại thì về 4; để yên 180 s: frame 3 -> 3, vườn chỉ vẽ một lần, CPU 0,43 s so với 0,42 s của bản trước khi có decor; di chuột và di cửa sổ: CPU của app như trước; `edge = "top"`, compact, tắt hết thì chỉ khác bản cũ tối đa 13/255 ở phần bóng; thoát app thì các cửa sổ bị gỡ.
- **Chưa kiểm trên Windows 11 thật**: vườn tự ẩn khi một cửa sổ được phóng to (Wine không gửi EVENT_OBJECT_LOCATIONCHANGE cho hook giới hạn một process; post refresh thì logic đúng); Win+A giữa lúc kéo; công tắc và kệ đôi khi hiện chậm một bước trong Wine (bản cũ trong Wine cũng vậy); click xuyên vườn mới chỉ kiểm trong Wine; auto-hide, full screen, hai màn hình khác scale, sleep qua lúc đổi buổi, live glass khi có vườn; viền trắng quanh khung và panel thấy trong Wine thì trên Windows phải không có. QA popup code 14 = bấm món thứ n; code 3 với 24 = liên kết "Decor". Kéo: `WM_QA_SHELF` (72), w = 0 bấm ô thứ l, 1 nhấn món thứ l đang đứng, 5 bấm rồi thả nó, 2 di chuyển, 3 thả (l = x,y theo pixel của dock đầu, y âm là phía trên), 4 mất capture; Esc = gửi `WM_ESCAPE` (51); state có `shelfDrag`.

## 7. Lỗi và rủi ro đã biết

- **Always show the dock giữ dock luôn hiện (2026-12-24)**: bỏ việc dock tránh sang bên khi có cửa sổ phóng to; dải app bar được giữ nguyên. build `--release --locked`, clippy `-D warnings`, test đều exit 0: 140 passed, 1 ignored (app) + 35 (`liquid-look`) + 11 (`liquid-mini`) + 6 (`liquid-taskband`). `qa\qa.ps1 -NoBuild` một lượt: 92 PASS, 1 FAIL (F3: 11 thread, lỗi đã biết), 4 SKIP (D6, D8, B13, L2: Windows từ chối đổi focus). B13 (phóng to thì dock vẫn hiện) chưa chạy được. Chưa thử trên desktop thật: cửa sổ phóng to dừng trên dock, phóng to rồi full screen, `edge = "top"`, nhiều màn hình; `qa\desktop.ps1` chưa chạy.
- **QA sau khi gộp ba branch và thêm mục "Mini player" (2026-12-24)**: build `--locked --release`, clippy `-D warnings`, test đều exit 0: 141 passed, 1 ignored (app) + 35 (`liquid-look`) + 8 (`liquid-mini`) + 6 (`liquid-taskband`). `qa\qa.ps1 -NoBuild` một lượt: 97 PASS, 1 FAIL trên 98 mục, không SKIP; X1 PASS. FAIL là F3: 13 thread (giới hạn 10), cao hơn các lượt trước (11 đến 12). Diff không thêm chỗ tạo thread nào; chưa rõ vì sao tăng. Chưa bấm mục "Mini player" lần nào (`qa.ps1` chỉ thấy nó trong menu).
- Mọi mục còn mở ở phần 6.
- **Giới hạn đã biết của `perf/smooth-panels`** (đọc code, chưa kiểm trên Windows):
  - Shell bị treo thì panel chỉ có tint (thread `wallpaper` không có hạn chờ).
  - Tắt animation, Remote Desktop hoặc không có GPU thì dock và pop-up nhảy thẳng tới đích.
  - Click vào chương trình khác nằm dưới panel đang mờ bị mất trong tối đa khoảng 190 ms.
  - Sau khi audio service khởi động lại, âm lượng chỉ phục hồi khi nó được đọc lần kế tiếp.
  - Ảnh nền của panel giữ khoảng 3 MB ở 100 % và 12 MB ở 200 % cho một vùng (tối đa gấp đôi khi gộp vùng; tính từ kích thước, chưa đo), có từ lúc khởi động, kể cả khi không mở panel nào.
  - `IPolicyConfig` (đổi loa mặc định) giờ được gọi từ thread MTA.
  - Mức bộ nhớ Low của WebView2 có thể chỉ đẩy bộ nhớ ra đĩa; đo không thấy tiết kiệm rõ thì bỏ thay đổi đó.
- Sign-out: nếu Explorer đã đóng trước khi app nhận `WM_ENDSESSION`, app không trả được auto-hide, và guard cũng bị Windows kết thúc. `taskbar.txt` còn đó, nên `--recover` (hoặc `--restore` chạy tay) ở lần đăng nhập sau sẽ trả lại.
- `--recover` không chạy nếu file exe đã bị xóa hay chuyển chỗ, nếu policy tắt RunOnce, hoặc trong Safe Mode (value được giữ cho lần đăng nhập thường sau đó). Khi đó dùng `--restore`.
- Tài liệu Microsoft khuyên không liên tục tạo lại value RunOnce. App ghi một lần mỗi lần giấu taskbar (khởi động, Explorer restart), không theo timer.
- Nếu thư mục dữ liệu bị xóa khi taskbar đang ẩn, thiết lập auto-hide gốc bị mất: taskbar hiện lại nhưng vẫn auto-hide.
- Nếu app thoát sớm trên Windows, xem `%TEMP%\glassbar.log` (chạy với `--log`) trước.
- `taskkill /IM` giết cả app và guard, taskbar không tự trở lại cho đến lần đăng nhập sau (`--recover`). Đề xuất chưa làm: guard dùng tên exe khác.
- Với `--log`, tên app, tên file gần đây, tooltip của tray và giá trị đã copy được ghi vào log. Không chia sẻ log thô; bản tóm tắt của `qa\smooth.ps1 -Log` thì được. Các dòng `perf` chỉ có số và tên cố định.
- App đã lấy `ITaskbarList3` trước khi `Taskband` chạy có thể không gửi badge cho đến khi app đó khởi động lại.
- Chưa đo: CPU khi làm mờ wallpaper 4K, click trong viền bóng, nội dung có bảo vệ (DRM).
- Vì lượt `--qa` không còn gõ Alt, Windows có thể từ chối đưa cửa sổ ra trước: các mục của `qa\qa.ps1` cần foreground thật có thể chập chờn (lượt chạy đầu đã gặp, xem dòng dưới).
- Lượt `qa\qa.ps1` đầu tiên (2026-12-24): 90 PASS, 6 FAIL. Đã sửa script: S3 chờ 120 s; D6, D8, B13, L2 (và D4, D5) báo SKIP khi Windows từ chối đổi foreground; C2 chờ file được ghi; F1 giới hạn 90 MB khi dock đang hiện; lỗi giữa chừng vẫn tắt app. Lúc sửa mới chỉ parse; lượt chạy lại ở dòng dưới.
- **QA cuối (2026-12-24, commit `c2451df`, exe release, `qa\qa.ps1 -NoBuild`)**: 91 PASS, 1 FAIL, 4 SKIP trên 96 mục; X1 PASS. Build, clippy `-D warnings` và test đều exit 0: 132 passed, 1 ignored (app) + 31 + 6 passed. Chạy 3 lượt:
  - SKIP (cả 3 lượt, Windows từ chối đổi foreground, chưa được kiểm): D6, D8, B13, L2.
  - FAIL F3 (cả 3 lượt, 11 hoặc 12 thread, giới hạn 10): Glassbar gốc trên cùng máy đo được 9. Bản fork có thêm hai thread chạy cả trong `--qa`: `config` (theo dõi `config.toml`) và `status`. Phần còn lại dao động theo thread pool/COM của Windows. Lượt QA đầu tiên của bản fork đo được 10 và PASS; bản gốc mới đo một lần. Giới hạn chưa đổi, chờ người dùng quyết định.
  - T3 FAIL ở lượt 1, PASS ở lượt 2 và 3: log lượt 1 cho thấy menu overflow có mở (`"overflow":1`) nhưng dòng state được ghi 1,27 s sau khi bấm mũi tên (lượt 2: 0,5 s), còn script đọc ở khoảng 0,75 s nên thấy state cũ. Đây là một lần trễ UI thứ hai, chưa rõ nguyên nhân, không có gì cho thấy do `flush()`. Việc tiếp theo: `State` trong `qa.ps1` nên chờ dòng state mới thay vì ngủ 250 ms.
  - Q1 FAIL ở lượt 3 là do script chẩn đoán (bản sao của `qa.ps1` có biến `$m` đè bảng message `$M`), không phải lỗi app; lượt 1 và 2 PASS.
- **UI đứng khoảng 1 s sau khi bật/tắt auto-hide: `flush()` không còn ghi đĩa trên UI thread; chưa đo lại độ trễ.** Số đo trước khi sửa, khi `Store::flush()` còn ghi đĩa ngay trên UI thread: 20 lần bật tắt: 1 lần flush mất 1,46 s, `make_bars` chỉ 3 đến 9 ms (lần 1,46 s này không tách từng bước). Trung vị của lần UI chặn lâu nhất sau mỗi lần bật tắt là khoảng 106 ms, trong khi `flush` cộng `make_bars` thường dưới vài chục ms (trung vị dưới 10 ms): phần lớn độ trễ thường ngày nằm ở chỗ khác, chưa đo (người dùng từng báo click bị trễ). 80 lần nữa, đo từng bước ghi: bước đầu (`canonicalize`, `create_dir_all` và tạo file `.tmp`, đo chung) lâu nhất 872 ms (1 lần), `sync_all` lâu nhất 101 ms, `rename` dưới 3 ms. Đo với `%TEMP%` trong `--qa`, chưa đo `%APPDATA%`.
  - Cách sửa (`store::Saver`): `flush()` chỉ giao thay đổi rồi trả về ngay. Mỗi lúc có tối đa một thread `save`, nên thứ tự được giữ; thread tự kết thúc khi hết việc. Cách ghi vẫn là `.tmp`, `sync_all`, `rename`. Lỗi ghi được báo qua `WM_CONFIG` như trước, và được thử lại ở lần đổi sau hoặc khi thoát.
  - Khi đang ghi, `reload()` chưa nhận nội dung mới của file, để không nhầm lần ghi của chính app với lần sửa của người dùng. Ghi xong thì nó được gọi lại.
  - Thoát app (kể cả do gỡ cài đặt, qua `WM_CLOSE`) dùng `Store::finish()`. `WM_ENDSESSION` trả taskbar trước, rồi chờ `Saver::wait()`. Cả hai chờ không giới hạn, như khi ghi trên UI thread trước đây. Gỡ cài đặt vẫn buộc đóng app sau khoảng 3 s như cũ. `taskbar.txt` không đổi cách ghi.
  - Còn trên UI thread, chưa đổi: lần ghi `config.toml` đầu tiên khi chưa có file (`first_start`, lúc khởi động).
  - Đã kiểm: build, clippy `-D warnings`, test đều exit 0 (136 passed, 1 ignored (app) + 31 + 6 passed; có test cho thứ tự, chờ khi thoát, báo lỗi, reload trong lúc ghi). `qa\qa.ps1` một lượt: 91 PASS, 1 FAIL (F3: 11 thread, giới hạn 10), 4 SKIP (D6, D8, B13, L2); X1 PASS. Chưa thử: sign-out thật, gỡ cài đặt thật, ổ đĩa chậm thật.
- **Lời gọi khác trên UI thread cũng có thể chặn (đọc code, chưa đo, chưa sửa)**: `SHAppBarMessage` khi bật/tắt auto-hide (`make_bars`, chờ Explorer; `--qa` không gọi); `ShellExecuteExW` khi mở app; `Path::exists` cho pin (ổ mạng) và đọc file theme khi `config.toml` được sửa. Độ sáng (DDC/CI), radio, Wi-Fi, mạng dây và `tasks::window_icon` (thread `icons`) đã chạy trên thread riêng.
- **Bộ nhớ F1 (75 đến 76 MB khi dock đang hiện) không phải do bản fork**: build `b48ae25` (Glassbar 1.0.0 gốc) và chạy `qa.ps1` của chính nó trên cùng máy cũng được 75,7 MB (FAIL với giới hạn cũ 60 MB; bản đó còn FAIL W1). Số 54 đến 57 MB trong `QA.md` đo ở điều kiện hoặc máy khác. Giới hạn 90 MB trong `qa.ps1` vì vậy chỉ phản ánh máy này.
- Trang "Dock settings" giờ vẫn mở khi các dock được tạo lại (`make_bars`). Trên nhiều màn hình, trang đang mở ở màn hình mất dock chỉ được kẹp chỉ số về dock cuối (vị trí cửa sổ không được tính lại ngay lúc đó); chưa thử vì `--qa` chỉ có một màn hình.
- Vẫn chưa kiểm trên Windows thật (chạy không có `--qa`): toàn bộ checklist phần 8.
- Người dùng báo click trên dock bị trễ khi chạy `--qa`. Chưa đo; nghi do `view::step_weight` vẽ lại liên tục, chưa xác nhận.
- File theme trong `themes\` không được theo dõi: sửa nó chỉ có tác dụng khi giá trị một thiết lập trong `config.toml` đổi (ví dụ đổi `theme` sang `default`, lưu, rồi đổi lại) hoặc khi khởi động lại app. Lưu lại mà không đổi giá trị nào thì không đủ.

## 8. Checklist Windows 11, theo thứ tự làm

Một lượt trên một PC Windows 11, gộp ba phần của `perf/smooth-panels`, decor, đợt polish (đều đã ở `main`) và đợt đóng gói. Làm từ trên xuống. Ghi kết quả từng mục kèm build Windows, GPU, số màn hình và DPI. Chưa mục nào đã chạy.

### (a) Chuẩn bị, làm trước mọi thứ

- [ ] **1.** Lấy code. `git fetch origin`, `git switch main`, `git pull` (tên remote có thể khác; đợt đóng gói chưa merge thì dùng `feature/packaging`). Phải thấy: `git log --oneline -1` là commit mới nhất của branch.
- [ ] **2.** Build và test bản "sau" (PowerShell tại thư mục repo, toolchain ở phần 4):
  ```powershell
  $env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\glassbar-build\target"
  cargo build --locked --release --workspace
  cargo clippy --locked --workspace --all-targets -- -D warnings
  cargo test --locked --workspace
  $new = "$env:CARGO_TARGET_DIR\release\glassbar.exe"
  ```
  Phải thấy: ba lệnh cargo exit 0. Lần build đầu mất vài phút (ước tính).
- [ ] **3.** Build bản "trước" (commit `5953337`, chỉ thêm dòng đo thời gian) ở checkout thứ hai, target riêng:
  ```powershell
  git worktree add ..\glassbar-before 5953337
  Push-Location ..\glassbar-before
  $env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\glassbar-build\before"
  cargo build --locked --release --workspace
  Pop-Location
  $env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\glassbar-build\target"
  $old = "$env:LOCALAPPDATA\glassbar-build\before\release\glassbar.exe"
  ```
- [ ] **4.** Thoát mọi dock đang chạy (chuột phải > **Quit Glassbar**) và `liquid-mini` (tray > Quit). Phải thấy: Task Manager không còn tiến trình Glassbar, taskbar gốc có mặt.
- [ ] **5.** Biết chỗ log: chạy thường với `& $new --log` thì log ở `%TEMP%\glassbar.log`, **bị ghi đè mỗi lần khởi động có `--log`** (chép ra trước khi chạy lại); chạy `--qa` thì ở `%TEMP%\glassbar-qa\qa.log`. **Log thô chứa tên app, tên file gần đây, tiêu đề, tooltip tray và giá trị đã copy: không chia sẻ.** Bản tóm tắt của `smooth.ps1 -Log` chỉ có số đo và tên cố định, chia sẻ được.
- [ ] **6.** **Đường lui, làm trước mọi mục dưới đây.** Ghi lại thiết lập auto-hide của Windows, mở sẵn Task Manager và một PowerShell tại thư mục repo. Chạy `& $new --log`, bấm **Ctrl+Alt+Shift+R** (Alt trái): app thoát, taskbar trở lại đúng thiết lập đó. Chạy lại, rồi `taskkill /F /IM glassbar.exe` (giết cả guard), rồi `& $new --restore`: taskbar trở lại, `%APPDATA%\liquid-taskbar\taskbar.txt` biến mất. Nếu không đạt: sign-out, sign-in; rồi Settings (Win+I) > Personalization > Taskbar. **Chưa đạt thì dừng.**

### (b) Rủi ro cao nhất

- [ ] **7.** Taskbar gốc trở lại sau: Ctrl+Alt+Shift+R, Quit, End task trong Task Manager (hoặc dock chạy lại), crash, `--restore`, uninstall.
- [ ] **8.** App sống quá 60 giây và dock hiện ra. Phải thấy sau đó: nếu app crash thì guard chạy lại nó, taskbar vẫn ẩn.
- [ ] **9.** Sign-out rồi sign-in, autostart bật và tắt; restart Explorer khi app đang chạy. Phải thấy: taskbar gốc không ở lại khi dock chạy, và có mặt khi dock không chạy.
- [ ] **10.** Mất điện: tắt cứng máy ảo khi taskbar đang ẩn, rồi đăng nhập, autostart tắt và bật. Tắt: taskbar trở lại với thiết lập gốc, `taskbar.txt` và value RunOnce biến mất. Bật: dock chạy, sau khoảng một phút value RunOnce có mặt, `taskbar.txt` vẫn giữ thiết lập gốc; Quit thì taskbar trở lại đúng.
- [ ] **11.** Hủy tắt máy: mở Notepad có nội dung chưa lưu hoặc app khác chặn tắt máy, chọn Shut down rồi Cancel, autostart bật. Nếu Glassbar đã thoát thì taskbar gốc phải có mặt; nếu chưa thì dock vẫn chạy bình thường.
- [ ] **12.** `taskkill /F /IM glassbar.exe`, sign-out, sign-in: taskbar trở lại.
- [ ] **13.** Cài đặt, lần đầu. Dùng `Glassbar-Setup-<phiên bản>.exe` lấy từ CI (artifact hoặc release), trên máy chưa cài Glassbar. Double-click; câu hỏi có nút mặc định là **No** (bấm Enter là No). Chọn No: không có gì chạy, không có value Run, Glassbar có trong Start menu. Gỡ, cài lại, chọn Yes: dock hiện; value Run chỉ xuất hiện sau khoảng 10 giây; Quit hoặc làm dock lỗi trong 10 giây đầu thì ghi lại value Run có còn không. Sign-out, sign-in: đo thời gian còn thấy taskbar cũ.
- [ ] **13a.** SmartScreen và Smart App Control, với file tải từ trình duyệt: "Windows protected your PC" > More info > Run anyway. Máy bật Smart App Control phải bị chặn. Shortcut trong Start menu mở bản đã cài có bị cảnh báo lại không.
- [ ] **13b.** Double-click file setup hai lần liền (cả khi câu hỏi đang mở). Phải thấy: chỉ một setup chạy, một câu hỏi, cài xong không hỏng file.
- [ ] **13c.** Cập nhật khi dock và mini player đang chạy, lần lượt với Start with Windows bật, tắt, và tắt trong Task Manager. Phải thấy: không hỏi gì, dock mới chạy, lựa chọn được giữ, taskbar gốc không kẹt. Mini player không đóng được thì setup dừng và dock cũ vẫn chạy.
- [ ] **13d.** Gỡ từ Settings > Apps > Installed apps > Glassbar > Uninstall, khi dock và mini player đang chạy. Phải thấy: taskbar trở lại; mất shortcut, mục Installed apps, value Run, thư mục chương trình; giữ pin, thiết lập, đăng nhập của mini player. File nào không xóa được thì phải có thông báo.
- [ ] **13e.** Menu chuột phải của dock đã cài có **Mini player** và mở được app (mục 64 trở đi áp dụng cho bản đã cài).
- [ ] **13f.** Cài từ `$env:TEMP` bằng bản tự build (không có `LIQUID_BUNDLE`): `Copy-Item $new "$env:TEMP\glassbar-setup.exe"; & "$env:TEMP\glassbar-setup.exe"`. Chỉ cài dock, không có mini player.
- [ ] **14.** Mở và đóng từng panel: trượt lên từ dock, không nháy, không khung trống. Giả định cần kiểm: commit motion rồi mới hiện cửa sổ thì không mất khung đầu.
- [ ] **15.** Không còn vùng vô hình nào nhận click sau khi panel đóng: bấm cùng một nút thật nhanh năm lần (kết thúc ở trạng thái mở, không tàng hình, không kẹt); đóng panel rồi bấm vào chỗ nó vừa đứng (chương trình bên dưới nhận click sau tối đa khoảng 190 ms).
- [ ] **16.** Từ control center mở Settings, từ launcher hay menu mở một app, và bấm Sleep trong panel nguồn: panel biến mất ngay, cửa sổ mới (hoặc màn hình khi thức dậy) bấm được ở đúng chỗ panel vừa đứng.
- [ ] **17.** Đang mở panel thì một hộp thoại UAC hiện (ví dụ Run as administrator), chọn cả Yes và No: không kẹt panel, không còn vùng chặn click, dock vẫn chạy.
- [ ] **18.** Với một panel đang mở: khóa (Win+L) rồi mở khóa, sleep rồi wake, đổi độ phân giải, và Win+Ctrl+Shift+B (reset driver đồ họa). Phải thấy: panel đóng ngay, dock vẽ lại đúng, mở lại panel được, auto-hide không kẹt nửa chừng.
- [ ] **19.** Restart Explorer; cắm và rút màn hình thứ hai; đổi tỉ lệ và độ phân giải; xoay màn hình; sleep và wake; khóa và mở khóa. Taskbar gốc không ở lại trên màn hình nào.
- [ ] **20.** Đổi loa mặc định trong trang âm thanh của app và trong Settings của Windows; rút rồi cắm lại tai nghe hay loa USB khi trang đang mở; PC không còn thiết bị ra nào. Phải thấy: thanh âm lượng theo đúng thiết bị, không đứng UI. Restart service `Windows Audio` (PowerShell quyền admin: `Restart-Service Audiosrv -Force`): sau khi trang âm thanh hay thanh âm lượng được đọc, âm lượng điều chỉnh lại được trong khoảng 5 giây.

### (c) Panel, rồi dock và phần chung

- [ ] **21.** `config.toml` cũ có dòng `glass_panels = false` của lần chạy đầu: được hỏi một lần. Chọn No thì giữ `false` và không hỏi lại.
- [ ] **22.** Win+A và Win+N: mở, đóng, chuyển qua lại; auto-hide bật khi dock chưa hiện lần nào; Start không bật theo. Thử khi Task Manager quyền admin ở phía trước, khi xem video full screen, khi chơi game.
- [ ] **23.** Link Notifications trong lịch và nút chuông mở được danh sách thông báo của Windows.
- [ ] **24.** Từng panel, theme sáng và tối, trên cửa sổ hoặc wallpaper trắng và đen: góc, bóng, không có viền đôi hay ô xám; đọc được icon pin, mũi tên Notifications và ngày ngoài tháng. Lặp lại với high contrast và khi tắt transparency.
- [ ] **25.** Ở 100, 150 và 200 %: click trúng đúng hàng, slider, preview. Click ngay ngoài panel: panel đóng.
- [ ] **25a.** (chạy không có `--qa`) Mở panel và menu bằng chuột trên Notepad có hộp Find đang mở: Esc đóng panel hay menu, hộp Find vẫn mở; Esc lần nữa mới tới Notepad. Menu trên launcher: Esc đóng menu trước, launcher còn. Ctrl+Esc, Ctrl+Shift+Esc, Alt+Esc như cũ. Không mở gì thì Esc tới chương trình như thường, kể cả sau khi panel đóng bằng cách khác (click ngoài, khóa máy, đổi màn hình). Với cửa sổ quyền admin ở phía trước: Esc không đóng panel; thử xem click ngoài có đóng không.
- [ ] **26.** `glass.mode = "live"`: panel không hiện chính nó trong lớp kính, kể cả trong lúc đang mở hoặc đóng.
- [ ] **27.** Panel đầu tiên ngay sau khi mở app: có ảnh wallpaper (nếu chỉ thấy tint thì phải tự vẽ lại ngay sau đó). Log có `panel wallpaper read in N ms on wallpaper`, không có dòng nào `panel wallpaper read ... on main`; dải của dock ghi `dock wallpaper read in N ms on wallpaper`. Đo bộ nhớ khi panel mở, có wallpaper 4K nếu được (tính trước, chưa đo: khoảng 3 MB ở 100 %, 12 MB ở 200 % cho một vùng, tối đa gấp đôi).
- [ ] **28.** Đổi wallpaper, slideshow, hai màn hình khác wallpaper: panel trên màn hình nào dùng đúng wallpaper của màn hình đó.
- [ ] **29.** `glass_panels` tắt và bật (tắt: mạng, âm lượng, pin, đồng hồ, Win+A, Win+N về Windows; bật: panel của app); `taskbar_labels`; `own_launcher`.
- [ ] **30.** Live mode, desktop đứng yên: số frame không tăng, CPU gần 0.
- [ ] **31.** Dock, launcher, pop-up không xuất hiện trong chính lớp kính của mình.
- [ ] **32.** Mở, chuyển, thu nhỏ, đóng app; preview; menu đúng app khi danh sách thay đổi.
- [ ] **33.** Tray: click trái/phải, icon mới, icon ẩn, app chạy quyền admin.
- [ ] **34.** Phím: Win, Win+S, Win+E, Win+L, Win+1..9 kèm Shift/Ctrl/Alt, Win+T, Win+B, AltGr.
- [ ] **35.** Dock có mặt trong screenshot ở chế độ wallpaper và solid.
- [ ] **36.** Khóa máy một phút: CPU gần 0, live trở lại; sau đó thử một hộp thoại UAC.
- [ ] **37.** Cắm, rút, xoay, đổi độ phân giải, bật HDR; DPI khác nhau giữa các màn hình.
- [ ] **38.** Win+Ctrl+Shift+B, rồi disable/enable GPU trong Device Manager.
- [ ] **39.** Dùng pin, battery saver, high contrast, tắt transparency effects, Remote Desktop.
- [ ] **40.** Game full screen, video có bảo vệ, máy hai GPU, wallpaper 4K.
- [ ] **41.** Narrator đọc được nút; dùng được bằng bàn phím.
- [ ] **42.** Badge và progress từ app thật.
- [ ] **43.** Sửa `config.toml` khi app đang chạy, kể cả nội dung sai.
- [ ] **44.** Nút More khi quá nhiều app, Search, ngôn ngữ nhập (từ 2 layout), thông báo, show desktop; click sát mép dưới màn hình.
- [ ] **45.** Jump list (file gần đây) trong menu chuột phải; kéo đổi chỗ nút.
- [ ] **46.** `glass.mode = "live"`: đổi theme sáng, high contrast, kiểm chữ còn đọc được.
- [ ] **47.** Cửa sổ snap: mép dưới có bị vùng bóng của dock chiếm click không.
- [ ] **48.** `glass.mode` wallpaper và solid: bóng phía trên dock đúng, kính không lệch dọc so với wallpaper; di chuột và bấm trên dock không còn lag.
- [ ] **49.** `size` (compact, standard, touch) và `docked` đổi khi app đang chạy: dock đổi cỡ ngay, dải app bar đổi theo, cửa sổ phóng to không bị dock che hay hở; auto-hide vẫn trượt đúng.
- [ ] **50.** `theme`: đặt file trong `%APPDATA%\liquid-taskbar\themes\`, đổi `theme` khi app đang chạy; tên file không có hoặc nội dung sai thì hiện hộp báo lỗi và giữ theme cũ.
- [ ] **51.** `edge = "top"`: app bar giữ dải trên cùng, cửa sổ phóng to nằm dưới dock; auto-hide trượt lên khỏi màn hình và hiện lại khi trỏ vào mép trên; khi bật Always show the dock, dock vẫn hiện khi có cửa sổ phóng to và cửa sổ nằm ngoài dải app bar. Menu, preview, panel, launcher, nút nguồn mở xuống dưới và nằm trong màn hình. Kính docked có viền ở mép dưới.
- [ ] **52.** Đổi `edge` giữa `bottom` và `top` khi app đang chạy (cả auto-hide, nhiều màn hình, màn hình xếp dọc): không còn dải app bar cũ; `bottom` giống như trước.
- [ ] **53.** `windows_on = "same-monitor"` với hai màn hình: mỗi dock chỉ hiện cửa sổ trên màn hình của nó, pin hiện ở cả hai. Chuyển cửa sổ bằng cách kéo và bằng Win+Shift+mũi tên: nút sang dock kia ngay, thử cả khi auto-hide bật và tắt. Hover, menu, preview, kéo nút trên dock thứ hai đúng nút; Win+số và phím mũi tên theo dock của màn hình chính. Rút một màn hình: cửa sổ của nó về dock còn lại.
- [ ] **54.** `combine` (`always`, `when-full`, `never`) đổi khi app đang chạy: tiêu đề cửa sổ trên từng nút (với `taskbar_labels`), badge, nháy, thu nhỏ và "Close window" chỉ của cửa sổ đó; `when-full` gộp lại khi hết chỗ và tách ra khi có chỗ, kể cả khi số icon tray đổi; kéo một app có nhiều nút không nhảy qua lại.
- [ ] **54a.** (polish) Ở 100, 125 và 200 %: nhìn icon trên dock và trong panel, icon app, chữ đồng hồ. Phải thấy: nét icon đều và không dày lên theo scale, icon app không nhòe, không có chữ quá nhỏ, giờ đậm hơn ngày. Máy có pin, `size = "compact"`, cả khi đang sạc: mức pin không dính viền, phích sạc đọc được. Đồng hồ 12 giờ đổi phút và giờ: các icon bên cạnh không xê dịch.
- [ ] **54b.** (polish, `wood_frame = true`) Rê chuột, chuyển app, để một app nháy. Phải thấy: nút đang chọn, đang rê và cần chú ý là ô lõm góc bậc; dấu đang chạy nhỏ, dấu đang chọn hoặc cần chú ý dài. `wood_frame = false`: nút như cũ.
- [ ] **54c.** (polish, đóng trang Decor) Bấm mèo và đèn lồng trên kệ, bấm lại; bấm giữ rồi kéo đi mới nhả; bấm rồi Quit và chạy lại. Phải thấy: mỗi cú bấm đổi dạng, bấm lại trở về; kéo đi thì không đổi gì; chạy lại thì về theo giờ. Narrator đọc hai món là nút.
- [ ] **54d.** (polish, dock ở đáy) Phóng to một cửa sổ rồi khôi phục; mở video full screen rồi thoát; thử lại khi tắt Animation effects. Phải thấy: phóng to thì vườn mờ dần, khôi phục thì hiện dần; full screen thì vườn mất ngay, không mờ trên video; tắt animation thì ẩn và hiện ngay. Không để lại vườn mờ nửa chừng.
- [ ] **54e.** (polish) Bấm mèo, sleep trước một mốc đổi buổi (5, 8, 17, 19 giờ) rồi wake sau mốc. Phải thấy: khung gỗ, vườn và kệ theo buổi mới, cú bấm đã hết, log có `decor <buổi> <mùa>`.
- [ ] **54f.** (polish) Hai màn hình, một cái xoay dọc: rê chuột, lăn loa, phóng to cửa sổ trên từng màn hình; thử cả `[glass] mode = "live"` với `wood_frame = false`. Phải thấy: chỉ dock đang rê sáng nút; tooltip ở đúng dock; chỉ vườn của màn hình có cửa sổ phóng to mờ đi; dock trên màn hình xoay có kính từ wallpaper khi chưa có hình live, không chỉ tint.
- [ ] **54g.** (polish, `wood_frame = false`) Đổi wallpaper, rồi đổi Windows sáng và tối, với panel đang mở và đang đóng. Phải thấy: đổi wallpaper thì kính cũ giữ đến khi có ảnh mới, không chớp; đổi sáng tối thì tint và màu chữ đổi cùng lúc, chữ đọc được. Log có `dock wallpaper read in N ms on wallpaper`.
- [ ] **54h.** (polish) Trang mạng, Wi-Fi thật: bấm một mạng đã lưu hoặc mạng mở; rồi một mạng đã lưu sai mật khẩu hay ngoài tầm. Phải thấy: dòng ghi "Connecting…" ngay rồi nối được; mạng hỏng ghi "Could not connect" sau khoảng 10 giây, bấm lần nữa mở trang Wi-Fi của Windows. Đang "Connecting…" mà đóng rồi mở lại trang thì vẫn còn; dòng đã hỏng thì mất.
- [ ] **54i.** (polish) Tắt tiếng một app đang phát (trong mixer), lăn xuống trên "đang phát" và trên slider của nó; rồi lăn lên. Phải thấy: lăn xuống vẫn tắt tiếng (tooltip trên "đang phát" ghi "Muted"); lăn lên thì có tiếng lại. Làm thêm với app có nhiều phiên âm thanh mà chỉ một phiên đang tắt: lăn xuống không bật phiên đó.
- [ ] **54j.** (polish) Xem dock ở ba buổi sáng/ngày, 17-18 giờ và đêm, với `wood_frame = true` rồi `false`. Phải thấy: khung gỗ, giấy và chữ đổi màu theo buổi, chữ và nút đang chọn vẫn đọc được, icon tray vẫn thấy; vườn có dải cỏ (trừ mùa đông) và tắt khung thì cỏ đi theo hai đầu tròn; ban đêm mèo thức và đèn tắt không ngả xanh xám.

### (d) Độ mượt, thử bằng tay

Chạy `& $new --log`.

- [ ] **55.** Dock ở đáy và ở đỉnh (`edge = "top"`): panel và menu đến từ phía dock (đỉnh thì đi xuống). Menu không gắn dock (launcher, nguồn) chỉ mờ dần. Nhãn tên và preview không chuyển động.
- [ ] **56.** Bấm một ô ngay khi panel vừa hiện: ô đó nhận click.
- [ ] **57.** Chuyển giữa các trang (mạng, âm thanh, control center): không trượt vào lần thứ hai, không nhảy.
- [ ] **58.** Kéo thanh âm lượng và âm lượng của một app: núm ở dưới con trỏ, âm thanh theo kịp, không giật. Đổi âm lượng bằng phím hay app khác khi panel mở: panel tự cập nhật.
- [ ] **59.** Tắt Settings > Accessibility > Visual effects > Animation effects: panel, dock và progress bar "busy" không chuyển động (dock nhảy tới đích). Bật lại thì chuyển động trở lại. Giả định cần kiểm: công tắc này đúng là thứ app đọc.
- [ ] **60.** High contrast và Remote Desktop: panel dùng được; qua Remote Desktop không có chuyển động.
- [ ] **61.** Auto-hide: cho dock trượt ra vào mười lần (đều, không đứng giữa chừng); bật tắt thiết lập mười lần: không khựng, log không có `wallpaper read` mới mỗi lần. Hai màn hình khác tần số quét nếu có. Log không lặp `slide ended by its timer`.
- [ ] **62.** Đang mở panel thì một chương trình full screen che màn hình, hoặc dùng công cụ chụp màn hình: panel biến mất ngay, không mờ dần trong ảnh.
- [ ] **63.** Dùng bình thường vài phút (mở panel, âm thanh, đổi app), rồi chạy mục 75. Dòng `perf stall` từ 50 ms trở lên trong log là thứ cần ghi lại.
- [ ] **63a.** (polish) Rê nhanh dọc dock, kéo thanh âm lượng, đổi cửa sổ bằng Alt+Tab và bằng click. Phải thấy: nút sáng theo kịp con trỏ, núm không giật, dấu cửa sổ đang chọn đổi ngay, không trễ thấy được.
- [ ] **63b.** (polish) Touchpad, cuộn hai ngón thật chậm rồi nhanh trên loa, trên "đang phát", trên slider trong panel và trong menu overflow. Phải thấy: âm lượng tăng giảm từng 2, cuộn chậm vẫn cộng dồn, không nhảy vọt; tooltip hiện mức mới; danh sách vẫn cuộn.

### (e) Mini player

Trên playlist YouTube Music thật, đã đăng nhập. `liquid-mini.exe` nằm cạnh `glassbar.exe` trong thư mục build.

- [ ] **64.** Menu chuột phải của dock có **Mini player** và mở được app. Đăng nhập Google, menu ở tray, vị trí cửa sổ khi dock đang chạy và ở scale trên 100 %.
- [ ] **65.** Đóng cửa sổ khi đang phát: nhạc không ngắt. Để ít nhất 30 phút, qua vài lần đổi bài.
- [ ] **66.** Khi đang ẩn: play/pause và next bằng phím media, flyout media của Windows và nút trên dock. Tên bài và ảnh theo đúng bài.
- [ ] **67.** Tạm dừng khi ẩn, chờ 10 phút, bấm phím play: phát tiếp.
- [ ] **68.** Hiện lại bằng click tray, menu tray, "Mini player" của dock và khởi động lần hai: không trắng, cuộn bình thường, không chậm kéo dài.
- [ ] **69.** Thu nhỏ rồi khôi phục từ taskbar và từ dock; thu nhỏ, đóng, rồi hiện.
- [ ] **70.** Khởi động lại app: vẫn đăng nhập. Phát một bài cần DRM nếu tài khoản có.
- [ ] **71.** Một app WebView2 khác mở cùng lúc không bị ảnh hưởng, kể cả khi script đo đang chạy.

### (f) Script

Chạy ở PowerShell tại thư mục repo, ngồi tại máy đã mở khóa, không đụng chuột phím khi script chạy. Thời lượng là ước tính, chưa đo. Thoát dock đang chạy trước, trừ `desktop.ps1`. Ảnh và kết quả ghi vào `shots\`.

- [ ] **72.** `powershell -NoProfile -ExecutionPolicy Bypass -File qa\qa.ps1` (tự build release vào `%LOCALAPPDATA%\glassbar-build\target`; `-NoBuild` để bỏ build). Cần: desktop đang được dùng (nếu không, các mục focus bị SKIP). Vài phút. Không đụng dock đã cài; không chạy nếu chính exe được thử hoặc một lượt QA khác đang mở (exit 2). Phải thấy: exit 0 (F3 đã biết là vượt giới hạn, phần 7), ảnh trong `shots\` đúng.
- [ ] **73.** `powershell -NoProfile -ExecutionPolicy Bypass -File qa\media.ps1 -NoBuild` (sau `qa.ps1`; chạy lại toàn bộ QA trên một nền vẽ sẵn). Vài phút. Ghi đè `docs\screenshots\*.jpg`: xem rồi `git checkout -- docs/screenshots` nếu không định giữ. Phải thấy: ảnh pop-up tách nền đúng.
- [ ] **74.** `powershell -NoProfile -ExecutionPolicy Bypass -File qa\smooth.ps1 -After $new -Before $old`. Cần hai bản build ở (a). Khoảng 45 giây mỗi exe. Chỉ chạy `--qa`, không đụng dock đang chạy; dừng nếu đang có lượt QA khác. Phải thấy: bảng before/after, cột sau PASS (F3 không cao hơn before), exit 0. Ghi bảng lại.
- [ ] **75.** `powershell -NoProfile -ExecutionPolicy Bypass -File qa\smooth.ps1 -Log $env:TEMP\glassbar.log` trên log của một phiên `--log` dùng thật (mục đo phần `slide` và `drag` mà QA không có). Vài giây. Chỉ đọc file. Thêm `-Hz <n>` nếu script đoán sai tần số quét. Phải thấy: `slide` và `drag` PASS, không có lần đọc wallpaper panel nào trên UI thread.
- [ ] **76.** `powershell -NoProfile -ExecutionPolicy Bypass -File qa\desktop.ps1`. Cần **bản đã cài** từ build này (mục cài đặt ở (b)) và desktop đã mở khóa. Khoảng 2 phút (riêng K15 chờ dock sống đủ 63 giây). **Đụng dock đang chạy**: gửi phím thật, mở Explorer, làm crash, giết và Quit dock, rồi mở lại. Không chạy nếu dock đang chạy không phải `-Exe`. Chạy với từng giá trị của `own_launcher` và `glass_panels`. Phải thấy: exit 0, gồm K18 đến K20; chưa chạy lần nào nên xem kỹ kết quả đầu.
- [ ] **77.** `liquid-mini`, bộ nhớ khi ẩn. Cần PowerShell 64-bit, Windows 10/11 22H2 bản tháng 9/2023 trở lên, không có `liquid-mini --qa` khác. Khoảng 16 phút mỗi bản (3 vòng, 5 trạng thái, 60 giây). Không đụng dock. Chạy bản trước rồi bản sau, chép `shots\mini-memory.txt` ra giữa hai lần:
  ```powershell
  powershell -NoProfile -ExecutionPolicy Bypass -File qa\mini-memory.ps1 -Baseline -Exe "$env:LOCALAPPDATA\glassbar-build\before\release\liquid-mini.exe"
  powershell -NoProfile -ExecutionPolicy Bypass -File qa\mini-memory.ps1
  ```
  Phải thấy: exit 0, M1 đến M5 PASS ở bản sau. Số bộ nhớ chỉ được báo, không chấm.
- [ ] **78.** `powershell -NoProfile -ExecutionPolicy Bypass -File qa\mini-memory.ps1 -ProcessId <pid của liquid-mini.exe đang phát YouTube Music thật>`: chỉ đọc, bạn tự hiện, ẩn, thu nhỏ rồi bấm Enter. Làm cho cả hai bản, cùng playlist, 3 vòng, máy rảnh. Chỉ coi là tiết kiệm nếu private working set khi ẩn thấp hơn ở mọi vòng và hơn độ dao động; commit không giảm thì ghi "chuyển ra khỏi RAM", không ghi "giải phóng". Không thấy tiết kiệm rõ thì bỏ thay đổi này.

## 9. Quyết định thiết kế

**Meniscus**: kính trong ở viền, đục dần ở lõi để chữ dễ đọc. Giá trị gốc ở `look/src/default.toml`:

| Nhóm | Giá trị |
| --- | --- |
| Dock (cao / nút / icon) | standard 48/40/24, compact 36/32/16, touch 56/48/28 DIP |
| Lề, khoảng cách | lề nổi 6, giữa nút 4, giữa vùng 12 |
| Bo góc | dock 16 (docked: 0), nút 12, flyout 16, thumbnail 8 |
| Kính (biến thể B) | blur lõi 7, blur viền 0,5, dải khúc xạ 16, chiết suất 1,9, lệch tối đa 32 |
| Viền sáng | rộng 1,5; cạnh đối 0,75 |
| Tint | mép 0,03, lõi 0,68, đạt đủ sau 5 DIP (panel: 14, tối đa 16); theme không được dưới 0,68 |
| Bóng | lệch 4, blur 16 |
| Motion | hover 83 ms, nhấn 83/167, lens 250, flyout 250/167 (pop-up dùng), sắp xếp 167, auto-hide 250/167 (chưa dùng: dock trượt 150 ms) |

Bản mẫu ở `docs/prototype/` có bộ giá trị khởi đầu khác; khi khác nhau, `default.toml` là chuẩn.

**Chế độ dự phòng** (`look/src/mode.rs`, `choose`), điều kiện chỉ hạ mức, không bao giờ nâng:

- `live` → `solid`: high contrast, không có GPU, tắt transparency, battery saver.
- `live` → `wallpaper`: Remote Desktop, mất capture. Khi dùng pin: theo `glass.on_battery`, mặc định `wallpaper`.

**Giao cho Windows**: Start và Search (trừ khi bật `own_launcher`), đổi ngôn ngữ nhập (Win+Space); Quick Settings (Win+A) và lịch (Win+N) chỉ khi `glass_panels = false`. Mặc định (`true`) app nhận Win+A và Win+N để mở control center và lịch của mình, trừ khi cửa sổ quyền admin ở phía trước; danh sách thông báo vẫn là của Windows (link trong lịch, nút chuông). Overlay âm lượng và độ sáng, toast, Win+K, Win+P, Win+V cũng của Windows. Lý do: giữ đúng hành vi gốc và ít code hơn. Glassbar ghi nhận các flyout này trông sai khi taskbar bị giấu, nên cần xem lại trên máy thật.

**Không thể khớp hoàn toàn với bản gốc**:

- Tray, badge và progress dựa trên message không có tài liệu; Windows Update có thể làm hỏng.
- Keyboard hook không nhận phím khi cửa sổ quyền admin đang ở phía trước.
- Jump list chỉ có file gần đây, không có tác vụ riêng của app.
- Khi live capture bật, dock không có trong screenshot và bản ghi màn hình.
- Live capture không chạy qua Remote Desktop, trên màn hình khóa và hộp thoại UAC.

## 10. Licence

- Dự án dùng MIT. Giữ cả hai dòng copyright trong `LICENSE`.
- **Không chép code từ dự án GPL/AGPL**, kể cả chép rồi sửa hoặc dịch sang Rust: TranslucentTB, RoundedTB, explorer.rs, Seelen UI, Zebar, Windhawk. Dự án khác thì kiểm tra licence trước.
- Có licence tương thích và có chép code: ghi vào `THIRD-PARTY-NOTICES.md` ngay trong commit đó.
- Giữ `taskband/LICENSE-lumbak`.
- Licence text đầy đủ đi kèm file phát hành: `licenses/` và `THIRD-PARTY-NOTICES.md` (phần 2).
