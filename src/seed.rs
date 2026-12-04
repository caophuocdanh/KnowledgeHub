use std::path::Path;

use sqlx::{Row, SqlitePool};

const SVG_CONG_VAN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="760" height="190" viewBox="0 0 760 190">
  <rect width="760" height="190" fill="#f8fafc" rx="6" stroke="#cbd5e1"/>
  <text x="380" y="30" text-anchor="middle" font-family="Segoe UI, Arial" font-size="15" font-weight="bold" fill="#1e293b">QUY TRÌNH BAN HÀNH CÔNG VĂN NỘI BỘ</text>
  <rect x="30" y="65" width="145" height="75" rx="6" fill="#eff6ff" stroke="#2563eb" stroke-width="1.5"/>
  <text x="102" y="97" text-anchor="middle" font-family="Segoe UI, Arial" font-size="13" font-weight="bold" fill="#1d4ed8">1. Soạn thảo</text>
  <text x="102" y="117" text-anchor="middle" font-family="Segoe UI, Arial" font-size="11" fill="#475569">Theo mẫu thể thức</text>
  <path d="M175 102 L205 102" stroke="#64748b" stroke-width="2" marker-end="url(#arrow)"/>
  <rect x="210" y="65" width="145" height="75" rx="6" fill="#eff6ff" stroke="#2563eb" stroke-width="1.5"/>
  <text x="282" y="97" text-anchor="middle" font-family="Segoe UI, Arial" font-size="13" font-weight="bold" fill="#1d4ed8">2. Kiểm tra</text>
  <text x="282" y="117" text-anchor="middle" font-family="Segoe UI, Arial" font-size="11" fill="#475569">Văn thư rà soát lỗi</text>
  <path d="M355 102 L385 102" stroke="#64748b" stroke-width="2"/>
  <rect x="390" y="65" width="145" height="75" rx="6" fill="#eff6ff" stroke="#2563eb" stroke-width="1.5"/>
  <text x="462" y="97" text-anchor="middle" font-family="Segoe UI, Arial" font-size="13" font-weight="bold" fill="#1d4ed8">3. Trình ký &amp; Dấu</text>
  <text x="462" y="117" text-anchor="middle" font-family="Segoe UI, Arial" font-size="11" fill="#475569">Lãnh đạo ký duyệt</text>
  <path d="M535 102 L565 102" stroke="#64748b" stroke-width="2"/>
  <rect x="570" y="65" width="160" height="75" rx="6" fill="#dcfce7" stroke="#16a34a" stroke-width="1.5"/>
  <text x="650" y="97" text-anchor="middle" font-family="Segoe UI, Arial" font-size="13" font-weight="bold" fill="#166534">4. Phát hành &amp; Lưu</text>
  <text x="650" y="117" text-anchor="middle" font-family="Segoe UI, Arial" font-size="11" fill="#475569">Cấp số &amp; lưu trữ PDF</text>
</svg>"##;

const SVG_VPN_IT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="760" height="180" viewBox="0 0 760 180">
  <rect width="760" height="180" fill="#f8fafc" rx="6" stroke="#cbd5e1"/>
  <text x="380" y="28" text-anchor="middle" font-family="Segoe UI, Arial" font-size="15" font-weight="bold" fill="#1e293b">MÔ HÌNH KẾT NỐI VPN NỘI BỘ VĂN PHÒNG</text>
  <rect x="40" y="60" width="160" height="80" rx="6" fill="#ffffff" stroke="#475569" stroke-width="1.5"/>
  <text x="120" y="95" text-anchor="middle" font-family="Segoe UI, Arial" font-size="13" font-weight="bold" fill="#1e293b">Laptop Nhân viên</text>
  <text x="120" y="116" text-anchor="middle" font-family="Segoe UI, Arial" font-size="11" fill="#64748b">Làm việc từ xa</text>
  <line x1="200" y1="100" x2="290" y2="100" stroke="#2563eb" stroke-width="2.5" stroke-dasharray="5,4"/>
  <rect x="290" y="60" width="180" height="80" rx="6" fill="#eff6ff" stroke="#2563eb" stroke-width="1.5"/>
  <text x="380" y="95" text-anchor="middle" font-family="Segoe UI, Arial" font-size="13" font-weight="bold" fill="#1d4ed8">VPN Gateway</text>
  <text x="380" y="116" text-anchor="middle" font-family="Segoe UI, Arial" font-size="11" fill="#475569">Xác thực tài khoản AD</text>
  <line x1="470" y1="100" x2="555" y2="100" stroke="#16a34a" stroke-width="2.5"/>
  <rect x="555" y="60" width="165" height="80" rx="6" fill="#dcfce7" stroke="#16a34a" stroke-width="1.5"/>
  <text x="637" y="95" text-anchor="middle" font-family="Segoe UI, Arial" font-size="13" font-weight="bold" fill="#166534">Mạng LAN Công ty</text>
  <text x="637" y="116" text-anchor="middle" font-family="Segoe UI, Arial" font-size="11" fill="#475569">NAS, ERP, KnowledgeHub</text>
