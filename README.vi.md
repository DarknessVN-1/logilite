<div align="center">

# LogiLite

**Phần mềm siêu nhẹ trên Windows để điều khiển chuột Logitech G và bàn phím MCHOSE Mix 87-III, viết bằng Rust, thay thế hoàn toàn Logitech G HUB với bộ nhớ tích hợp và không chạy dịch vụ nền.**

[![Nền tảng](https://img.shields.io/badge/Windows-10%2F11%20x64-0078D6?style=flat-square&logo=windows)](https://github.com/DarknessVN-1/logilite)
[![Ngôn ngữ](https://img.shields.io/badge/Rust-Native-DEA584?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![Dung lượng](https://img.shields.io/badge/File%20chạy-~4.00%20MB-22C55E?style=flat-square)](#vì-sao-chọn-logilite)
[![RAM chạy ngầm](https://img.shields.io/badge/RAM%20khay%20hệ%20thống-~4%20MB%20%7C%200%25%20CPU-3B82F6?style=flat-square)](#vì-sao-chọn-logilite)
[![Giấy phép: MIT](https://img.shields.io/badge/License-MIT-A1A1AA?style=flat-square)](LICENSE)

[English](README.md) · **Tiếng Việt**

</div>

---

## Vì sao chọn LogiLite?

LogiLite giao tiếp trực tiếp với chuột Logitech qua giao thức **HID++ 2.0 (Win32 Overlapped I/O)**, lưu thẳng cấu hình vào **bộ nhớ tích hợp của chuột**, và **giải phóng hoàn toàn cửa sổ + DirectX 12 GPU/VRAM** ngay khi thu xuống khay hệ thống.

| Tiêu chí | LogiLite (Đo thực tế) | Logitech G HUB |
|---|---:|---:|
| **Dung lượng** | **`4.73 MB`** (1 file `.exe` duy nhất) | `> 1,000 MB` |
| **RAM chạy ngầm (`--minimized`)** | **`~4.0 MB`** Working Set (`2.25 MB` Private) | `400 – 600 MB` |
| **RAM sau khi ẩn cửa sổ xuống khay** | **`~5.1 MB`** Working Set (`0 MB` VRAM) | `400 – 600 MB` |
| **CPU khi chạy ngầm** | **`0.0%`** (chờ sự kiện `WaitForMultipleObjects`) | `1 – 5%` định kỳ |
| **Số luồng chạy ngầm** | **`6`** | `100+` qua nhiều dịch vụ |
| **Dịch vụ nền / Thu thập dữ liệu / Đăng nhập** | **Không** (100% offline, không cần quyền Admin) | Dịch vụ chạy liên tục |

---

## Giao diện & Tính năng Demo

> Giao diện ứng dụng dùng Tiếng Việt. Ảnh bên dưới chụp từ bản v0.2 nên còn là thiết kế cũ.

### 1. Cảm biến, Tần số phản hồi (tới 8000 Hz) & 5 mức DPI
Thanh trượt DPI logarit chính xác cho cảm biến HERO 2 (`100–44.000 DPI` tự khớp 9 dải bước phần cứng), tách riêng DPI trục X/Y, chỉnh độ cao nhận bề mặt (LOD: Thấp / Trung bình / Cao), chọn Polling Rate Không dây (`125–8000 Hz`) & Có dây (`1000 Hz`), đổi nhanh 5 chế độ lưu trong chuột.

![Cảm biến & DPI](docs/screenshots/tab1_dpi.png)

### 2. Gán phím bấm trực quan (có lớp bảo vệ Chuột trái)
Sơ đồ chuột 5 nút tương tác trực tiếp + bộ chọn hành động theo nhóm (Chuột & Cuộn, DPI & Chế độ, Media, Phím tắt bàn phím có tổ hợp Ctrl/Shift/Alt/Win). Tự động chặn lưu nếu bạn vô tình bỏ gán nút Chuột trái.

![Phím bấm](docs/screenshots/tab2_buttons.png)

### 3. Con lăn, Chống cuộn nhầm khi chơi game (BHOP) & Tốc độ cuộn Windows
Hỗ trợ bộ lọc chống cuộn nhầm phần cứng (`0x80E0` + lưu cứng vào bộ nhớ chuột theo từng chế độ, từ `100–1000 ms` — rất hữu ích cho CS2 / Valorant khi gán nhảy vào con lăn), chỉnh tốc độ cuộn Windows trực tiếp (`SystemParametersInfoW`), và gán nhanh nút chuột giữa.

![Con lăn & Chống cuộn nhầm](docs/screenshots/tab3_scroll.png)

### 4. Thiết bị, Chế độ bề mặt di chuột, Khay hệ thống & Sao lưu gốc
Chuyển **Chế độ bề mặt di chuột (Gaming Surface)** (`Tự động / Bật / Tắt`) và **Công tắc quang-cơ LIGHTFORCE** (`Chỉ quang học / Chế độ Lai`) qua HID++ `0x8090` áp dụng tức thì, bật/tắt bộ nhớ tích hợp, hẹn giờ tự nghỉ tiết kiệm pin, khởi động cùng Windows (`--minimized`), xuất/nhập file `.json`, và tự động tạo **bản sao lưu gốc bất biến** ngay lần đầu kết nối.

![Thiết bị & Hệ thống](docs/screenshots/tab4_system.png)

### Biểu tượng % Pin trực tiếp trên thanh Taskbar
Khi chạy gọn dưới khay hệ thống (`~4 MB RAM`, `0% CPU`), LogiLite hiển thị trực tiếp **số % pin + thanh màu trạng thái** (Xanh lá / Vàng / Đỏ / Xanh dương khi đang sạc). Bấm chuột phải để đổi nhanh **Cấu hình**, **Tần số phản hồi**, **Chế độ bề mặt di chuột**, **Công tắc LIGHTFORCE**, hoặc **Cập nhật pin ngay**.

### Bàn phím MCHOSE Mix 87-III
Cắm USB (`3837:300D`) để chỉnh hành trình và Rapid Trigger từng phím, SOCD / DKS / Mod-Tap / Toggle, cả 4 layer phím, macro, đèn RGB từng phím, tần số quét (1000 đến 8000 Hz) và profile. Ứng dụng lưu bản sao gốc trước lần ghi đầu tiên. Khi đổi tần số quét, bàn phím ngắt USB khoảng 1 giây và LogiLite tự chờ kết nối lại.

### Màn hình ASUS TUF Gaming VG259Q5A
Điều khiển qua DDC/CI trên chính dây HDMI/DisplayPort, không cần ASUS DisplayWidget Center: chế độ GameVisual, độ sáng, tương phản, độ bão hòa, nhiệt màu, OverDrive, Shadow Boost, ASCR, lọc ánh sáng xanh, tâm ngắm, bộ đếm FPS và loa. Có ba profile **Thường ngày** (chụp lại thiết lập đang dùng ở lần kết nối đầu), **Valorant** và **Xem phim**, đổi nhanh được từ menu khay. LogiLite lưu giá trị gốc của từng chế độ trước khi ghi và trả lại được bằng nút "Trả màn hình về ban đầu". Mới kiểm chứng trên VG259Q5A; nếu cắm nhiều màn hình ASUS, ứng dụng dùng màn hình đầu tiên trả lời. ELMB, VRR và VividPixel vẫn chỉnh trong menu của màn hình. LogiLite còn có hai phần tự làm: **đường cong màu** chạy trên card đồ họa (soi góc tối mà vẫn giữ màu đen, tăng độ sâu màu, giảm sáng dưới mức 0 của màn hình; tự gỡ khi thoát) và **tự đổi profile** khi mở Valorant hoặc trình phát phim (mặc định tắt, chỉ đọc tên tiến trình, không mở hay đụng vào tiến trình game).

---

## Danh sách chuột hỗ trợ & Mức độ tương thích

LogiLite nhận diện thiết bị qua chuẩn **Logitech HID++ 2.0 (`VID 0x046D`)** qua cả đầu thu không dây **LIGHTSPEED / Unifying / Bolt** và **cáp USB-C cắm trực tiếp**.

Để đảm bảo an toàn tuyệt đối cho bộ nhớ flash của chuột, tính năng **ghi đè cấu hình bộ nhớ tích hợp chỉ mở cho các chuột dùng định dạng Profile Format `0x07` đã xác minh**. Các dòng chuột Logitech khác vẫn chạy an toàn ở chế độ theo dõi pin & điều khiển trực tiếp (chỉ đọc flash).

### Nhóm 1 — Đã kiểm chứng đầy đủ trên phần cứng thật (Đọc + Ghi hoàn chỉnh)

| Dòng chuột | USB / Wireless PID | Đầu thu PID | Ghi bộ nhớ (`0x8100`) | DPI / LOD / Polling Rate | Bề mặt & LIGHTFORCE (`0x8090`) | Chống cuộn nhầm (`0x80E0`) | Đồng bộ pin thời gian thực |
|---|---|---|---|---|---|---|---|
| **Logitech G PRO X SUPERLIGHT 2** | `0xC09B` / `0x40A9` | `0xC54D` (8K/4K) | **Đầy đủ** (Format `0x07`, 5 slot) | **Đầy đủ** (`100–44K`, X/Y, LOD, `125–8000 Hz`) | **Đầy đủ** (Tự động/Bật/Tắt + Chỉ quang học/Lai) | **Đầy đủ** (`100–1000 ms`) | **Đầy đủ** (Push + tự chuyển USB-C) |

### Nhóm 2 — Tương thích kiến trúc HERO 2 / Format `0x07` (Cần cộng đồng xác nhận thêm)

| Dòng chuột | PID nhận diện | Ghi chú |
|---|---|---|
| **Logitech G PRO X SUPERLIGHT 2 DEX** | `0xC09D` / `0xC09F` (đầu thu `0xC54D`) | Dùng chung cảm biến HERO 2, bộ nhớ Format `0x07`, `0x8061`, `0x8090`, `0x80E0`. Hoan nghênh người dùng gửi xác nhận! |
| **Các mẫu chuột Logitech G HERO 2 khác dùng Format `0x07`** | Tự động nhận qua HID++ 2.0 | Tự động mở đầy đủ tính năng khi thiết bị báo `profile_format_id == 0x07`. |

### Nhóm 3 — Theo dõi Pin & Điều khiển trực tiếp an toàn (Các chuột Logitech G HID++ 2.0 khác)

Các dòng chuột và đầu thu được nhận diện: **G PRO X SUPERLIGHT (Gen 1)** (`0xC094`/`0xC547`), **G PRO Wireless** (`0xC088`/`0xC539`), **G502 X LIGHTSPEED / PLUS** (`0xC095`/`0xC096`/`0xC547`), **G304 / G305** (`0xC53F`), **G903** (`0xC539`), **POWERPLAY** (`0xC53A`), **Logi Bolt** (`0xC548`), **Unifying** (`0xC52B`):

- **Hoạt động an toàn**: Xem % pin & trạng thái sạc trực tiếp trên Taskbar (`0x1004`/`0x1000`), tự đồng bộ khi chuột thức dậy/cắm cáp USB-C, chuyển đổi giữa các profile có sẵn trong chuột, bật/tắt Gaming Surface & công tắc LIGHTFORCE (`0x8090` khi chuột có hỗ trợ, tự động bỏ qua dòng nút cảm ứng từ HITS `0x1B0C`), chỉnh tốc độ cuộn Windows, và sao lưu thô bộ nhớ.
- **Cơ chế khóa an toàn**: LogiLite tự động chặn ghi cấu hình đối với định dạng bộ nhớ cũ (`0x03`, `0x04`, `0x05`, `0x06`) để tuyệt đối không làm hỏng cấu hình chuột. Bạn có thể mở [Mouse Support Request](.github/ISSUE_TEMPLATE/mouse_support.yml) kèm thông tin kỹ thuật trong ứng dụng (đã che `Unit ID`) để yêu cầu bổ sung hỗ trợ cho mẫu chuột của mình!

### Giới hạn phần cứng minh bạch
- **Phạm vi hỗ trợ công tắc LIGHTFORCE**: Tính năng chuyển `Chỉ quang học` / `Chế độ Lai` qua HID++ `0x8090` (`status1` bit `0`, cờ `cfg1 & 0x04`) hoạt động trên chuột trang bị công tắc LIGHTFORCE (như PRO X SUPERLIGHT 2). Chuột dùng nút cảm ứng từ HITS (`0x1B0C`) hoặc switch cơ học cũ sẽ tự động ẩn tuỳ chọn này.
- **Đèn RGB**: Chưa hỗ trợ (dòng mục tiêu PRO X SUPERLIGHT 2 không có LED RGB).

---

## Điểm nổi bật về kỹ thuật & độ tin cậy

- **Đồng bộ Pin thời gian thực siêu ổn định**:
  - Nhận sự kiện đẩy trực tiếp từ chuột (`0x1004` thay đổi pin/sạc, `0x1D4B` chuột vừa thức dậy, `0x8100` bấm nút đổi profile/DPI) với **0% CPU nhàn rỗi**.
  - Bắt trực tiếp sự kiện hệ điều hành `WM_DEVICECHANGE` (cắm/rút cáp sạc USB-C hoặc đầu thu) và `WM_POWERBROADCAST` (máy tính thức dậy sau Sleep/Hibernate) để chuyển kênh Không dây ↔ Có dây tự động.
  - Tự khôi phục icon khay hệ thống (`TaskbarCreated`) nếu Windows Explorer khởi động lại.
- **Cơ chế an toàn bộ nhớ chuột**:
  - Tự động sao lưu nguyên bản bộ nhớ lần đầu kết nối vào `%APPDATA%\LogiLite\backups\` (không bao giờ ghi đè bản gốc).
  - Xác minh đọc lại + mã kiểm tra **CRC16-CCITT** trên từng vùng nhớ sau khi ghi; bỏ qua vùng nhớ không đổi để tăng tuổi thọ flash.
  - Giữ nguyên toàn bộ byte hiệu chuẩn cảm biến gốc của nhà sản xuất.

---

## Hướng dẫn sử dụng nhanh

### Cách 1: Tải bản Portable có sẵn
1. Tải file `LogiLite-vX.Y.Z-windows-x64.zip` ở mục **Releases**.
2. Giải nén và chạy thẳng `logilite.exe` (không cần cài đặt, không cần quyền Administrator).
3. *(Tùy chọn)* Bật **"Khởi động cùng Windows"** trong tab **Thiết bị & Hệ thống** để tự chạy ngầm hiển thị pin khi mở máy.

> **Lưu ý**: Nên thoát Logitech G HUB khi lưu cấu hình vào bộ nhớ chuột để tránh hai phần mềm gửi lệnh HID++ đè lên nhau.

### Cách 2: Tự biên dịch từ mã nguồn

**Yêu cầu**: Windows 10/11 (x64), [Rust](https://rustup.rs/) phiên bản `1.88+`.

```powershell
git clone https://github.com/DarknessVN-1/logilite.git
cd logilite

# Biên dịch bản phát hành tối ưu (~4.73 MB)
cargo build --release

# Chạy ứng dụng
.\target\release\logilite.exe

# Chạy ngầm ngay ở khay hệ thống (~4 MB RAM)
.\target\release\logilite.exe --minimized

# Mở thẳng một thiết bị hoặc một tab
.\target\release\logilite.exe --device=mouse --tab=system
```

### Thông tin kỹ thuật khi báo lỗi
Mở trang **Hệ thống** của chuột rồi bấm **Thông tin kỹ thuật chuột (Nâng cao)**. Hãy che `Unit ID` và tên người dùng Windows trước khi gửi.

---

## Đóng góp & Giấy phép

Mọi đóng góp, báo lỗi, bản dịch ngôn ngữ mới hoặc bổ sung định dạng bộ nhớ cho các dòng chuột Logitech khác đều rất được hoan nghênh! Vui lòng xem [CONTRIBUTING.md](CONTRIBUTING.md) và [SECURITY.md](SECURITY.md).

Phát hành theo giấy phép [MIT License](LICENSE).

> **Tuyên bố miễn trừ**: LogiLite là dự án mã nguồn mở độc lập của cộng đồng, không liên kết hay được tài trợ bởi Logitech International S.A. Các nhãn hiệu (Logitech, G HUB, LIGHTSPEED, HERO, LIGHTFORCE) thuộc quyền sở hữu của chủ sở hữu tương ứng.
