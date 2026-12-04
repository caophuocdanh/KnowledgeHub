# KnowledgeHub

Hệ thống tài liệu nội bộ văn phòng (Internal Knowledge Base) gọn nhẹ, chạy độc lập trên Windows với giao diện điều khiển Win32 + System Tray và Web UI hiện đại.

## Tính năng chính

- **Chạy độc lập (Zero-dependency)**: 1 file `KnowledgeHub.exe` duy nhất + thư mục `static/`, dùng SQLite nhúng (`knowledge.db`).
- **Giao diện Desktop Win32 & System Tray**:
  - Xem nhanh địa chỉ Local & LAN để chia sẻ cho đồng nghiệp.
  - Đổi cổng (Port) trực tiếp, bật/tắt tự khởi động cùng Windows.
  - Sao lưu trọn gói (`.zip` gồm DB + ảnh upload) và khôi phục dữ liệu 1 chạm.
  - Đổi mật khẩu Admin trực tiếp từ desktop.
- **Web UI đọc tài liệu**:
  - Tìm kiếm tức thì, lọc theo Danh mục & Tags, phân trang (cấu hình 10–20 bài/trang).
  - Giao diện Sáng / Tối (Light / Dark mode), Lightbox xem ảnh, nút Copy code block.
  - Cột phải hỗ trợ đọc: Thông tin bài viết, Thao tác nhanh (Sao chép link, In/PDF, Cỡ chữ `A- / A / A+`), Mục lục tự động (ScrollSpy), Tags/Danh mục, Điều hướng Trước/Tiếp, và nút **Chỉnh sửa bài viết** khi Admin đang đăng nhập.
- **Trang Quản trị (`/admin`)**:
  - Layout Dashboard 2 cột trực quan với 4 thẻ thống kê, hỗ trợ Dark Mode.
  - Trình soạn thảo WYSIWYG (Quill) hỗ trợ dán/kéo-thả ảnh trực tiếp.

## Build từ mã nguồn

Yêu cầu Rust toolchain (`x86_64-pc-windows-gnu` kèm `windres` để nhúng thông tin phiên bản Windows):

```powershell
cargo test
cargo build --release
```

Phiên bản phần mềm được sinh tự động theo thời gian thực khi build theo định dạng `yy.mmdd.hhMM` (ví dụ `26.1204.0750`) và nhúng vào cả Windows File Details lẫn tiêu đề ứng dụng.
