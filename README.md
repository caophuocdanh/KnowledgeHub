# KnowledgeHub

**KnowledgeHub** là hệ thống lưu trữ và tra cứu tài liệu nội bộ dành cho văn phòng, đội nhóm và doanh nghiệp. Ứng dụng giúp bạn xây dựng kho quy trình, hướng dẫn công việc, thông báo và kinh nghiệm làm việc tập trung, dễ tìm kiếm và chia sẻ nhanh trong mạng nội bộ.

---

## Tính năng nổi bật

### Dành cho người đọc (Trang tài liệu)
- **Tìm kiếm nhanh**: Lọc tài liệu tức thì theo từ khóa, danh mục hoặc thẻ (tag).
- **Trải nghiệm đọc gọn gàng**:
  - Tự động tạo **Mục lục** cho từng bài viết giúp nhảy nhanh đến phần cần xem.
  - Hỗ trợ **Chế độ Sáng / Tối**, tùy chỉnh **Cỡ chữ (`A- / A / A+`)**, **In / Xuất PDF** và **Sao chép liên kết** bài viết.
  - Bấm vào hình ảnh để phóng to rõ nét, sao chép nhanh các đoạn mã hoặc câu lệnh chỉ với một cú nhấp chuột.
  - Xem bài viết trước/sau và các bài viết liên quan ngay trong trang đọc.

### Dành cho người quản trị (Trang quản trị)
- **Quản lý bài viết & danh mục trực quan**: Thống kê tổng quan số lượng bài viết, bài đã xuất bản, bản nháp và danh mục.
- **Trình soạn thảo tiện lợi**: Định dạng văn bản đầy đủ (tiêu đề, danh sách, trích dẫn, khối mã, liên kết) và hỗ trợ dán trực tiếp hoặc kéo-thả hình ảnh từ máy tính vào bài viết.
- **Trợ lý AI Google Gemini tích hợp sẵn**:
  - **Viết bài từ Chủ đề**: Chỉ cần nhập chủ đề, chọn phong cách (Hướng dẫn từng bước, Thông báo nội bộ, Hỏi & Đáp, Tổng hợp kiến thức) và độ dài, AI sẽ tự lên bố cục và viết bài hoàn chỉnh.
  - **Viết bài từ Ý chính & Hình ảnh**: Nhập nhanh các gạch đầu dòng thô và đính kèm hình ảnh (hỗ trợ AI tự đọc hiểu nội dung ảnh), AI sẽ sắp xếp lại thành bài viết mạch lạc và chèn ảnh vào đúng ngữ cảnh.
  - **Tìm kiếm thông tin thực tế trước khi viết**: Tự động tra cứu thông tin trên Internet để nội dung chính xác hơn, kèm danh sách nguồn tham khảo để người viết kiểm tra lại.
  - **Tự tạo hình ảnh / sơ đồ minh họa**: Tự động tạo hình ảnh hoặc sơ đồ minh họa phù hợp cho từng mục trong bài viết, hoặc tạo thêm ảnh tại vị trí con trỏ khi đang biên tập.
  - **Biên tập nhanh & Hoàn tác**: Hỗ trợ trau chuốt câu chữ, viết tiếp, mở rộng chi tiết, sửa chính tả, tự sinh mô tả ngắn & thẻ tag, và nút **Hoàn tác AI** để khôi phục nội dung trước đó bất cứ lúc nào.

### Vận hành & Bảo toàn dữ liệu
- **Chia sẻ dễ dàng trong mạng nội bộ**: Tự động hiển thị địa chỉ truy cập trên máy cá nhân và địa chỉ mạng LAN để đồng nghiệp mở ngay trên trình duyệt.
- **Tùy chỉnh cổng truy cập linh hoạt**: Hỗ trợ chạy ở cổng mặc định hoặc cổng `80` để truy cập bằng địa chỉ ngắn gọn không cần nhập số cổng.
- **Sao lưu & Khôi phục trọn gói**: Lưu và khôi phục toàn bộ bài viết, danh mục và hình ảnh chỉ trong một tệp sao lưu duy nhất.

---

## Hướng dẫn sử dụng

### 1. Khởi chạy & Thiết lập lần đầu
1. Mở ứng dụng **KnowledgeHub** trên máy tính dùng làm máy chủ nội bộ.
2. Tại bảng điều khiển của ứng dụng, bạn có thể nhấn **Mở web** để mở trang tài liệu trên trình duyệt.
3. Trong lần truy cập đầu tiên, hệ thống sẽ chuyển đến trang **Khởi tạo hệ thống**:
   - Nhập **Tên đăng nhập** và **Mật khẩu** cho tài khoản quản trị viên (Admin).
   - Nhấn **Tạo Admin & Đăng nhập** để hoàn tất thiết lập và vào sử dụng ngay.

> **Mẹo**: Bạn có thể bật tùy chọn **Tự khởi động cùng Windows** trên bảng điều khiển để hệ thống luôn sẵn sàng mỗi khi bật máy, hoặc thu nhỏ ứng dụng xuống khay đồng hồ để chạy nền gọn gàng.

