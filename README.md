# KnowledgeHub

**KnowledgeHub** là hệ thống lưu trữ và tra cứu tài liệu nội bộ chạy độc lập (Rust + Axum + SQLite) kèm bảng điều khiển Windows native (System Tray) và Trợ lý AI Google Gemini tích hợp sẵn.

---

## Tính năng nổi bật

### 1. Trang tài liệu nội bộ (Public)
- **Tìm kiếm & Lọc tức thì**: Tìm theo từ khóa, lọc theo danh mục hoặc thẻ (`#tag`), hỗ trợ phân trang (10–20 bài/trang).
- **Trải nghiệm đọc tối ưu**:
  - Tự động tạo **Mục lục (Table of Contents)** với ScrollSpy từ các tiêu đề trong bài viết.
  - Hỗ trợ **Chế độ Sáng / Tối**, tùy chỉnh cỡ chữ (`A- / A / A+`), **In / Xuất PDF**, **Sao chép liên kết**.
  - Phóng to ảnh (Lightbox) và nút **Copy** nhanh trên các khối mã `<pre>`.
  - Hiển thị thời gian đọc ước tính, bài viết cùng danh mục / gần đây, và nút chuyển nhanh sang trang sửa nếu đang đăng nhập Admin.

### 2. Trang quản trị & Trình soạn thảo (`/admin`)
- **Quản lý Danh mục & Bài viết**: Thống kê tổng quan (tổng bài, đã xuất bản, bản nháp, danh mục), hỗ trợ lưu nháp hoặc xuất bản ngay, tự động tạo slug tiếng Việt không dấu.
- **Trình soạn thảo Quill 2.0**: Hỗ trợ định dạng văn bản, khối mã, danh sách, và **dán (`Ctrl+V`) / kéo-thả / tải lên ảnh** (`png`, `jpg`, `jpeg`, `gif`, `webp`, tối đa 10MB).
- **Trợ lý AI Google Gemini**:
  - **Viết bài mới**: Nhập chủ đề hoặc đoạn tóm tắt; chọn Preset (*SOP*, *Thông báo*, *FAQ*, *Kỹ thuật / IT*, *Tổng hợp kiến thức*), mức độ (*Chi tiết* / *Đơn giản*), đối tượng đọc; hỗ trợ **Tạo & Chỉnh sửa Dàn ý (Outline)**, tra cứu **Google Search** kèm nguồn tham khảo, **vẽ Sơ đồ SVG** minh họa và **Checklist** cuối bài.
  - **Sửa bài viết từ bài mẫu**: Dán bài mẫu hoặc lấy trực tiếp nội dung đang soạn với 8 chế độ (*Sửa cả nội dung & Format*, *Chỉ sửa nội dung*, *Chỉ sửa Format*, *Mở rộng*, *Rút gọn*, *Chuyển thành SOP*, *Sửa chính tả*, *Thêm mục FAQ*).
  - **Biên tập nhanh trong trình soạn thảo**: Sửa riêng đoạn văn đang bôi đen (*Trau chuốt*, *Mở rộng*, *Rút gọn*, *Sửa chính tả*, hoặc lệnh riêng) và tự sinh *Tiêu đề / Mô tả ngắn / Tags*.
  - **Tác vụ AI chạy nền (`ai_jobs`)**: Chạy tác vụ tạo dàn ý / viết bài / sửa bài ở background trên máy chủ; có thể chuyển sang bài khác, chuyển tab hoặc tải lại trang (`F5`) mà không mất kết quả.
  - **Kiểm soát an toàn**: Xem trước (Preview) trước khi áp dụng, nút **Hủy**, **Hoàn tác AI** (tối đa 5 bước), tự động xoay vòng API key khi gặp lỗi quota và tự chuyển model dự phòng khi gặp `429`/`503`.

### 3. Bảng điều khiển Windows & Vận hành
- **Windows System Tray**: Thu nhỏ xuống khay hệ thống, khởi chạy với `--minimized`, bật/tắt **Tự khởi động cùng Windows** (Registry `HKCU\...\Run`).
- **Đổi cổng linh hoạt & Chia sẻ LAN**: Mặc định cổng `3000`, hỗ trợ đổi sang cổng bất kỳ (`1–65535`, bao gồm cổng `80`), tự động hiển thị URL Local và LAN để sao chép.
- **Sao lưu & Khôi phục trọn gói**: Xuất/nhập dữ liệu dưới dạng `.zip` (gồm `knowledge.db` và toàn bộ thư mục `uploads/`) hoặc `.db`.
- **Quản lý tài khoản Admin**: Khởi tạo tài khoản lần đầu tại `/setup`, đổi mật khẩu trực tiếp từ bảng điều khiển Windows (tự động hủy các session cũ).

---

## Yêu cầu hệ thống