</svg>"##;

const SVG_EXCEL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="760" height="200" viewBox="0 0 760 200">
  <rect width="760" height="200" fill="#f8fafc" rx="6" stroke="#cbd5e1"/>
  <text x="380" y="28" text-anchor="middle" font-family="Segoe UI, Arial" font-size="15" font-weight="bold" fill="#166534">MINH HỌA TRA CỨU DỮ LIỆU VỚI XLOOKUP / VLOOKUP</text>
  <rect x="45" y="50" width="300" height="125" fill="#ffffff" stroke="#cbd5e1"/>
  <rect x="45" y="50" width="300" height="28" fill="#dcfce7" stroke="#cbd5e1"/>
  <text x="105" y="69" text-anchor="middle" font-family="Segoe UI, Arial" font-size="12" font-weight="bold" fill="#166534">Mã NV (A)</text>
  <text x="245" y="69" text-anchor="middle" font-family="Segoe UI, Arial" font-size="12" font-weight="bold" fill="#166534">Phòng ban (B)</text>
  <text x="105" y="102" text-anchor="middle" font-family="Consolas, monospace" font-size="12" fill="#1e293b">NV001</text>
  <text x="245" y="102" text-anchor="middle" font-family="Segoe UI, Arial" font-size="12" fill="#1e293b">Kế toán</text>
  <text x="105" y="132" text-anchor="middle" font-family="Consolas, monospace" font-size="12" fill="#1e293b">NV002</text>
  <text x="245" y="132" text-anchor="middle" font-family="Segoe UI, Arial" font-size="12" fill="#1e293b">Hành chính</text>
  <text x="105" y="160" text-anchor="middle" font-family="Consolas, monospace" font-size="12" fill="#1e293b">NV003</text>
  <text x="245" y="160" text-anchor="middle" font-family="Segoe UI, Arial" font-size="12" fill="#1e293b">Kỹ thuật IT</text>
  <path d="M355 112 L420 112" stroke="#2563eb" stroke-width="2"/>
  <rect x="425" y="65" width="290" height="95" rx="6" fill="#eff6ff" stroke="#2563eb"/>
  <text x="570" y="92" text-anchor="middle" font-family="Segoe UI, Arial" font-size="12" font-weight="bold" fill="#1d4ed8">Công thức tại ô kết quả:</text>
  <text x="570" y="122" text-anchor="middle" font-family="Consolas, monospace" font-size="12" fill="#0f172a">=VLOOKUP("NV002", A2:B4, 2, FALSE)</text>
  <text x="570" y="144" text-anchor="middle" font-family="Segoe UI, Arial" font-size="12" fill="#166534">Kết quả trả về: Hành chính</text>
</svg>"##;