---

### 2. Thay đổi cổng truy cập & Chia sẻ cho đồng nghiệp
- Mặc định hệ thống chạy ở cổng `3000` (ví dụ `http://127.0.0.1:3000`).
- Nếu muốn đổi sang cổng khác (ví dụ cổng `80` để đồng nghiệp chỉ cần nhập `http://<IP-máy-chủ>` mà không cần gõ `:80`), bạn nhập số cổng mới vào ô **Cổng (Port)** trên bảng điều khiển và nhấn **Áp dụng**.
- Copy đường dẫn tại mục **LAN** gửi cho đồng nghiệp trong cùng mạng công ty/văn phòng để mọi người cùng truy cập và tra cứu tài liệu.

*(Lưu ý: Nếu chạy cổng `80` trên Windows mà bị báo lỗi từ chối quyền hoặc trùng cổng, hãy thử mở ứng dụng bằng quyền Administrator hoặc kiểm tra xem có phần mềm web nào khác đang dùng cổng `80` không).*

---

### 3. Cấu hình Trợ lý AI viết bài
Để sử dụng tính năng AI hỗ trợ viết và biên tập bài viết:
1. Đăng nhập vào trang quản trị tại `/admin` (hoặc nhấn liên kết **Quản trị** ở cuối thanh bên trái trang chủ).
2. Chọn mục **Cài đặt** ở thanh điều hướng bên trái.
3. Tại phần **Trợ lý AI Google Gemini**:
   - Dán một hoặc nhiều **Gemini API Key** (mỗi dòng một key hoặc cách nhau dấu phẩy) hoặc bấm **Chọn tệp `.env` / `.txt`** để nạp nhanh danh sách key.
   - Bấm **Import & Lưu vào `.env`**. Hệ thống sẽ tự động xoay vòng sang key dự phòng nếu có key bị giới hạn lượt dùng.
   - Bấm **Kiểm tra kết nối** để xác nhận key hoạt động bình thường.
   - Chọn **Model viết bài**, **Model tạo hình ảnh minh họa** (hoặc chọn chế độ vẽ sơ đồ SVG) và nhập **Giọng văn mặc định** nếu muốn, rồi bấm **Lưu cấu hình AI**.

---

### 4. Tạo danh mục và Viết bài mới

#### Tạo danh mục
- Vào mục **Danh mục** trong `/admin`, nhập tên danh mục (ví dụ: *Hướng dẫn IT*, *Quy trình hành chính*, *Thủ thuật Excel*), thứ tự hiển thị và nhấn **Lưu danh mục**.

#### Viết bài thủ công hoặc với Trợ lý AI
1. Chọn mục **Bài viết** → nhấn **+ Viết bài mới**.
2. Chọn **Danh mục** phù hợp cho bài viết.
3. Bạn có thể tự gõ nội dung trực tiếp vào khung soạn thảo, hoặc dùng **Trợ lý viết bài thông minh** ở phía trên:
   - **Cách 1 — Viết từ Chủ đề**: Nhập chủ đề cần viết, chọn phong cách và độ dài mong muốn.
   - **Cách 2 — Từ Ý chính & Hình ảnh**: Nhập các ý chính/ghi chú rời rạc, kéo thả hoặc dán ảnh vào khung tải ảnh (có thể thêm chú thích và bật tùy chọn để AI tự đọc nội dung ảnh).
   - Bật/tắt tùy chọn **Tìm kiếm bài viết trên Internet trước khi viết** và **AI tự tạo ảnh minh họa cho từng mục** theo nhu cầu.
   - Nhấn **AI Tạo bài viết hoàn chỉnh** và chờ trong giây lát để AI điền sẵn Tiêu đề, Mô tả ngắn, Tags và toàn bộ nội dung bài viết.
4. Rà soát, chỉnh sửa lại nội dung bằng trình soạn thảo hoặc thanh **Biên tập AI** (*Trau chuốt lại*, *Viết tiếp*, *Mở rộng*, *Sửa chính tả*, *Sinh Mô tả & Tags*, *+ Tạo ảnh AI*).
5. Chọn **Xuất bản ngay** (hoặc bỏ chọn để lưu thành **Bản nháp**) và nhấn **Lưu bài viết**.

---

### 5. Sao lưu & Khôi phục dữ liệu
- Trên bảng điều khiển của ứng dụng, nhấn **Sao lưu dữ liệu** để xuất toàn bộ bài viết, danh mục, cài đặt và hình ảnh thành một tệp nén `.zip` (hoặc `.db`) lưu trữ an toàn.
- Khi cần chuyển máy hoặc khôi phục lại dữ liệu cũ, nhấn **Khôi phục dữ liệu** và chọn tệp sao lưu đã lưu trước đó.
- Bạn cũng có thể đổi **Mật khẩu Admin** trực tiếp ngay trên bảng điều khiển nếu lỡ quên mật khẩu đăng nhập trang quản trị.
