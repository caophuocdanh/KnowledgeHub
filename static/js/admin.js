(function () {
  const alertBox = document.getElementById("adminAlert");
  const adminUserLabel = document.getElementById("adminUserLabel");
  const logoutBtn = document.getElementById("logoutBtn");

  let categories = [];
  let quill = null;

  function showAlert(msg, isError = false) {
    alertBox.textContent = msg;
    alertBox.className = `alert show ${isError ? "alert-error" : "alert-success"}`;
    setTimeout(() => {
      alertBox.classList.remove("show");
    }, 4000);
  }

  function escapeHtml(str) {
    return String(str || "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  // Init Quill WYSIWYG with custom image upload handler
  function initQuill() {
    quill = new Quill("#quillEditor", {
      theme: "snow",
      placeholder: "Nhập nội dung tài liệu, hướng dẫn...",
      modules: {
        toolbar: {
          container: [
            [{ header: [1, 2, 3, false] }],
            ["bold", "italic", "underline", "strike"],
            ["blockquote", "code-block"],
            [{ list: "ordered" }, { list: "bullet" }],
            ["link", "image"],
            ["clean"]
          ],
          handlers: {
            image: selectAndUploadImage
          }
        }
      }
    });

    // Auto-upload pasted or dropped images instead of embedding base64
    quill.root.addEventListener("paste", async (e) => {
      const items = e.clipboardData && e.clipboardData.items;
      if (!items) return;
      for (const item of items) {
        if (item.type && item.type.startsWith("image/")) {
          e.preventDefault();
          const file = item.getAsFile();
          if (file) await uploadImageFile(file);
          return;
        }
      }
    });

    quill.root.addEventListener("drop", async (e) => {
      const files = e.dataTransfer && e.dataTransfer.files;
      if (!files || !files.length) return;
      for (const file of files) {
        if (file.type && file.type.startsWith("image/")) {
          e.preventDefault();
          await uploadImageFile(file);
          return;
        }
      }
    });
  }

  async function uploadImageFile(file) {
    const fd = new FormData();
    fd.append("file", file);
    const res = await fetch("/api/admin/upload", {
      method: "POST",
      body: fd
    });
    const data = await res.json();
    if (!res.ok) {
      showAlert(data.message || "Lỗi upload ảnh", true);
      return;
    }
    const range = quill.getSelection(true) || { index: quill.getLength() };
    quill.insertEmbed(range.index, "image", data.url);
    quill.setSelection(range.index + 1);
  }

  function selectAndUploadImage() {
    const input = document.createElement("input");
    input.setAttribute("type", "file");
    input.setAttribute("accept", "image/*");
    input.click();
    input.onchange = async () => {
      const file = input.files && input.files[0];
      if (file) await uploadImageFile(file);
    };
  }

  // Theme toggle (shared kh_theme with public site)
  const themeBtn = document.getElementById("adminThemeToggle");
  function applyTheme(theme) {
    document.documentElement.setAttribute("data-theme", theme);
    localStorage.setItem("kh_theme", theme);
    if (themeBtn) themeBtn.textContent = theme === "dark" ? "Sáng" : "Tối";
  }
  applyTheme(localStorage.getItem("kh_theme") || "light");
  if (themeBtn) {
    themeBtn.addEventListener("click", () => {
      const cur = document.documentElement.getAttribute("data-theme") || "light";
      applyTheme(cur === "dark" ? "light" : "dark");
    });
  }

  // Mobile sidebar toggle
  const adminSidebar = document.getElementById("adminSidebar");
  const adminMobileMenuBtn = document.getElementById("adminMobileMenuBtn");
  if (adminMobileMenuBtn && adminSidebar) {
    adminMobileMenuBtn.addEventListener("click", () => {
      adminSidebar.classList.toggle("open");
    });
  }

  // Sidebar Navigation Tabs
  const tabTitles = {
    posts: "Quản lý bài viết",
    categories: "Quản lý danh mục",
    settings: "Cài đặt hệ thống"
  };
  document.querySelectorAll(".admin-nav-item").forEach((btn) => {
    btn.addEventListener("click", () => {
      document.querySelectorAll(".admin-nav-item").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      const target = btn.dataset.tab;
      document.getElementById("tab-posts").style.display = target === "posts" ? "block" : "none";
      document.getElementById("tab-categories").style.display = target === "categories" ? "block" : "none";
      document.getElementById("tab-settings").style.display = target === "settings" ? "block" : "none";
      document.getElementById("adminPageTitle").textContent = tabTitles[target] || "Quản trị";
      document.getElementById("newPostBtn").style.display = target === "posts" ? "inline-flex" : "none";
      if (adminSidebar) adminSidebar.classList.remove("open");
    });
  });

  // Auth check
  async function loadMe() {
    const res = await fetch("/api/admin/me");
    if (!res.ok) {
      window.location.href = "/admin/login";
      return;
    }
    const me = await res.json();
    adminUserLabel.textContent = `Xin chào, ${me.username}`;
  }

  logoutBtn.addEventListener("click", async () => {
    await fetch("/api/logout", { method: "POST" });
    window.location.href = "/admin/login";
  });

  // Categories
  async function loadCategories() {
    const res = await fetch("/api/admin/categories");
    if (!res.ok) return;
    categories = await res.json();

    const tbody = document.getElementById("catsTbody");
    if (!categories.length) {
      tbody.innerHTML = `<tr><td colspan="5" style="color:var(--text-muted);text-align:center;">Chưa có danh mục nào.</td></tr>`;
    } else {
      tbody.innerHTML = categories
        .map(
          (c) => `
          <tr>
            <td><strong>${escapeHtml(c.name)}</strong></td>
            <td><code>${escapeHtml(c.slug)}</code></td>
            <td>${c.post_count}</td>
            <td>${c.sort_order}</td>
            <td>
              <button class="btn btn-sm" onclick="editCategory(${c.id})">Sửa</button>
              <button class="btn btn-sm btn-danger" onclick="deleteCategory(${c.id})">Xóa</button>
            </td>
          </tr>`
        )
        .join("");
    }

    // Update category dropdowns in Posts tab
    const filterSel = document.getElementById("postCatFilter");
    const postCatSel = document.getElementById("postCategory");
    const prevFilter = filterSel.value;
    filterSel.innerHTML =
      `<option value="0">Tất cả danh mục</option>` +
      categories.map((c) => `<option value="${c.id}">${escapeHtml(c.name)}</option>`).join("");
    filterSel.value = prevFilter || "0";

    postCatSel.innerHTML = categories
      .map((c) => `<option value="${c.id}">${escapeHtml(c.name)}</option>`)
      .join("");

    document.getElementById("statTotalCats").textContent = categories.length;
    document.getElementById("navCatsCount").textContent = categories.length;
  }

  window.editCategory = function (id) {
    const c = categories.find((x) => x.id === id);
    if (!c) return;
    document.getElementById("editCatId").value = c.id;
    document.getElementById("catName").value = c.name;
    document.getElementById("catSlug").value = c.slug;
    document.getElementById("catDesc").value = c.description;
    document.getElementById("catOrder").value = c.sort_order;
    document.getElementById("catFormTitle").textContent = "Sửa danh mục";
    document.getElementById("catResetBtn").style.display = "inline-flex";
  };

  window.deleteCategory = async function (id) {
    if (!confirm("Bạn chắc chắn muốn xóa danh mục này?")) return;
    const res = await fetch(`/api/admin/categories/${id}`, { method: "DELETE" });
    const data = await res.json();
    if (!res.ok) {
      showAlert(data.message || "Không thể xóa danh mục", true);
      return;
    }
    showAlert("Đã xóa danh mục.");
    await loadCategories();
  };

  function resetCatForm() {
    document.getElementById("editCatId").value = "";
    document.getElementById("catForm").reset();
    document.getElementById("catOrder").value = "0";
    document.getElementById("catFormTitle").textContent = "Thêm danh mục";
    document.getElementById("catResetBtn").style.display = "none";
  }

  document.getElementById("catResetBtn").addEventListener("click", resetCatForm);

  document.getElementById("catForm").addEventListener("submit", async (e) => {
    e.preventDefault();
    const id = document.getElementById("editCatId").value;
    const payload = {
      name: document.getElementById("catName").value,
      slug: document.getElementById("catSlug").value,
      description: document.getElementById("catDesc").value,
      sort_order: parseInt(document.getElementById("catOrder").value || "0", 10)
    };
    const url = id ? `/api/admin/categories/${id}` : "/api/admin/categories";
    const method = id ? "PUT" : "POST";
    const res = await fetch(url, {
      method,
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload)
    });
    const data = await res.json();
    if (!res.ok) {
      showAlert(data.message || "Lỗi lưu danh mục", true);
      return;
    }
    showAlert(id ? "Đã cập nhật danh mục." : "Đã thêm danh mục mới.");
    resetCatForm();
    await loadCategories();
  });

  // Posts
  async function loadPosts() {
    const q = document.getElementById("postSearch").value.trim();
    const catId = document.getElementById("postCatFilter").value || "0";
    const qs = new URLSearchParams({ q, category_id: catId });
    const res = await fetch(`/api/admin/posts?${qs.toString()}`);
    if (!res.ok) return;
    const list = await res.json();
    if (!q && catId === "0") {
      const pubCount = list.filter((p) => p.is_published).length;
      const draftCount = list.length - pubCount;
      document.getElementById("statTotalPosts").textContent = list.length;
      document.getElementById("statPubPosts").textContent = pubCount;
      document.getElementById("statDraftPosts").textContent = draftCount;
      document.getElementById("navPostsCount").textContent = list.length;
    }
    const tbody = document.getElementById("postsTbody");
    if (!list.length) {
      tbody.innerHTML = `<tr><td colspan="5" style="color:var(--text-muted);text-align:center;">Chưa có bài viết nào.</td></tr>`;
      return;
    }
    tbody.innerHTML = list
      .map(
        (p) => `
        <tr>
          <td>
            <a href="/${escapeHtml(p.category_slug)}/${escapeHtml(p.slug)}" target="_blank" style="font-weight:600;color:var(--text);">${escapeHtml(p.title)}</a>
            <div style="font-size:12px;color:var(--text-muted);">/${escapeHtml(p.category_slug)}/${escapeHtml(p.slug)}</div>
          </td>
          <td>${escapeHtml(p.category_name)}</td>
          <td>
            <span class="status-pill ${p.is_published ? "status-pub" : "status-draft"}">
              ${p.is_published ? "Xuất bản" : "Nháp"}
            </span>
          </td>
          <td style="font-size:13px;color:var(--text-muted);">${escapeHtml(p.updated_at.slice(0, 10))}</td>
          <td style="white-space:nowrap;">
            <a class="btn btn-sm" href="/${escapeHtml(p.category_slug)}/${escapeHtml(p.slug)}" target="_blank">Xem</a>
            <button class="btn btn-sm" onclick="editPost(${p.id})">Sửa</button>
            <button class="btn btn-sm btn-danger" onclick="deletePost(${p.id})">Xóa</button>
          </td>
        </tr>`
      )
      .join("");
  }

  function showEditor(isEdit) {
    document.getElementById("postListView").style.display = "none";
    document.getElementById("postEditorView").style.display = "block";
    document.getElementById("editorTitle").textContent = isEdit ? "Chỉnh sửa bài viết" : "Viết bài mới";
  }

  function hideEditor() {
    document.getElementById("postEditorView").style.display = "none";
    document.getElementById("postListView").style.display = "block";
  }

  document.getElementById("newPostBtn").addEventListener("click", () => {
    if (!categories.length) {
      showAlert("Hãy tạo ít nhất 1 danh mục (Category) trước khi viết bài.", true);
      return;
    }
    document.getElementById("editPostId").value = "";
    document.getElementById("postForm").reset();
    document.getElementById("postPublished").checked = true;
    quill.root.innerHTML = "";
    showEditor(false);
  });

  document.getElementById("cancelEditBtn").addEventListener("click", hideEditor);
  document.getElementById("cancelEditBtn2").addEventListener("click", hideEditor);

  window.editPost = async function (id) {
    const res = await fetch(`/api/admin/posts/${id}`);
    if (!res.ok) {
      showAlert("Không thể tải bài viết", true);
      return;
    }
    const p = await res.json();
    document.getElementById("editPostId").value = p.id;
    document.getElementById("postTitle").value = p.title;
    document.getElementById("postCategory").value = p.category_id;
    document.getElementById("postSlug").value = p.slug;
    document.getElementById("postTags").value = (p.tags || []).join(", ");
    document.getElementById("postDesc").value = p.description;
    document.getElementById("postPublished").checked = p.is_published;
    quill.root.innerHTML = p.content_html || "";
    showEditor(true);
  };

  window.deletePost = async function (id) {
    if (!confirm("Bạn chắc chắn muốn xóa bài viết này?")) return;
    const res = await fetch(`/api/admin/posts/${id}`, { method: "DELETE" });
    if (!res.ok) {
      showAlert("Không thể xóa bài viết", true);
      return;
    }
    showAlert("Đã xóa bài viết.");
    await loadPosts();
    await loadCategories();
  };

  document.getElementById("postForm").addEventListener("submit", async (e) => {
    e.preventDefault();
    const id = document.getElementById("editPostId").value;
    const tagsRaw = document.getElementById("postTags").value;
    const tags = tagsRaw
      .split(",")
      .map((t) => t.trim())
      .filter(Boolean);

    const payload = {
      category_id: parseInt(document.getElementById("postCategory").value, 10),
      title: document.getElementById("postTitle").value,
      slug: document.getElementById("postSlug").value,
      description: document.getElementById("postDesc").value,
      content_html: quill.root.innerHTML,
      is_published: document.getElementById("postPublished").checked,
      tags
    };

    const url = id ? `/api/admin/posts/${id}` : "/api/admin/posts";
    const method = id ? "PUT" : "POST";
    const res = await fetch(url, {
      method,
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload)
    });
    const data = await res.json();
    if (!res.ok) {
      showAlert(data.message || "Lỗi lưu bài viết", true);
      return;
    }
    showAlert("Đã lưu bài viết thành công!");
    hideEditor();
    await loadPosts();
    await loadCategories();
  });

  document.getElementById("postSearch").addEventListener("input", () => {
    loadPosts();
  });
  document.getElementById("postCatFilter").addEventListener("change", () => {
    loadPosts();
  });

  // Settings
  async function loadSettings() {
    const res = await fetch("/api/admin/settings");
    if (!res.ok) return;
    const s = await res.json();
    document.getElementById("postsPerPage").value = s.posts_per_page;
  }

  document.getElementById("settingsForm").addEventListener("submit", async (e) => {
    e.preventDefault();
    const val = parseInt(document.getElementById("postsPerPage").value, 10);
    const res = await fetch("/api/admin/settings", {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ posts_per_page: val })
    });
    const data = await res.json();
    if (!res.ok) {
      showAlert(data.message || "Lỗi lưu cài đặt", true);
      return;
    }
    showAlert("Đã lưu cài đặt phân trang!");
  });

  // Boot
  initQuill();
  loadMe().then(async () => {
    await loadCategories();
    await loadPosts();
    await loadSettings();
    const params = new URLSearchParams(window.location.search);
    const editId = params.get("edit");
    if (editId) {
      const idNum = parseInt(editId, 10);
      if (idNum) {
        await window.editPost(idNum);
        history.replaceState(null, "", "/admin");
      }
    }
  });
})();