- **Chạy bản đóng gói (Portable):** Windows 10/11 (x64), không cần cài đặt thêm runtime hay cơ sở dữ liệu ngoài.
- **Biên dịch từ mã nguồn:**
  - [Rust](https://rustup.rs/) (edition 2021)
  - Windows SDK / MSVC Build Tools (nếu biên dịch trên Windows để `build.rs` nhúng icon và version resource).

---

## Cài đặt & Sử dụng nhanh (Bản Release)

1. Tải gói phát hành (`.zip`) từ trang [Releases](https://github.com/caophuocdanh/KnowledgeHub/releases) và giải nén vào một thư mục (ví dụ `D:\KnowledgeHub\`).
   Thư mục chạy chỉ cần:
   ```text
   KnowledgeHub.exe
   static/
   ```
2. Chạy `KnowledgeHub.exe` (hoặc `KnowledgeHub.exe --minimized` để ẩn sẵn xuống khay hệ thống).
3. Bấm **Mở web** trên bảng điều khiển (mặc định `http://127.0.0.1:3000`).
4. Lần đầu truy cập, hệ thống tự chuyển đến `/setup` để tạo tài khoản **Admin**.

---

## Cấu hình & Biến môi trường

### 1. Tệp `.env` (Gemini API Keys)
Ứng dụng đọc danh sách API key từ tệp `.env` đặt cùng thư mục với `KnowledgeHub.exe` (hoặc biến môi trường tiến trình nếu `.env` chưa cấu hình). Bạn cũng có thể import trực tiếp trong `/admin` → **Cài đặt**.

```env
# Hỗ trợ một hoặc nhiều key phân tách bởi dấu phẩy để tự động failover
GEMINI_API_KEYS=AIzaSyExampleKeyOne1234567890,AIzaSyExampleKeyTwo1234567890
```

> Không đưa tệp `.env` thật lên Git; tệp này đã được bỏ qua trong `.gitignore`.

### 2. Cài đặt lưu trong SQLite (`settings`)
| Khóa | Mặc định | Mô tả |
| :--- | :--- | :--- |
| `server_port` | `3000` | Cổng HTTP của máy chủ web (`1–65535`) |
| `posts_per_page` | `15` | Số bài viết mỗi trang trên trang chủ (`10–20`) |
| `ai_model` | `gemini-3.8-flash` | Model Gemini mặc định dùng cho AI viết/sửa bài |
| `ai_system_tone` | *(trống)* | Giọng văn mặc định tùy chỉnh cho AI |

---

## Lệnh phát triển, kiểm thử & đóng gói

```powershell
# Chạy ứng dụng ở chế độ phát triển
cargo run

# Chạy toàn bộ unit test và integration test
cargo test

# Kiểm tra cú pháp JavaScript (nếu có Node.js)
node --check static/js/admin.js
node --check static/js/app.js

# Build bản phát hành tối ưu kích thước
cargo build --release
```

### Đóng gói bản chạy độc lập (`dist/`)
```powershell
New-Item -ItemType Directory -Force -Path dist | Out-Null
Copy-Item target\release\KnowledgeHub.exe dist\KnowledgeHub.exe -Force
Copy-Item static dist\static -Recurse -Force
```

### Kiểm thử chịu tải (PowerShell)
```powershell
.\scripts\load_test.ps1 -BaseUrl "http://127.0.0.1:3000" -TotalRequests 1000 -Concurrency 20
```

---

## Cấu trúc dự án

```text
KnowledgeHub/
├── Cargo.toml                 # Khai báo dependencies & profile release
├── build.rs                   # Tạo icon .ico và nhúng version resource Windows
├── migrations/
│   ├── 0001_init.sql          # Bảng users, sessions, settings, categories, posts, tags
│   └── 0002_ai_jobs.sql       # Bảng ai_jobs cho tác vụ AI chạy nền
├── scripts/
│   └── load_test.ps1          # Script benchmark API bằng PowerShell
├── src/
│   ├── main.rs                # Điểm khởi chạy, single-instance lock, runtime Tokio
│   ├── server.rs              # Router Axum, AppState, hardening header cho SVG
│   ├── auth.rs                # Argon2 password hashing & xác thực cookie session
│   ├── db.rs                  # SQLite WAL pool, backup/restore ZIP, setup admin an toàn
│   ├── routes_public.rs       # API & trang đọc tài liệu công khai
│   ├── routes_admin.rs        # API quản trị CRUD, upload ảnh, AI & Background Jobs
│   ├── ai.rs                  # Tích hợp Gemini API, failover key/model, SVG sanitizer
│   ├── env_store.rs           # Đọc/ghi/ẩn khóa Gemini API trong .env
│   ├── desktop.rs             # Giao diện Win32 native & System Tray
│   ├── autostart.rs           # Cấu hình tự khởi động Windows Registry
│   ├── seed.rs                # Dữ liệu mẫu khi khởi tạo DB trống
│   ├── utils.rs               # Slugify tiếng Việt, sanitize HTML (ammonia), icon RGBA
│   └── tests.rs               # Bộ test tích hợp (auth, bảo mật, AI mock, backup)
└── static/
    ├── index.html             # Trang đọc tài liệu
    ├── admin.html             # Trang quản trị & Trợ lý AI
    ├── login.html             # Trang đăng nhập Admin
    ├── setup.html             # Trang khởi tạo Admin lần đầu
    ├── css/style.css          # Giao diện Light/Dark mode
    ├── js/app.js              # Logic trang đọc tài liệu
    ├── js/admin.js            # Logic trang quản trị, Quill & AI Background Jobs
    └── vendor/quill/          # Thư viện Quill 2.0 offline
```

---

## Giấy phép

Phát hành theo giấy phép **MIT** (xem `Cargo.toml`).