const SVG_LUU_TRU: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="760" height="160" viewBox="0 0 760 160">
  <rect width="760" height="160" fill="#f8fafc" rx="6" stroke="#cbd5e1"/>
  <text x="380" y="28" text-anchor="middle" font-family="Segoe UI, Arial" font-size="15" font-weight="bold" fill="#1e293b">CẤU TRÚC ĐẶT TÊN FILE VĂN BẢN CHUẨN</text>
  <rect x="55" y="55" width="650" height="50" rx="6" fill="#ffffff" stroke="#94a3b8"/>
  <text x="380" y="86" text-anchor="middle" font-family="Consolas, monospace" font-size="16" font-weight="bold" fill="#0f172a">YYYYMMDD _ LoaiVB _ SoHieu _ TrichYeuNgan .pdf</text>
  <text x="380" y="132" text-anchor="middle" font-family="Segoe UI, Arial" font-size="12" fill="#475569">Ví dụ: 20261203_CV_125-HC_HuongDanNghiLeTet.pdf (Không dấu, không khoảng trắng)</text>
</svg>"##;

pub async fn seed_sample_data_if_empty(pool: &SqlitePool, upload_dir: &Path) {
    let already_seeded: Option<String> =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'sample_seeded'")
            .fetch_optional(pool)
            .await
            .ok()
            .flatten();
    if already_seeded.is_some() {
        return;
    }

    let cat_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM categories")
        .fetch_one(pool)
        .await
        .unwrap_or(0);
    if cat_count > 0 {
        return;
    }

    // Write sample diagrams to uploads/
    let _ = std::fs::create_dir_all(upload_dir);
    let _ = std::fs::write(upload_dir.join("sample-cong-van.svg"), SVG_CONG_VAN);
    let _ = std::fs::write(upload_dir.join("sample-vpn-it.svg"), SVG_VPN_IT);
    let _ = std::fs::write(upload_dir.join("sample-excel.svg"), SVG_EXCEL);
    let _ = std::fs::write(upload_dir.join("sample-luu-tru.svg"), SVG_LUU_TRU);

    let cat1 = insert_cat(
        pool,
        "Công văn & Hành chính",
        "cong-van-hanh-chinh",
        "Quy trình soạn thảo, thể thức văn bản và lưu trữ công văn",
        1,
    )
    .await;
    let cat2 = insert_cat(
        pool,
        "Hướng dẫn IT",
        "huong-dan-it",
        "Tài liệu hỗ trợ kỹ thuật, mạng nội bộ, VPN và phần mềm văn phòng",
        2,
    )
    .await;
    let cat3 = insert_cat(
        pool,
        "Thủ thuật Excel",
        "thu-thuat-excel",
        "Các hàm thông dụng, PivotTable và mẫu báo cáo nhanh",
        3,
    )
    .await;

    if let Some(c1) = cat1 {
        insert_post(
            pool,
            c1,
            "Quy trình soạn thảo, trình ký và ban hành công văn",
            "quy-trinh-soan-thao-trinh-ky-cong-van",
            "Hướng dẫn các bước chuẩn hóa thể thức, kiểm tra văn thư, trình ký lãnh đạo và cấp số phát hành công văn nội bộ.",
            r#"<p>Tài liệu này quy định quy trình thống nhất khi soạn thảo và phát hành công văn, thông báo trong công ty.</p>
<p><img src="/uploads/sample-cong-van.svg" alt="Quy trình ban hành công văn"></p>
<h3>1. Quy chuẩn thể thức văn bản (tham khảo Nghị định 30/2020/NĐ-CP)</h3>
<ul>
  <li><strong>Font chữ:</strong> Times New Roman, màu đen.</li>
  <li><strong>Cỡ chữ:</strong> Nội dung chính 13–14pt; Quốc hiệu, Tiêu ngữ 12–13pt in đậm.</li>
  <li><strong>Căn lề:</strong> Trên 20mm, Dưới 20mm, Trái 30mm, Phải 15mm.</li>
</ul>
<h3>2. Bảng ký hiệu viết tắt loại văn bản</h3>
<table>
  <thead><tr><th>Loại văn bản</th><th>Ký hiệu</th><th>Ví dụ số hiệu</th></tr></thead>
  <tbody>
    <tr><td>Công văn</td><td>CV</td><td>125/CV-HC</td></tr>
    <tr><td>Quyết định</td><td>QĐ</td><td>42/QĐ-BGĐ</td></tr>
    <tr><td>Thông báo</td><td>TB</td><td>18/TB-NS</td></tr>
  </tbody>
</table>"#,
            &["cong-van", "hanh-chinh", "quy-trinh"],
        )
        .await;

        insert_post(
            pool,
            c1,
            "Quy tắc đặt tên file và lưu trữ hồ sơ văn bản điện tử",
            "quy-tac-dat-ten-file-luu-tru-ho-so",
            "Cách đặt tên file PDF/Word không dấu theo chuẩn ngày tháng để dễ tìm kiếm và tránh ghi đè nhầm phiên bản.",
            r#"<p>Để đồng bộ dữ liệu trên máy chủ dùng chung (NAS) và tránh lỗi font khi gửi email, toàn bộ văn bản lưu trữ cần tuân thủ quy tắc đặt tên dưới đây.</p>
<p><img src="/uploads/sample-luu-tru.svg" alt="Quy tắc đặt tên file"></p>
<h3>Lưu ý quan trọng</h3>
<ul>
  <li>Không sử dụng dấu tiếng Việt và các ký tự đặc biệt (<code>/ \ : * ? " &lt; &gt; |</code>).</li>
  <li>Luôn dùng định dạng ngày <code>YYYYMMDD</code> ở đầu tên file để tự động sắp xếp theo thời gian.</li>
  <li>Bản đã ký đóng dấu bắt buộc xuất ra file <code>.pdf</code> trước khi gửi đi.</li>
</ul>"#,
            &["hanh-chinh", "luu-tru"],
        )
        .await;
    }

    if let Some(c2) = cat2 {
        insert_post(
            pool,
            c2,
            "Hướng dẫn kết nối VPN và truy cập tài nguyên nội bộ từ xa",
            "huong-dan-ket-noi-vpn-noi-bo",
            "Các bước cài đặt VPN client, đăng nhập tài khoản nhân viên và kiểm tra kết nối khi làm việc tại nhà.",
            r#"<p>Khi làm việc bên ngoài văn phòng, bạn cần bật VPN để truy cập hệ thống NAS, phần mềm kế toán và trang KnowledgeHub nội bộ.</p>
<p><img src="/uploads/sample-vpn-it.svg" alt="Mô hình kết nối VPN"></p>
<h3>1. Các bước kết nối nhanh</h3>
<ol>
  <li>Mở ứng dụng <strong>WireGuard</strong> hoặc <strong>OpenVPN Connect</strong> trên Windows.</li>
  <li>Chọn cấu hình do bộ phận IT cấp và bấm <strong>Activate / Connect</strong>.</li>
  <li>Nhập tài khoản nhân viên (nếu được yêu cầu).</li>
</ol>
<h3>2. Lệnh kiểm tra kết nối trên Windows (CMD / PowerShell)</h3>
<pre class="ql-syntax">ping 192.168.1.10 -n 4
ipconfig /flushdns</pre>
<blockquote>Nếu không kết nối được, vui lòng chụp màn hình thông báo lỗi và gửi cho bộ phận IT Support.</blockquote>"#,
            &["it", "vpn", "mang-noi-bo"],
        )
        .await;
    }

    if let Some(c3) = cat3 {
        insert_post(
            pool,
            c3,
            "Tổng hợp hàm VLOOKUP, XLOOKUP và PivotTable cho báo cáo văn phòng",
            "ham-vlookup-xlookup-pivottable-excel",
            "Hướng dẫn sử dụng hàm tra cứu dữ liệu giữa các sheet và tổng hợp số liệu nhanh bằng PivotTable.",
            r#"<p>Trong công việc hành chính, kế toán và nhân sự, việc đối chiếu danh sách giữa nhiều bảng tính diễn ra hằng ngày. Dưới đây là cú pháp chuẩn dễ áp dụng nhất.</p>
<p><img src="/uploads/sample-excel.svg" alt="Minh họa VLOOKUP Excel"></p>
<h3>1. Công thức VLOOKUP cơ bản</h3>
<pre class="ql-syntax">=VLOOKUP(gia_tri_tim, bang_du_lieu, so_thu_tu_cot, FALSE)</pre>
<p><strong>Mẹo:</strong> Luôn dùng <code>FALSE</code> (hoặc <code>0</code>) ở tham số cuối để tìm kiếm chính xác tuyệt đối, và nhấn <code>F4</code> để cố định vùng dữ liệu (ví dụ <code>$A$2:$B$100</code>).</p>
<h3>2. Công thức XLOOKUP hiện đại (Excel 2021 / 365)</h3>
<pre class="ql-syntax">=XLOOKUP(A2, Sheet2!$A$2:$A$100, Sheet2!$C$2:$C$100, "Không tìm thấy")</pre>
<h3>3. Tạo PivotTable tổng hợp nhanh</h3>
<ul>
  <li>Chọn toàn bộ bảng dữ liệu có tiêu đề cột → nhấn <strong>Insert → PivotTable</strong>.</li>
  <li>Kéo trường phân loại (Phòng ban, Tháng) vào mục <strong>Rows</strong>, trường số liệu (Doanh thu, Số lượng) vào mục <strong>Values</strong>.</li>
</ul>"#,
            &["excel", "bao-cao", "huong-dan"],
        )
        .await;
    }

    if let Some(c2) = cat2 {
        insert_post(
            pool,
            c2,
            "Cẩm nang làm việc từ xa, xử lý văn bản và bảo mật dữ liệu văn phòng",
            "cam-nang-lam-viec-tu-xa-va-bao-mat-du-lieu",
            "Tài liệu hướng dẫn tổng hợp đầy đủ từ kết nối VPN, quy chuẩn lưu trữ công văn, xử lý báo cáo Excel đến sao lưu dữ liệu an toàn.",
            r#"<p>Tài liệu tổng hợp này dành cho nhân viên mới và toàn thể cán bộ văn phòng nhằm thống nhất quy trình làm việc trên môi trường số, đảm bảo tính liên tục và an toàn thông tin nội bộ.</p>
<h3>Phần 1: Thiết lập kết nối mạng nội bộ (VPN)</h3>
<p>Khi làm việc tại nhà hoặc đi công tác, mọi truy cập vào hệ thống tài liệu nội bộ đều phải đi qua kênh mã hóa VPN của công ty.</p>
<p><img src="/uploads/sample-vpn-it.svg" alt="Sơ đồ kết nối VPN"></p>
<p>Sau khi kết nối VPN thành công, bạn có thể kiểm tra kết nối tới máy chủ tài liệu bằng lệnh sau:</p>
<pre class="ql-syntax">ping 192.168.1.10 -n 4
nslookup knowledge.internal</pre>
<h3>Phần 2: Quy trình xử lý công văn &amp; văn bản hành chính</h3>
<p>Mọi văn bản phát hành chính thức cần tuân thủ đủ 4 bước kiểm duyệt trước khi gửi ra ngoài hoặc lưu trữ tập trung.</p>
<p><img src="/uploads/sample-cong-van.svg" alt="Quy trình công văn"></p>
<ul>
  <li><strong>Bước 1 (Soạn thảo):</strong> Sử dụng đúng mẫu tiêu chuẩn, kiểm tra chính tả và căn lề.</li>
  <li><strong>Bước 2 (Kiểm tra):</strong> Bộ phận văn thư rà soát thể thức, số hiệu và trích yếu.</li>
  <li><strong>Bước 3 (Trình ký &amp; Đóng dấu):</strong> Lãnh đạo ký duyệt bản cứng hoặc ký số.</li>
  <li><strong>Bước 4 (Phát hành &amp; Lưu trữ):</strong> Scan bản có dấu đỏ sang định dạng PDF để lưu trữ.</li>
</ul>
<h3>Phần 3: Chuẩn hóa đặt tên file trên máy chủ dùng chung</h3>
<p>Để tránh tình trạng thất lạc tài liệu hoặc ghi đè nhầm phiên bản khi nhiều người cùng làm việc trên một thư mục, tất cả file phải đặt tên theo cấu trúc thống nhất:</p>
<p><img src="/uploads/sample-luu-tru.svg" alt="Cấu trúc đặt tên file"></p>
<h3>Phần 4: Tổng hợp số liệu báo cáo bằng Excel</h3>
<p>Khi tổng hợp báo cáo tuần/tháng từ nhiều phòng ban, hãy ưu tiên sử dụng các hàm tra cứu chuẩn thay vì copy-paste thủ công để giảm thiểu sai sót.</p>
<p><img src="/uploads/sample-excel.svg" alt="Hàm tra cứu Excel"></p>
<table>
  <thead><tr><th>Tình huống</th><th>Hàm khuyên dùng</th><th>Ghi chú</th></tr></thead>
  <tbody>
    <tr><td>Tra cứu theo mã nhân viên</td><td>VLOOKUP / XLOOKUP</td><td>Luôn khóa vùng dữ liệu bằng F4</td></tr>
    <tr><td>Đếm theo điều kiện</td><td>COUNTIFS</td><td>Hỗ trợ nhiều điều kiện cùng lúc</td></tr>
    <tr><td>Tính tổng theo phòng ban</td><td>SUMIFS / PivotTable</td><td>Dễ dàng xoay bảng và lọc theo tháng</td></tr>
  </tbody>
</table>
<blockquote>Mọi vướng mắc về kỹ thuật, tài khoản VPN hoặc phân quyền thư mục dùng chung, vui lòng liên hệ trực tiếp bộ phận IT Support để được hỗ trợ kịp thời.</blockquote>"#,
            &["huong-dan", "it", "cong-van", "excel"],
        )
        .await;
    }

    let _ = sqlx::query(
        "INSERT OR IGNORE INTO settings (key, value) VALUES ('sample_seeded', '1')",
    )
    .execute(pool)
    .await;
}

async fn insert_cat(
    pool: &SqlitePool,
    name: &str,
    slug: &str,
    description: &str,
    sort_order: i64,
) -> Option<i64> {
    sqlx::query(
        "INSERT INTO categories (name, slug, description, sort_order) VALUES (?, ?, ?, ?)",
    )
    .bind(name)
    .bind(slug)
    .bind(description)
    .bind(sort_order)
    .execute(pool)
    .await
    .ok()
    .map(|r| r.last_insert_rowid())
}

async fn insert_post(
    pool: &SqlitePool,
    category_id: i64,
    title: &str,
    slug: &str,
    description: &str,
    content_html: &str,
    tags: &[&str],
) {
    let Ok(res) = sqlx::query(
        "INSERT INTO posts (category_id, title, slug, description, content_html, is_published)
         VALUES (?, ?, ?, ?, ?, 1)",
    )
    .bind(category_id)
    .bind(title)
    .bind(slug)
    .bind(description)
    .bind(content_html)
    .execute(pool)
    .await
    else {
        return;
    };

    let post_id = res.last_insert_rowid();
    for tag_name in tags {
        let tag_slug = crate::utils::slugify(tag_name);
        let _ = sqlx::query("INSERT OR IGNORE INTO tags (name, slug) VALUES (?, ?)")
            .bind(tag_name)
            .bind(&tag_slug)
            .execute(pool)
            .await;

        if let Ok(Some(row)) = sqlx::query("SELECT id FROM tags WHERE slug = ? LIMIT 1")
            .bind(&tag_slug)
            .fetch_optional(pool)
            .await
        {
            let tag_id: i64 = row.get("id");
            let _ = sqlx::query("INSERT OR IGNORE INTO post_tags (post_id, tag_id) VALUES (?, ?)")
                .bind(post_id)
                .bind(tag_id)
                .execute(pool)
                .await;
        }
    }
}
