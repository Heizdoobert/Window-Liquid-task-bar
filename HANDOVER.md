# Bàn giao liquid-taskbar

Tài liệu này dành cho người (hoặc coding agent) tiếp tục dự án trên máy Windows mà chưa biết gì về nó.

**Điều quan trọng nhất: phiên bản này chưa từng chạy trên Windows 11 thật.** Toàn bộ code được viết trên Linux và cross-build sang Windows. Phần lớn mô tả hành vi dưới đây đến từ việc đọc code và báo cáo của các agent đã viết từng phần.

**`main` đã có `lt/taskband` (gồm `lt/core`) qua PR #1. Branch `integrate` thêm `lt/shell` và phần 6A.** Các branch `lt/*` còn lại chưa merge; làm tiếp trên `integrate` theo thứ tự ở phần 2. Phần an toàn mới (guard, phím khẩn cấp) chỉ có trên `integrate`, nên đừng chạy thật bản `main`.

## 1. Mục tiêu

Thay hoàn toàn taskbar của Windows 11 cho việc dùng hằng ngày: đủ chức năng như bản gốc, giao diện "liquid glass" lấy hình trực tiếp từ những gì nằm phía sau. `explorer.exe` vẫn chạy, không inject. Dự án fork từ [Glassbar](https://github.com/AGregDev/glassbar) 1.0.0 (MIT), commit gốc `b48ae25`. Tên exe, thư mục cài đặt và chữ trong menu vẫn là "Glassbar"; chưa đổi tên.

## 2. Trạng thái hiện tại

- Đã merge: `lt/taskband` (gồm `lt/core`) vào `main` qua PR #1; `lt/shell` vào `integrate` (`42667ce`).
- Wiring ở phần 6: xong 6A phía code (A3 và A4 phải kiểm lại khi merge `lt/config`). Chưa mục nào được chạy trên Windows.
- Bản tích hợp (`integrate`), chạy trên Linux: release build, clippy (0 warning) và build test cho `x86_64-pc-windows-gnu` đều đạt; `cargo test --locked --workspace`: 42 passed, 0 failed (36 của `glassbar`, 6 của `taskband`). Test phía Windows chỉ mới biên dịch, chưa chạy.
- `lt/taskband` tách từ `lt/core`, nên đã chứa toàn bộ `lt/core`. Nó thêm crate `taskband/` (badge và progress, chưa nối vào app) và bản sửa để app chỉ tự khởi động khi người dùng bật.

**Agent đọc file này:** làm theo [AGENTS.md](AGENTS.md) (cách bắt đầu, luật an toàn, việc phải làm sau mỗi bước). Sau mỗi bước, cập nhật lại phần 2 và phần 6 của file này trong cùng commit.

Thứ tự merge đề xuất, build và test sau mỗi bước. Các conflict ghi dưới đây lấy từ việc merge thử từng branch riêng vào `lt/taskband`; khi merge lần lượt có thể có thêm:

1. `lt/taskband`: nền cho các phần còn lại (gồm cả `lt/core`). Xong, PR #1.
2. `lt/shell` và phần 6A: xong trên `integrate`. Còn phải thử kill, crash, sign-out và uninstall trên Windows.
3. `lt/config`, rồi `lt/tasks`: `lt/config` conflict ở `main.rs`, `store.rs` (bỏ `launchAtLogin`) và `Cargo.lock`; `lt/tasks` conflict ở `main.rs`. `lt/config` đổi thư mục dữ liệu, nên phải mang theo `taskbar.txt` đang có.
4. `lt/render`: conflict ở `Cargo.toml` (giữ cả `look` và `taskband` trong `members`) và `Cargo.lock`. Để `wallpaper` làm glass mode mặc định cho tới khi sửa xong C5 đến C8.
5. `lt/dock`: conflict ở `main.rs`, nhưng cần nối nhiều nhất (phần 6B).

Mỗi phần nằm trên một branch riêng, đều tách từ `b48ae25`, trừ `lt/taskband`:

| Branch | HEAD | Nội dung | Merge? |
| --- | --- | --- | --- |
| `lt/core` | `1dc0abc` | Tách `main.rs` thành library (`lib.rs`, `host.rs`), chia `ui.rs`, sửa crash, icon và manifest, đổi DPI | `main`, qua `lt/taskband` |
| `lt/config` | `cdef7f0` | `config.toml`, pins, trạng thái mạng/âm lượng theo thông báo, ngôn ngữ nhập | Chưa |
| `lt/tasks` | `010c094` | Nhóm cửa sổ với ID ổn định, tray trên thread riêng, jump list (file gần đây) | Chưa |
| `lt/shell` | `e680091` | Giấu/trả taskbar gốc, guard, phím nóng, cài/gỡ | `integrate`, `42667ce` |
| `lt/render` | `a24485d` | Kính Meniscus, crate `look/`, live capture, khôi phục khi mất GPU | Chưa |
| `lt/dock` | `150c5c3` | Layout, overflow, UI Automation, gom màu vào `view::paint` | Chưa |
| `lt/taskband` | `350c1ab` | `lt/core`, crate `taskband/`, autostart mặc định tắt | `main`, PR #1 |

Có sẵn trên `main`: `tools/harness/` (công cụ test) và `docs/prototype/` (bản mẫu giao diện chạy trong trình duyệt).

Test chạy trên Linux cho từng phần trước khi merge:

| Phần | Kết quả |
| --- | --- |
| `lt/core`, `cargo test` | 15 passed |
| `look/` (`lt/render`), `cargo test -p liquid-look` | 22 passed |
| `taskband/`, `cargo test` | 6 passed (round-trip test không làm gì trên Linux) |
| `lt/dock`, test layout | 10 passed (theo báo cáo của agent) |
| Cả sáu branch, release build bằng `cargo zigbuild` cho `x86_64-pc-windows-gnu` | Đều build xong. Chỉ `lt/core` có icon và manifest; các branch khác còn `build.rs` cũ nên chỉ có warning |

### Kết quả trên Wine 10

Đã chạy:

- Self-test của harness: 2 lần, đều exit 0.
- Test của **Glassbar gốc** (chưa sửa): 34 passed, 0 failed, 2 ignored.
- App **Glassbar gốc** cạnh `fake-shell`: ở giây thứ 5 app còn chạy, cả hai taskbar giả đã bị giấu nhưng app không có cửa sổ dock nào. Đến giây 20 app đã thoát và cả hai taskbar giả hiện lại. Không có log, chưa rõ nguyên nhân.

Chưa chạy: test phía Win32 của `lt/tasks`, `lt/config`, `lt/render`, `lt/shell`; app đã tích hợp; kịch bản `app` trong `run.sh` (mới là chỗ trống, exit 77); `box.sh`.

Wine không kiểm được: tray (`Shell_NotifyIcon` dùng layout riêng), shell hook, `TaskbarButtonCreated`, trạng thái app bar.

## 3. Kiến trúc

Một file exe, nhiều chế độ: dock, `--guard <pid>`, `--recover`, `--restore`, `--uninstall [--quiet]`, `--signin`, `--scan <cache>`, `--qa`, `--standin <name>`. Tên file có chữ "setup" thì tự cài đặt khi chạy. `--log` ghi vào `%TEMP%\glassbar.log`.

Luồng chính: UI thread giữ `App` và message loop. Các thread phụ (keyboard hook, tray, icon, media, status, screen capture) chỉ `post` message về UI thread. Chỉ vẽ khi có thay đổi (`dirty`, `WM_DRAW`).

| Module (`app/src/`) | Việc | Từ branch |
| --- | --- | --- |
| `main.rs`, `lib.rs` | Khởi động; danh sách module: thuần logic trước, `#[cfg(windows)]` sau | core |
| `host.rs` | Cửa sổ, `wndproc`, `handle`, timer, app bar, các chế độ chạy | core |
| `logic.rs` | Quyết định không dính Win32 | core |
| `messages.rs` | Mọi message ID tính từ `WM_APP`, có test không trùng | integrate |
| `ui.rs`, `ui/dock.rs`, `ui/popup.rs`, `ui/launcher.rs` | `App`, nút, preview, menu, launcher | core |
| `config.rs`, `store.rs`, `pins.rs` | Đọc/ghi `config.toml`, import `glassbar.json` một lần | config |
| `status.rs`, `controls.rs` | Mạng, âm lượng, pin, đồng hồ, ngôn ngữ nhập; Wi-Fi, độ sáng | config |
| `tasks.rs`, `taskgroup.rs` | Danh sách cửa sổ; nhóm và `ButtonId` | tasks |
| `tray.rs`, `traydata.rs` | Nhận `Shell_NotifyIcon`, chuyển tiếp cho Explorer; parser | tasks |
| `jumplist.rs` | File gần đây của app, đọc ngoài UI thread | tasks |
| `taskbar.rs`, `rescue.rs` | Giấu và trả taskbar; luật an toàn có test | shell |
| `winkey.rs`, `keys.rs`, `startwatch.rs` | Keyboard hook; luật phím có test; theo dõi Start | shell |
| `install.rs` | Cài, gỡ, Run key | shell |
| `gfx.rs`, `glass.rs`, `liquid.rs` | Direct2D/DirectComposition, capture, trạng thái hệ thống, ghép kính | render |
| `view.rs`, `panels.rs`, `layout.rs`, `uia.rs` | Vẽ; vị trí và phím; UI Automation | dock |
| `search.rs`, `apps.rs`, `media.rs`, `mixer.rs`, `pad.rs`, `platform.rs`, `startmenu.rs` | Kế thừa từ Glassbar, sửa ít | |

Crate khác: `look/` (theme, bản đồ khúc xạ, chọn glass mode, motion; không có `unsafe`, không Win32), `taskband/` (nhận message của `ITaskbarList3`), `tools/harness/` (workspace riêng).

Dữ liệu trên máy người dùng:

- `%APPDATA%\liquid-taskbar\` (từ `lt/config`; trước đó là `%APPDATA%\glassbar\`): `config.toml`, `state.json`, và `taskbar.txt` chứa thiết lập auto-hide gốc khi taskbar đang bị giấu.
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
| GNU, cross-build từ Linux bằng `cargo-zigbuild` | Đã chứng minh với từng phần và với `integrate` (phần 2) |
| GNU, ngay trên Windows | Chưa thử. Glassbar gốc dùng cách này |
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

- Trên Windows, `cargo test` chạy thêm nhiều test mà Linux bỏ qua. Lần chạy đầu có thể lộ lỗi mới.
- App hoặc guard còn chạy sẽ khóa `glassbar.exe`, khiến link thất bại. Thoát app trước khi build lại.
- Khi taskbar đang ẩn, value RunOnce trỏ tới đúng file exe đang chạy. Sau khi mất điện hoặc bị kill, đừng xóa hay chuyển file đó (kể cả `cargo clean`) trước khi taskbar trở lại.
- `qa\*.ps1` kế thừa từ Glassbar, còn đọc `glassbar.json` và kiểm tra sign-in task đã bỏ. Phải sửa trước khi tin kết quả.
- `QA.md`, `PRODUCT.md`, `CLAUDE.md`, `docs/screenshots/` và `docs/demo.webp`, nếu còn trong repo, là của Glassbar gốc. Số liệu và ảnh trong đó không áp dụng cho phiên bản này.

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

1. **Ctrl+Alt+Shift+R** (Alt trái): trả taskbar và thoát app, kể cả khi UI thread bị treo. Chỉ có khi `lt/shell` đã merge.
2. **Quit Glassbar** trong menu chuột phải của dock.
3. **End task** tiến trình Glassbar trong Task Manager (Ctrl+Shift+Esc). Guard, một tiến trình Glassbar thứ hai, sẽ trả taskbar. `taskkill /IM glassbar.exe` giết cả guard, khi đó cần bước 4.
4. **`--restore`** từ Task Manager > Run new task, hoặc PowerShell, bằng đúng tài khoản đó:
   - Bản đã cài: `"%LOCALAPPDATA%\Programs\Glassbar\Glassbar.exe" --restore` (PowerShell: `& "$env:LOCALAPPDATA\Programs\Glassbar\Glassbar.exe" --restore`)
   - Bản tự build: `.\target\release\glassbar.exe --restore`, tại thư mục repo. Với `--target` hoặc `CARGO_TARGET_DIR` thì đường dẫn khác.
   - Lệnh không in gì. Nếu thành công, `%APPDATA%\liquid-taskbar\taskbar.txt` biến mất.
5. **Khởi động lại Explorer**: Task Manager > Windows Explorer > Restart. Thoát app trước, nếu không app sẽ giấu taskbar lại. Cách này không xóa auto-hide.
6. **Đăng nhập lại**: value RunOnce chạy `--recover` một lần, trả taskbar nếu Glassbar không chạy.
7. **Tắt auto-hide**: Settings (Win+I) > Personalization > Taskbar > Taskbar behaviors > bỏ chọn "Automatically hide the taskbar".

## 6. Việc còn lại, theo thứ tự

Khi xong mục nào, ghi "xong" ngay tại mục đó, kèm commit. Tên hàm lấy từ các branch; sau khi merge, vị trí có thể thay đổi.

### A. An toàn, làm trước lần chạy thật đầu tiên

Xong phía code, chưa mục nào được chạy trên Windows.

- **A1. Chỉ một guard.** Xong (`84c87a5`). Chỉ `taskbar::hide` (qua `start_guard`) khởi động guard; `host.rs` không còn `GUARD` riêng. Guard phụ chỉ có khi nhấn phím khẩn cấp hoặc khi `taskbar::restore` chưa trả xong; mutex giữ cho hai guard không chạy đè nhau.
- **A2. Sign-out.** Xong (`84c87a5`). `host.rs` `wndproc` xử lý `WM_ENDSESSION` và `WM_CLOSE` của cửa sổ chính trước `handle`, không cần `App`, và gọi `taskbar::end_session` với `store::data_dir()`. Trước đó, `WM_CLOSE` đến lúc `App` đang bận làm cửa sổ chính bị hủy mà app vẫn chạy, taskbar vẫn ẩn.
  Từ `d171b27`: khi `wParam` là TRUE, app luôn trả taskbar rồi thoát, kể cả khi autostart bật: app khác vẫn có thể chặn việc tắt máy sau đó, và phiên làm việc tiếp tục mà không có app lẫn guard. Đường "giữ taskbar ẩn khi đăng xuất" (`KEEP_TASKBAR`, `stop_guard`) đã bỏ. Đổi lại, taskbar gốc có thể chớp lên khi đăng nhập.
- **A3. Một thư mục dữ liệu.** Đã đúng sau khi merge: app, guard, `--restore`, uninstall, phím khẩn cấp và sign-out đều dùng `store::data_dir()`. Khi merge `lt/config` (đổi thư mục), kiểm lại và mang theo `taskbar.txt`.
- **A4. Autostart.** Xong sau `lt/taskband` và `42667ce`: nguồn duy nhất là `install::autostart()` (Run key), mặc định tắt; không còn `launchAtLogin` trong `app/`. Khi merge `lt/config`: bỏ hoặc nối khóa `start_with_windows`.
- **A5. Trùng message ID.** Xong (`777ba41`). Mọi ID ở `messages.rs`, kèm test. Đã giữ chỗ: `WM_BEHIND` +2, `WM_CONFIG` +34, `WM_STATUS` +35, `WM_JUMPLIST` +36, `WM_TASKBAND` +37, `WM_UIA` +44. Khi merge, xóa hằng của branch và dùng `crate::messages`. Không dùng +60 đến +71: đó là message QA, bị bỏ qua khi chạy thật.
- **A6. Lỗi khi gỡ.** Xong (`777ba41`): `--uninstall` hiện nội dung `Failure::Error(e)`, trừ khi có `--quiet`.
- **A7. Mất điện, bugcheck, app và guard cùng bị giết.** Xong (`1cab159`). Ngay trước khi giấu taskbar, `rescue::hide` ghi value `Glassbar` vào `HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce`, chạy exe hiện tại với `--recover`; `rescue::restore` xóa value khi đã thấy taskbar trở lại, uninstall cũng xóa. QA không ghi.
  - `--recover` (`taskbar::recover`): không có `taskbar.txt` thì thoát. Có thì chờ taskbar của Explorer tối đa 120 giây rồi dùng lại vòng lặp của guard; vòng này không làm gì nếu Glassbar đang chạy.
  - Windows xóa value trước khi chạy lệnh, nên mỗi lần giấu phải ghi lại. Nếu Glassbar tự khởi động đã giấu taskbar trước, `--recover` chờ 30 giây rồi ghi lại value.
  - Ghi value lỗi (hoặc lệnh dài từ 260 ký tự) chỉ được ghi vào log, app vẫn chạy. Không đường khôi phục nào khác dựa vào value này.

### B. Nối `lt/dock`

Khi chưa nối, app bị tràn khỏi dock không mở được (nút More không làm gì), và chưa có Search, ngôn ngữ nhập, thông báo, show desktop. Sẽ có conflict với việc chia `ui.rs` (core) và `ButtonId` (tasks).

- **B1.** `ui/dock.rs`: thêm `Spot::{Search, More, Input, Notifications, ShowDesktop}`; ánh xạ trong `view::spot_of`; xử lý trong `click` và `hover_popup` (`ui/popup.rs`).
- **B2.** More: `view::more_menu(app, bar)` → `show_menu` với `MenuOn::More(picks)` mới. Trong `run_command`, `picks[c - view::PICK]` cho biết cửa sổ, app hoặc vị trí.
- **B3.** `host.rs` `draw_all`, `make_bars`, `reserve`, `WM_APPBAR` và `ui/dock.rs` `move_bar`: thay `size::BAR_H/GAP` bằng `layout::frame(..)`, chừa khoảng 20 DIP cho bóng.
- **B4.** Click sát mép màn hình: thêm cửa sổ input cỡ `frame.window` dưới dock, chuyển chuột sang `bar_message` theo tọa độ dock.
- **B5.** `host.rs` `wndproc`, trước `handle`: `WM_GETOBJECT` → `uia::get_object`; `WM_DESTROY` → `uia::gone`.
- **B6.** `uia::WM_UIA` (`INVOKE`, `FOCUS`): tìm bằng `view::target_by_id` hoặc `view::popup_spot_by_id`, rồi click hoặc focus.
- **B7.** `popup_message`: `WM_MOUSEWHEEL` → `view::scroll_popup`.
- **B8.** Win+T, Win+B: xử lý `winkey::WM_DOCKFOCUS` bằng `layout::next_app`, `layout::first_of_tray`, `layout::key`; lưu focus ở `app.pad`. `WM_WINNUM`: dùng `keys::NumberKey::decode`.
- **B9.** Khi `glassPanels` tắt (mặc định): mạng/âm lượng/pin gửi Win+A, đồng hồ gửi Win+N; đặt `DOCK_SETTINGS` theo nút Clock. **Lưu ý:** `glassPanels` và `taskbarLabels` không có trong `config.rs`, và `config.rs` từ chối khóa lạ. Phải thêm hai khóa này thì mới bật được.
- **B10.** Thumbnail: giữ `Popup.thumbs` theo dạng của `lt/dock` (cặp hwnd và thumbnail, 0 là thất bại); mọi thay đổi đi qua `place_thumbnails` trong `view.rs`, `ui/popup.rs` không tự đăng ký.
- **B11.** Vẽ lại dock khi ngôn ngữ nhập đổi.
- **B12.** Dọn: `view::item_state` (badge và progress còn là stub), `view::metrics` (luôn standard, floating), `step_magnify`, các hằng `size::*` không dùng; kéo thả dùng định danh thay cho index.

### C. Nối `lt/render` và sửa lỗi review

Review độc lập chỉ đọc code. Các mục C5 đến C16 đều còn mở lúc viết. Chưa mục nào được sửa.

- **C1.** `host.rs`: bỏ `T_BEHIND` (66 ms). Gọi `poll_behind` khi có `gfx::WM_BEHIND` và ở đầu `draw_all`; bỏ qua dock bị ẩn hoặc bị che.
- **C2.** Khi khởi động và khi thiết lập, màu, nguồn điện, session hoặc config đổi: `glass::system()`, điền `no_gpu`, `capture_lost`, rồi `liquid::restyle(..)`. Nếu trả về true: xóa behind, backdrop, maps của mọi dock, `drop_raw` các khóa `bend:` và `light:`, rồi vẽ lại.
- **C3.** Mất GPU: khi `begin` hoặc `end` lỗi và `gfx.lost()`, bỏ mọi surface và behind, gọi `gfx.rebuild()`, thử lại mỗi giây.
- **C4.** `view.rs`: thay `view::paint` bằng `liquid::style()`; bỏ `TINT`, `step_weight`, `Look`, `Warp`; sau đó bỏ `sys.dark = true` trong `liquid::style()`. Trước đó, đừng bật theme sáng (chữ trắng trên kính sáng). `GlassMode` có hai bản, ở `config.rs` và `look/src/mode.rs`: giữ một.

Mức cao:

- **C5.** `gfx.rs` `behind_open`: danh sách màn hình cũ. Cắm, xoay hoặc đổi độ phân giải thì kẹt ở wallpaper đến khi khởi động lại. Tạo `CreateDXGIFactory1` mới và so LUID, như `Duplication::open`.
- **C6.** `gfx.rs` `watch_screen`: khi khóa máy vẫn thử lại mỗi giây và tạo D3D device mỗi lần. Bỏ mọi `Behind` khi khóa, mở lại khi mở khóa; `host.rs` gọi `WTSRegisterSessionNotification`.
- **C7.** `gfx.rs` `Duplication::step`: hình do chính dock vẽ có thể bị coi là thay đổi, gây lặp vô hạn ở `max_fps`. Khi vùng thay đổi nằm trọn trong cửa sổ của ta, hash dải hình và chỉ báo nếu hash đổi.
- **C8.** Loại khỏi capture: gọi `glass::hide_from_capture(hwnd, true)` trước `behind_open` và `false` khi không còn `behind`, cho cả dock, launcher và pop-up. Bỏ `WDA_EXCLUDEFROMCAPTURE` lúc tạo cửa sổ (`host.rs` `run`). Nếu trả về false thì đặt `capture_lost`.

Mức vừa:

- **C9.** `gfx.rs` `Devices::new`: kẹt ở WARP sau lỗi phần cứng ngắn. Khi `software()` là true, thử lại phần cứng lúc màn hình đổi và theo timer chậm.
- **C10.** `Gfx::surface` lỗi thì `begin`/`end` không chạy, dock trống. Kiểm tra `lost()` cả ở đó.
- **C11.** Hình đầu tiên có thể chứa chính dock: thử `DwmFlush()` giữa loại trừ và `behind_seed`.
- **C12.** Battery saver: cần `RegisterPowerSettingNotification(GUID_POWER_SAVING_STATUS)`.

Mức thấp:

- **C13.** `AcquireSync` trong `hand_over` và `behind_take`: `WAIT_TIMEOUT` và `WAIT_ABANDONED` là mã thành công, `?` bỏ sót.
- **C14.** Effects giữ dải hình cuối trong bộ nhớ GPU khi live tắt: gọi `release_glass()`.
- **C15.** Màn hình đứng yên vẫn đánh thức watcher 4 lần mỗi giây (`AcquireNextFrame(250, ..)`).
- **C16.** Chế độ solid vẫn giải mã và làm mờ wallpaper trên UI thread (`make_wallpaper_glass`).

### D. Nối `lt/tasks`, `lt/config` và `taskband/`

- **D1.** Tray: `tray::host(c.tray, main.0 as isize, WM_TRAY, qa)` thay `create` và `tray::start`; bỏ `DestroyWindow(tray_host)`.
- **D2.** `App::rebuild`: dùng `tracker.buttons(..)` cho từng dock. Lưu `ButtonId` trong `MenuOn::Item`, `PopupKind::Previews` và kéo thả; tìm lại bằng `taskgroup::find`, `None` thì không làm gì.
- **D3.** Jump list: `JumpLists::start`, `ask`, `take`, `jumplist::open`; cần một `WM_JUMPLIST` mới. Sau đó xóa `recent_documents`.
- **D4.** Config: `store.watch(..)`, `store.reload()` khi `WM_CONFIG`, hiện `take_problem()`.
- **D5.** Status: `status::set_clock_format`, `status::watch`, `status_tick()` khi `WM_STATUS`; thay timer 2 giây `T_STATUS` bằng `status::clock_due()`; gọi `status::set_seen(..)`; vẽ `status.input`, click gọi `status::switch_input()`.
- **D6.** `winkey::set_own_launcher(..)` theo khóa `own_launcher`, lúc khởi động và khi đổi.
- **D7.** Nối hoặc bỏ các khóa chưa có tác dụng: `edge`, `windows_on`, `combine`, `clock_format`, `size`, `docked`, `theme`, `glass.*`, `preview.delay_ms`, `tray.show_all`.
- **D8.** Giữ một bản `tidy_pins`: bản không xóa pin chỉ vì đích đang vắng. Làm mờ pin khi `!pin.available()`, nhớ cache vì hàm này đọc đĩa.
- **D9.** `Taskband::install(tray, sender)`: truyền `Shell_TrayWnd` của app, hủy `Taskband` trước cửa sổ đó. Gọi `restore_explorer()` lúc khởi động và khi guard trả taskbar. Cần một thread nhận sự kiện rồi `post` về UI; so handle bằng 32 bit thấp. Coi chừng lặp với `TaskbarCreated` do tray gửi.
- **D10.** App dùng `windows` 0.62, `taskband/` dùng 0.101: đưa về một bản nếu dễ.

### E. Sau khi chạy ổn

Đổi tên Glassbar; sửa `qa/*.ps1`; viết kịch bản `app` trong `run.sh`; thêm đủ licence text của crate trước khi phát hành file exe.

## 7. Lỗi và rủi ro đã biết

- Mọi mục còn mở ở phần 6.
- Sign-out: nếu Explorer đã đóng trước khi app nhận `WM_ENDSESSION`, app không trả được auto-hide, và guard cũng bị Windows kết thúc. `taskbar.txt` còn đó, nên `--recover` (hoặc `--restore` chạy tay) ở lần đăng nhập sau sẽ trả lại.
- `--recover` không chạy nếu file exe đã bị xóa hay chuyển chỗ, nếu policy tắt RunOnce, hoặc trong Safe Mode (value được giữ cho lần đăng nhập thường sau đó). Khi đó dùng `--restore`.
- Tài liệu Microsoft khuyên không liên tục tạo lại value RunOnce. App ghi một lần mỗi lần giấu taskbar (khởi động, Explorer restart), không theo timer.
- Nếu thư mục dữ liệu bị xóa khi taskbar đang ẩn, thiết lập auto-hide gốc bị mất: taskbar hiện lại nhưng vẫn auto-hide.
- Glassbar gốc tự thoát trong 20 giây trên Wine. Nếu Windows cũng vậy, xem `%TEMP%\glassbar.log` trước.
- `taskkill /IM` giết cả app và guard, taskbar không tự trở lại cho đến lần đăng nhập sau (`--recover`). Đề xuất chưa làm: guard dùng tên exe khác.
- `ui/popup.rs` gọi `taskmgr.exe` bằng tên trần; nên dùng đường dẫn tuyệt đối trong System32.
- Với `--log`, tooltip của tray và giá trị đã copy được ghi vào log. Xem lại log trước khi chia sẻ.
- Preview rộng hơn màn hình cần `popup_size` của `lt/dock` để thu nhỏ hoặc cuộn.
- App đã lấy `ITaskbarList3` trước khi `Taskband` chạy có thể không gửi badge cho đến khi app đó khởi động lại.
- Chưa đo: CPU khi làm mờ wallpaper 4K, click trong viền bóng 20 DIP, nội dung có bảo vệ (DRM).

## 8. Checklist Windows 11, theo ưu tiên

Ghi kết quả từng mục kèm build Windows, GPU, số màn hình và DPI.

1. [ ] Taskbar gốc trở lại sau: Ctrl+Alt+Shift+R, Quit, End task, crash, `--restore`, uninstall.
2. [ ] Sign-out rồi sign-in, autostart bật và tắt; restart Explorer khi app đang chạy.
   - [ ] Mất điện: tắt cứng máy ảo khi taskbar đang ẩn, rồi đăng nhập, autostart tắt và bật. Tắt: taskbar trở lại với thiết lập gốc, `taskbar.txt` và value RunOnce biến mất. Bật: dock chạy, sau khoảng một phút value RunOnce có mặt, `taskbar.txt` vẫn giữ thiết lập gốc; Quit thì taskbar trở lại đúng.
   - [ ] Hủy tắt máy: mở Notepad có nội dung chưa lưu hoặc app khác chặn tắt máy, chọn Shut down rồi Cancel, autostart bật. Nếu Glassbar đã thoát thì taskbar gốc phải có mặt; nếu chưa thì dock vẫn chạy bình thường.
   - [ ] `taskkill /F /IM glassbar.exe`, sign-out, sign-in: taskbar trở lại.
3. [ ] App sống quá 60 giây và dock hiện ra.
4. [ ] Live mode, desktop đứng yên: số frame không tăng, CPU gần 0.
5. [ ] Dock, launcher, pop-up không xuất hiện trong chính lớp kính của mình.
6. [ ] Mở, chuyển, thu nhỏ, đóng app; preview; menu đúng app khi danh sách thay đổi.
7. [ ] Tray: click trái/phải, icon mới, icon ẩn, app chạy quyền admin.
8. [ ] Phím: Win, Win+S, Win+E, Win+L, Win+1..9 kèm Shift/Ctrl/Alt, Win+T, Win+B, AltGr.
9. [ ] Dock có mặt trong screenshot ở chế độ wallpaper và solid.
10. [ ] Khóa máy một phút: CPU gần 0, live trở lại; sau đó thử một hộp thoại UAC.
11. [ ] Cắm, rút, xoay, đổi độ phân giải, bật HDR; DPI khác nhau giữa các màn hình.
12. [ ] Win+Ctrl+Shift+B, rồi disable/enable GPU trong Device Manager.
13. [ ] Dùng pin, battery saver, high contrast, tắt transparency effects, Remote Desktop.
14. [ ] Game full screen, video có bảo vệ, máy hai GPU, wallpaper 4K.
15. [ ] Narrator đọc được nút; dùng được bằng bàn phím.
16. [ ] Badge và progress từ app thật.
17. [ ] Sửa `config.toml` khi app đang chạy, kể cả nội dung sai.

## 9. Quyết định thiết kế

**Meniscus**: kính trong ở viền, đục dần ở lõi để chữ dễ đọc. Giá trị gốc ở `look/src/default.toml`:

| Nhóm | Giá trị |
| --- | --- |
| Dock (cao / nút / icon) | standard 48/40/24, compact 36/32/16, touch 56/48/28 DIP |
| Lề, khoảng cách | lề nổi 6, giữa nút 4, giữa vùng 12 |
| Bo góc | dock 16 (docked: 0), nút 12, flyout 16, thumbnail 8 |
| Kính | blur lõi 20, blur viền 1, dải khúc xạ 12, chiết suất 1.4, lệch tối đa 14 |
| Tint | mép 0.08, lõi 0.78, đạt đủ sau 5 DIP; theme không được dưới 0.68 |
| Bóng | lệch 4, blur 16 |
| Motion | hover 83 ms, nhấn 83/167, lens 250, flyout 250/167, sắp xếp 167, auto-hide 250/167 |

Bản mẫu ở `docs/prototype/` có bộ giá trị khởi đầu khác; khi khác nhau, `default.toml` là chuẩn.

**Chế độ dự phòng** (`look/src/mode.rs`, `choose`), điều kiện chỉ hạ mức, không bao giờ nâng:

- `live` → `solid`: high contrast, không có GPU, tắt transparency, battery saver.
- `live` → `wallpaper`: Remote Desktop, mất capture. Khi dùng pin: theo `glass.on_battery`, mặc định `wallpaper`.

**Giao cho Windows**: Start và Search (trừ khi bật `own_launcher`), Quick Settings (Win+A), thông báo và lịch (Win+N), đổi ngôn ngữ nhập (Win+Space). Lý do: giữ đúng hành vi gốc và ít code hơn. Glassbar ghi nhận các flyout này trông sai khi taskbar bị giấu, nên cần xem lại trên máy thật.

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
- Trước khi phát hành exe: thêm licence text đầy đủ của các crate.
