(function () {
  const alertBox = document.getElementById("adminAlert");
  const adminUserLabel = document.getElementById("adminUserLabel");
  const logoutBtn = document.getElementById("logoutBtn");

  let categories = [];
  let quill = null;
  let aiBusy = false;
  let aiAbortController = null;
  let aiUndoStack = [];
  let aiOutlineSections = [];
  let aiPendingOutput = null;
  let activeEditorJobId = null;
  let aiJobsPollTimer = null;
  let aiJobsCache = [];
  let aiSettingsState = {
    posts_per_page: 15,
    ai_model: "gemini-3.8-flash",
    ai_system_tone: "",
    gemini_key_count: 0,
    gemini_keys_masked: []
  };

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
  function switchAdminTab(target) {
    document.querySelectorAll(".admin-nav-item").forEach((b) => {
      b.classList.toggle("active", b.dataset.tab === target);
    });
    document.getElementById("tab-posts").style.display = target === "posts" ? "block" : "none";
    document.getElementById("tab-categories").style.display = target === "categories" ? "block" : "none";
    document.getElementById("tab-settings").style.display = target === "settings" ? "block" : "none";
    document.getElementById("adminPageTitle").textContent = tabTitles[target] || "Quản trị";
    document.getElementById("newPostBtn").style.display = target === "posts" ? "inline-flex" : "none";
    if (adminSidebar) adminSidebar.classList.remove("open");
  }

  document.querySelectorAll(".admin-nav-item").forEach((btn) => {
    btn.addEventListener("click", () => switchAdminTab(btn.dataset.tab));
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
              <button type="button" class="btn btn-sm" data-edit-cat="${c.id}">Sửa</button>
              <button type="button" class="btn btn-sm btn-danger" data-delete-cat="${c.id}">Xóa</button>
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
            <button type="button" class="btn btn-sm" data-edit-post="${p.id}">Sửa</button>
            <button type="button" class="btn btn-sm btn-danger" data-delete-post="${p.id}">Xóa</button>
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

  function setQuillHtml(html) {
    const clean = html || "";
    if (!clean.trim()) {
      quill.setText("");
      return;
    }
    const delta = quill.clipboard.convert({ html: clean });
    quill.setContents(delta, "user");
  }

  function updateUndoBtn() {
    const btn = document.getElementById("aiUndoBtn");
    if (!btn) return;
    btn.disabled = aiUndoStack.length === 0;
    btn.textContent = `Hoàn tác AI (${aiUndoStack.length})`;
  }

  function renderOutlineBox() {
    const box = document.getElementById("aiOutlineBox");
    const list = document.getElementById("aiOutlineList");
    if (!box || !list) return;
    if (!aiOutlineSections.length) {
      box.style.display = "none";
      list.innerHTML = "";
      return;
    }
    box.style.display = "block";
    list.innerHTML = aiOutlineSections
      .map(
        (sec, idx) => `
        <div class="ai-outline-item">
          <input type="text" class="form-control" data-outline-heading="${idx}" value="${escapeHtml(sec.heading)}" placeholder="Tên mục H2 #${idx + 1}">
          <input type="text" class="form-control" data-outline-points="${idx}" value="${escapeHtml((sec.key_points || []).join("; "))}" placeholder="Các ý chính (cách nhau dấu ;)">
          <button type="button" class="btn btn-sm btn-danger" data-outline-del="${idx}">Xóa</button>
        </div>`
      )
      .join("");
  }

  function hidePreviewBox() {
    aiPendingOutput = null;
    const box = document.getElementById("aiPreviewBox");
    if (box) box.style.display = "none";
  }

  function resetAiStudioForEditor() {
    if (aiAbortController) {
      aiAbortController.abort();
      aiAbortController = null;
    }
    activeEditorJobId = null;
    setAiBusy(false);
    aiUndoStack = [];
    aiOutlineSections = [];
    renderOutlineBox();
    hidePreviewBox();
    updateUndoBtn();
    document.getElementById("aiTopicInput").value = "";
    document.getElementById("aiTargetAudience").value = "";
    document.getElementById("aiWriteExtra").value = "";
    document.getElementById("aiSampleInput").value = "";
    document.getElementById("aiReviseInstruction").value = "";
    document.getElementById("aiSelInstruction").value = "";
    updateAiStudioMeta();
  }

  document.getElementById("newPostBtn").addEventListener("click", () => {
    if (!categories.length) {
      showAlert("Hãy tạo ít nhất 1 danh mục (Category) trước khi viết bài.", true);
      return;
    }
    document.getElementById("editPostId").value = "";
    document.getElementById("postForm").reset();
    document.getElementById("postPublished").checked = true;
    quill.setText("");
    resetAiStudioForEditor();
    setAiStudioOpen(true);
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
    setQuillHtml(p.content_html || "");
    resetAiStudioForEditor();
    setAiStudioOpen(false);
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

  // Settings & AI Configuration (.env Keys + Gemini)
  function renderAiKeys(keys) {
    const listEl = document.getElementById("aiKeysList");
    const countEl = document.getElementById("aiKeyCountLabel");
    countEl.textContent = keys.length;
    if (!keys.length) {
      listEl.innerHTML = `<div class="ai-key-empty">Chưa có Gemini API Key nào trong tệp <code>.env</code>. Hãy import bên dưới để dùng trợ lý AI.</div>`;
      return;
    }
    listEl.innerHTML = keys
      .map(
        (k) => `
        <div class="ai-key-row">
          <div><strong>Key #${k.index + 1}:</strong> <code>${escapeHtml(k.masked)}</code></div>
          <button type="button" class="btn btn-sm btn-danger" data-delete-ai-key="${k.index}">Xóa</button>
        </div>`
      )
      .join("");
  }

  function updateAiStudioMeta() {
    const metaEl = document.getElementById("aiStudioMeta");
    const goBtn = document.getElementById("aiGoSettingsBtn");
    if (!metaEl) return;
    const count = aiSettingsState.gemini_key_count || 0;
    const model = aiSettingsState.ai_model || "gemini-3.8-flash";
    if (count > 0) {
      metaEl.textContent = `Model: ${model} • Đã nạp ${count} API key từ .env`;
      if (goBtn) goBtn.style.display = "none";
    } else {
      metaEl.textContent = `Model: ${model} • Chưa có API key trong .env`;
      if (goBtn) goBtn.style.display = "inline-flex";
    }
  }

  function populateSelectWithCustom(selectId, customInputId, models, currentValue) {
    const sel = document.getElementById(selectId);
    const customInput = document.getElementById(customInputId);
    if (!sel || !customInput) return;

    const options = (models || []).map((m) => {
      const tag = m.is_recommended ? " ★" : "";
      return `<option value="${escapeHtml(m.id)}">${escapeHtml(m.id)}${tag} — ${escapeHtml(m.display_name)}</option>`;
    });
    options.push(`<option value="__custom__">Nhập ID model khác...</option>`);
    sel.innerHTML = options.join("");

    const matched = (models || []).some((m) => m.id === currentValue);
    if (matched) {
      sel.value = currentValue;
      customInput.style.display = "none";
      customInput.value = "";
    } else if (currentValue) {
      sel.value = "__custom__";
      customInput.style.display = "block";
      customInput.value = currentValue;
    } else if (models && models.length) {
      sel.value = models[0].id;
      customInput.style.display = "none";
    }
  }

  function populateModelSelects(textModels, noteText) {
    populateSelectWithCustom(
      "aiModelSelect",
      "aiModelCustom",
      textModels || [],
      aiSettingsState.ai_model
    );
    const noteEl = document.getElementById("aiModelsNote");
    if (noteEl && noteText) noteEl.textContent = noteText;
  }

  async function loadAiModels() {
    const res = await fetch("/api/admin/ai/models");
    if (!res.ok) return;
    const data = await res.json();
    populateModelSelects(data.models || [], data.note || "");
  }

  async function loadSettings() {
    const res = await fetch("/api/admin/settings");
    if (!res.ok) return;
    const s = await res.json();
    aiSettingsState = s;
    document.getElementById("postsPerPage").value = s.posts_per_page;
    document.getElementById("aiSystemTone").value = s.ai_system_tone || "";
    renderAiKeys(s.gemini_keys_masked || []);
    updateAiStudioMeta();
    await loadAiModels();
  }

  function getSelectedValueOrCustom(selectId, customInputId, fallback) {
    const sel = document.getElementById(selectId);
    const customInput = document.getElementById(customInputId);
    if (sel.value === "__custom__") {
      return customInput.value.trim() || fallback;
    }
    return sel.value || fallback;
  }

  document.getElementById("aiModelSelect").addEventListener("change", (e) => {
    document.getElementById("aiModelCustom").style.display =
      e.target.value === "__custom__" ? "block" : "none";
  });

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
    aiSettingsState.posts_per_page = val;
    showAlert("Đã lưu cài đặt phân trang!");
  });

  document.getElementById("aiConfigForm").addEventListener("submit", async (e) => {
    e.preventDefault();
    const postsPerPage = parseInt(document.getElementById("postsPerPage").value || "15", 10);
    const aiModel = getSelectedValueOrCustom("aiModelSelect", "aiModelCustom", "gemini-3.8-flash");
    const aiTone = document.getElementById("aiSystemTone").value;
    const res = await fetch("/api/admin/settings", {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        posts_per_page: postsPerPage,
        ai_model: aiModel,
        ai_system_tone: aiTone
      })
    });
    const data = await res.json();
    if (!res.ok) {
      showAlert(data.message || "Lỗi lưu cấu hình AI", true);
      return;
    }
    aiSettingsState.ai_model = aiModel;
    aiSettingsState.ai_system_tone = aiTone;
    updateAiStudioMeta();
    showAlert("Đã lưu cấu hình Model & Giọng văn AI!");
  });

  document.getElementById("aiPickEnvFileBtn").addEventListener("click", () => {
    document.getElementById("aiKeysFileInput").click();
  });

  document.getElementById("aiKeysFileInput").addEventListener("change", (e) => {
    const file = e.target.files && e.target.files[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      document.getElementById("aiKeysImportInput").value = String(reader.result || "");
      showAlert(`Đã nạp nội dung từ tệp ${file.name}. Bấm "Import & Lưu vào .env" để lưu.`);
    };
    reader.readAsText(file);
    e.target.value = "";
  });

  document.getElementById("aiImportKeysBtn").addEventListener("click", async () => {
    const rawText = document.getElementById("aiKeysImportInput").value;
    const mode = document.getElementById("aiImportMode").value;
    if (!rawText.trim()) {
      showAlert("Hãy dán API Key hoặc chọn tệp .env trước khi import.", true);
      return;
    }
    const res = await fetch("/api/admin/ai/keys/import", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ raw_text: rawText, mode })
    });
    const data = await res.json();
    if (!res.ok) {
      showAlert(data.message || "Lỗi import API key", true);
      return;
    }
    document.getElementById("aiKeysImportInput").value = "";
    aiSettingsState.gemini_key_count = data.key_count;
    aiSettingsState.gemini_keys_masked = data.keys;
    renderAiKeys(data.keys || []);
    updateAiStudioMeta();
    showAlert(data.message || "Đã import API key vào .env!");
    await loadAiModels();
  });

  window.deleteAiKey = async function (index) {
    if (!confirm(`Xóa API Key #${index + 1} khỏi .env?`)) return;
    const res = await fetch(`/api/admin/ai/keys/${index}`, { method: "DELETE" });
    const data = await res.json();
    if (!res.ok) {
      showAlert(data.message || "Không thể xóa API key", true);
      return;
    }
    aiSettingsState.gemini_key_count = data.key_count;
    aiSettingsState.gemini_keys_masked = data.keys;
    renderAiKeys(data.keys || []);
    updateAiStudioMeta();
    showAlert("Đã xóa API key khỏi .env.");
  };

  document.getElementById("aiClearKeysBtn").addEventListener("click", async () => {
    if (!aiSettingsState.gemini_key_count) return;
    if (!confirm("Xóa toàn bộ Gemini API Keys khỏi .env?")) return;
    const res = await fetch("/api/admin/ai/keys", { method: "DELETE" });
    const data = await res.json();
    if (!res.ok) {
      showAlert(data.message || "Không thể xóa danh sách key", true);
      return;
    }
    aiSettingsState.gemini_key_count = 0;
    aiSettingsState.gemini_keys_masked = [];
    renderAiKeys([]);
    updateAiStudioMeta();
    document.getElementById("aiTestResults").style.display = "none";
    showAlert("Đã xóa toàn bộ API keys.");
  });

  document.getElementById("aiRefreshModelsBtn").addEventListener("click", async () => {
    await loadAiModels();
    showAlert("Đã làm mới danh sách model Gemini.");
  });

  document.getElementById("aiTestKeysBtn").addEventListener("click", async () => {
    const outBox = document.getElementById("aiTestResults");
    outBox.style.display = "flex";
    outBox.innerHTML = `<span>Đang kiểm tra kết nối tới Google Gemini API...</span>`;
    const res = await fetch("/api/admin/ai/test", { method: "POST" });
    const data = await res.json();
    if (!res.ok) {
      outBox.innerHTML = `<span style="color:var(--danger);">${escapeHtml(data.message || "Kiểm tra thất bại")}</span>`;
      return;
    }
    outBox.innerHTML = (data.results || [])
      .map(
        (r) => `
        <div style="color:${r.ok ? "var(--success)" : "var(--danger)"};">
          <strong>Key #${r.index + 1} (${escapeHtml(r.masked)}):</strong> ${escapeHtml(r.message)}
        </div>`
      )
      .join("");
    if (data.models && data.models.length) {
      aiSettingsState.ai_model = getSelectedValueOrCustom("aiModelSelect", "aiModelCustom", "gemini-3.8-flash");
      populateModelSelects(data.models, "Đã đồng bộ model từ Google Gemini API.");
    }
  });

  // AI Writing & Revision Assistant (Post Editor)
  function setAiStudioOpen(open) {
    const body = document.getElementById("aiStudioBody");
    const btn = document.getElementById("aiTogglePanelBtn");
    if (!body || !btn) return;
    body.style.display = open ? "block" : "none";
    btn.textContent = open ? "Thu gọn" : "Mở rộng";
  }

  document.getElementById("aiTogglePanelBtn").addEventListener("click", () => {
    const body = document.getElementById("aiStudioBody");
    setAiStudioOpen(body.style.display === "none");
  });

  document.getElementById("aiGoSettingsBtn").addEventListener("click", () => {
    switchAdminTab("settings");
  });

  document.querySelectorAll(".ai-mode-tab").forEach((tab) => {
    tab.addEventListener("click", () => {
      const target = tab.dataset.aiTab || "write";
      document.querySelectorAll(".ai-mode-tab").forEach((t) => {
        t.classList.toggle("active", t === tab);
      });
      document.getElementById("aiTabWrite").style.display = target === "write" ? "block" : "none";
      document.getElementById("aiTabRevise").style.display = target === "revise" ? "block" : "none";
      if (target === "revise" && !document.getElementById("aiSampleInput").value.trim() && quill.getText().trim()) {
        document.getElementById("aiSampleInput").value = quill.root.innerHTML;
      }
    });
  });

  document.getElementById("aiLoadFromEditorBtn").addEventListener("click", () => {
    if (!quill.getText().trim() && !quill.root.querySelector("img")) {
      showAlert("Trình soạn thảo hiện đang trống.", true);
      return;
    }
    document.getElementById("aiSampleInput").value = quill.root.innerHTML;
    showAlert("Đã nạp nội dung đang soạn vào khung bài mẫu.");
  });

  function setAiBusy(busy, message) {
    aiBusy = busy;
    const outlineBtn = document.getElementById("aiOutlineBtn");
    const writeBtn = document.getElementById("aiWriteBtn");
    const reviseBtn = document.getElementById("aiReviseBtn");
    const metaBtn = document.getElementById("aiMetaBtn");
    const cancelBtn = document.getElementById("aiCancelBtn");
    const banner = document.getElementById("aiStatusBanner");
    const statusText = document.getElementById("aiStatusText");
    if (outlineBtn) outlineBtn.disabled = busy;
    if (writeBtn) writeBtn.disabled = busy;
    if (reviseBtn) reviseBtn.disabled = busy;
    if (metaBtn) metaBtn.disabled = busy;
    document.querySelectorAll("[data-ai-sel]").forEach((b) => {
      b.disabled = busy;
    });
    if (cancelBtn) cancelBtn.style.display = busy ? "inline-flex" : "none";
    if (banner) banner.style.display = busy ? "inline-flex" : "none";
    if (statusText && message) statusText.textContent = message;
  }

  document.getElementById("aiCancelBtn").addEventListener("click", () => {
    if (aiAbortController) {
      aiAbortController.abort();
      aiAbortController = null;
    }
    setAiBusy(false);
    showAlert("Đã hủy yêu cầu AI.");
  });

  function saveAiSnapshot() {
    aiUndoStack.push({
      title: document.getElementById("postTitle").value,
      slug: document.getElementById("postSlug").value,
      description: document.getElementById("postDesc").value,
      tags: document.getElementById("postTags").value,
      html: quill.root.innerHTML
    });
    if (aiUndoStack.length > 5) {
      aiUndoStack.shift();
    }
    updateUndoBtn();
  }

  document.getElementById("aiUndoBtn").addEventListener("click", () => {
    const snap = aiUndoStack.pop();
    if (!snap) return;
    document.getElementById("postTitle").value = snap.title;
    document.getElementById("postSlug").value = snap.slug;
    document.getElementById("postDesc").value = snap.description;
    document.getElementById("postTags").value = snap.tags;
    setQuillHtml(snap.html);
    updateUndoBtn();
    showAlert("Đã hoàn tác về trạng thái trước khi chạy AI.");
  });

  function applyAiOutput(out) {
    saveAiSnapshot();
    if (out.title) document.getElementById("postTitle").value = out.title;
    if (out.description) document.getElementById("postDesc").value = out.description;
    if (Array.isArray(out.tags)) {
      document.getElementById("postTags").value = out.tags.join(", ");
    }
    if (typeof out.content_html === "string") {
      setQuillHtml(out.content_html);
    }
  }

  function showPreviewOrApply(out, doneMessage) {
    const usePreview = document.getElementById("aiPreviewMode").checked;
    if (!usePreview) {
      applyAiOutput(out);
      showAlert(doneMessage);
      return;
    }

    aiPendingOutput = out;
    const box = document.getElementById("aiPreviewBox");
    const metaEl = document.getElementById("aiPreviewMeta");
    const statsEl = document.getElementById("aiPreviewStats");
    const srcEl = document.getElementById("aiPreviewSources");
    const contentEl = document.getElementById("aiPreviewContent");

    const tmp = document.createElement("div");
    tmp.innerHTML = out.content_html || "";
    const words = (tmp.innerText || tmp.textContent || "").trim().split(/\s+/).filter(Boolean).length;
    statsEl.textContent = `(${out.model_used} • ~${words} từ${out.svg_url ? " • có sơ đồ SVG" : ""})`;

    metaEl.innerHTML = `
      <div><strong>Tiêu đề:</strong> ${escapeHtml(out.title || "(Không đổi)")}</div>
      <div><strong>Mô tả:</strong> ${escapeHtml(out.description || "")}</div>
      <div><strong>Tags:</strong> ${(out.tags || []).map((t) => `<code>#${escapeHtml(t)}</code>`).join(" ")}</div>
    `;

    const queries = Array.isArray(out.search_queries) ? out.search_queries : [];
    const sources = Array.isArray(out.sources) ? out.sources : [];
    const warnings = Array.isArray(out.warnings) ? out.warnings : [];
    if (queries.length || sources.length || warnings.length) {
      let sHtml = "";
      if (queries.length) {
        sHtml += `<div><strong>Truy vấn Google:</strong> ${queries.map((q) => `<code>${escapeHtml(q)}</code>`).join(" ")}</div>`;
      }
      if (sources.length) {
        sHtml += `<div><strong>Nguồn tham khảo (${sources.length}):</strong><ul class="ai-source-list">${sources
          .slice(0, 6)
          .map((s) => `<li><a href="${escapeHtml(s.url)}" target="_blank" rel="noopener noreferrer">${escapeHtml(s.title || s.url)}</a></li>`)
          .join("")}</ul></div>`;
      }
      if (warnings.length) {
        sHtml += `<div style="color:var(--danger);"><strong>Lưu ý:</strong> ${warnings.map(escapeHtml).join(" | ")}</div>`;
      }
      srcEl.innerHTML = sHtml;
      srcEl.style.display = "flex";
    } else {
      srcEl.style.display = "none";
      srcEl.innerHTML = "";
    }

    contentEl.innerHTML = out.content_html || "";
    box.style.display = "block";
    showAlert(`${doneMessage} Hãy xem trước bên dưới và bấm "Áp dụng vào bài viết".`);
  }

  document.getElementById("aiApplyPreviewBtn").addEventListener("click", () => {
    if (!aiPendingOutput) return;
    applyAiOutput(aiPendingOutput);
    hidePreviewBox();
    showAlert("Đã áp dụng kết quả AI vào trình soạn thảo!");
  });

  document.getElementById("aiDiscardPreviewBtn").addEventListener("click", () => {
    hidePreviewBox();
    showAlert("Đã bỏ qua bản xem trước.");
  });

  // Interactive Outline events
  document.getElementById("aiOutlineList").addEventListener("input", (e) => {
    const hIdx = e.target.getAttribute("data-outline-heading");
    if (hIdx !== null) {
      const i = parseInt(hIdx, 10);
      if (aiOutlineSections[i]) aiOutlineSections[i].heading = e.target.value;
      return;
    }
    const pIdx = e.target.getAttribute("data-outline-points");
    if (pIdx !== null) {
      const i = parseInt(pIdx, 10);
      if (aiOutlineSections[i]) {
        aiOutlineSections[i].key_points = e.target.value
          .split(";")
          .map((x) => x.trim())
          .filter(Boolean);
      }
    }
  });

  document.getElementById("aiOutlineList").addEventListener("click", (e) => {
    const delBtn = e.target.closest("[data-outline-del]");
    if (!delBtn) return;
    const i = parseInt(delBtn.dataset.outlineDel, 10);
    aiOutlineSections.splice(i, 1);
    renderOutlineBox();
  });

  document.getElementById("aiAddOutlineBtn").addEventListener("click", () => {
    aiOutlineSections.push({ heading: "Mục mới", key_points: ["Ý chính 1"] });
    renderOutlineBox();
  });

  document.getElementById("aiClearOutlineBtn").addEventListener("click", () => {
    aiOutlineSections = [];
    renderOutlineBox();
  });

  // Background AI Jobs Queue & Polling
  const aiJobsToggleBtn = document.getElementById("aiJobsToggleBtn");
  const aiJobsBadge = document.getElementById("aiJobsBadge");
  const aiJobsPanel = document.getElementById("aiJobsPanel");
  const aiJobsList = document.getElementById("aiJobsList");

  aiJobsToggleBtn.addEventListener("click", () => {
    const isHidden = aiJobsPanel.style.display === "none";
    aiJobsPanel.style.display = isHidden ? "block" : "none";
  });
  document.getElementById("aiJobsCloseBtn").addEventListener("click", () => {
    aiJobsPanel.style.display = "none";
  });

  function jobTypeLabel(t) {
    if (t === "write") return "Viết bài";
    if (t === "revise") return "Sửa bài";
    if (t === "outline") return "Dàn ý";
    return t;
  }

  function renderAiJobs(jobs) {
    aiJobsCache = jobs || [];
    const runningCount = aiJobsCache.filter((j) => j.status === "running").length;
    aiJobsBadge.textContent = runningCount > 0 ? `${runningCount} đang chạy` : String(aiJobsCache.length);
    aiJobsToggleBtn.style.display = aiJobsCache.length > 0 ? "inline-flex" : "none";

    if (!aiJobsCache.length) {
      aiJobsPanel.style.display = "none";
      aiJobsList.innerHTML = "";
      return;
    }

    aiJobsList.innerHTML = aiJobsCache
      .map((j) => {
        let pill = "";
        let actions = "";
        if (j.status === "running") {
          pill = `<span class="status-pill status-draft">Đang chạy...</span>`;
          actions = `<button type="button" class="btn btn-sm btn-danger" data-job-cancel="${escapeHtml(j.id)}">Hủy</button>`;
        } else if (j.status === "completed") {
          pill = `<span class="status-pill status-pub">Hoàn thành</span>`;
          actions = `
            <button type="button" class="btn btn-sm btn-primary" data-job-apply="${escapeHtml(j.id)}">Xem / Áp dụng</button>
            <button type="button" class="btn btn-sm" data-job-del="${escapeHtml(j.id)}" title="Xóa">×</button>`;
        } else if (j.status === "cancelled") {
          pill = `<span class="status-pill">Đã hủy</span>`;
          actions = `<button type="button" class="btn btn-sm" data-job-del="${escapeHtml(j.id)}" title="Xóa">×</button>`;
        } else {
          pill = `<span class="status-pill" style="color:var(--danger);">Lỗi</span>`;
          actions = `<button type="button" class="btn btn-sm" data-job-del="${escapeHtml(j.id)}" title="Xóa">×</button>`;
        }
        const errTxt = j.error_message
          ? `<div style="color:var(--danger);font-size:12px;width:100%;">${escapeHtml(j.error_message)}</div>`
          : "";
        return `
          <div class="ai-job-item">
            <div class="ai-job-info">
              ${pill}
              <strong>[${escapeHtml(jobTypeLabel(j.job_type))}]</strong>
              <span>${escapeHtml(j.label)}</span>
            </div>
            <div class="ai-job-actions">${actions}</div>
            ${errTxt}
          </div>`;
      })
      .join("");
  }

  async function applyCompletedJob(jobId) {
    const res = await fetch(`/api/admin/ai/jobs/${encodeURIComponent(jobId)}`);
    if (!res.ok) {
      showAlert("Không thể tải kết quả tác vụ AI", true);
      return;
    }
    const detail = await res.json();
    if (!detail.result) {
      showAlert("Tác vụ chưa có kết quả.", true);
      return;
    }

    // Ensure Posts tab and Editor view are visible if user navigated away
    switchAdminTab("posts");
    const editorVisible = document.getElementById("postEditorView").style.display !== "none";
    if (!editorVisible) {
      if (detail.target_post_id) {
        await window.editPost(detail.target_post_id);
      } else {
        document.getElementById("editPostId").value = "";
        document.getElementById("postForm").reset();
        document.getElementById("postPublished").checked = true;
        quill.setText("");
        resetAiStudioForEditor();
        showEditor(false);
      }
      setAiStudioOpen(true);
    }

    if (detail.job_type === "outline") {
      aiOutlineSections = Array.isArray(detail.result.sections) ? detail.result.sections : [];
      renderOutlineBox();
      if (!document.getElementById("postTitle").value.trim() && detail.result.title) {
        document.getElementById("postTitle").value = detail.result.title;
      }
      showAlert(`Đã nạp dàn ý gồm ${aiOutlineSections.length} mục!`);
    } else {
      showPreviewOrApply(detail.result, `AI (${detail.result.model_used}) đã hoàn thành!`);
    }
  }

  async function pollAiJobsOnce() {
    const res = await fetch("/api/admin/ai/jobs");
    if (!res.ok) return;
    const jobs = await res.json();
    renderAiJobs(jobs);

    if (activeEditorJobId) {
      const current = jobs.find((j) => j.id === activeEditorJobId);
      if (current && current.status !== "running") {
        const finishedId = activeEditorJobId;
        activeEditorJobId = null;
        if (current.status === "completed") {
          await applyCompletedJob(finishedId);
        } else if (current.status === "failed") {
          showAlert(current.error_message || "Tác vụ AI gặp lỗi", true);
        }
      }
    }

    const hasRunning = jobs.some((j) => j.status === "running");
    if (!hasRunning && aiJobsPollTimer) {
      clearInterval(aiJobsPollTimer);
      aiJobsPollTimer = null;
    }
  }

  function ensureAiJobsPolling() {
    if (!aiJobsPollTimer) {
      aiJobsPollTimer = setInterval(pollAiJobsOnce, 2000);
    }
  }

  async function startBackgroundAiJob(jobType, label, payload) {
    const targetPostIdRaw = document.getElementById("editPostId").value;
    const targetPostId = targetPostIdRaw ? parseInt(targetPostIdRaw, 10) : null;

    const res = await fetch("/api/admin/ai/jobs", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        job_type: jobType,
        target_post_id: targetPostId,
        label,
        payload
      })
    });
    const data = await res.json();
    if (!res.ok) {
      showAlert(data.message || "Không thể khởi chạy tác vụ AI", true);
      return null;
    }
    activeEditorJobId = data.job_id;
    aiJobsPanel.style.display = "block";
    await pollAiJobsOnce();
    ensureAiJobsPolling();
    showAlert("AI đang chạy nền! Bạn có thể làm việc khác, chuyển bài hoặc F5 mà không mất kết quả.");
    return data.job_id;
  }

  aiJobsList.addEventListener("click", async (e) => {
    const cancelBtn = e.target.closest("[data-job-cancel]");
    if (cancelBtn) {
      const id = cancelBtn.dataset.jobCancel;
      await fetch(`/api/admin/ai/jobs/${encodeURIComponent(id)}/cancel`, { method: "POST" });
      if (activeEditorJobId === id) activeEditorJobId = null;
      await pollAiJobsOnce();
      showAlert("Đã hủy tác vụ AI.");
      return;
    }
    const applyBtn = e.target.closest("[data-job-apply]");
    if (applyBtn) {
      await applyCompletedJob(applyBtn.dataset.jobApply);
      return;
    }
    const delBtn = e.target.closest("[data-job-del]");
    if (delBtn) {
      const id = delBtn.dataset.jobDel;
      await fetch(`/api/admin/ai/jobs/${encodeURIComponent(id)}`, { method: "DELETE" });
      await pollAiJobsOnce();
    }
  });

  document.getElementById("aiOutlineBtn").addEventListener("click", async () => {
    const topicOrSummary = document.getElementById("aiTopicInput").value.trim();
    if (!topicOrSummary) {
      showAlert("Vui lòng nhập chủ đề hoặc đoạn tóm tắt trước khi tạo dàn ý.", true);
      return;
    }
    const catSelect = document.getElementById("postCategory");
    const categoryName =
      catSelect.selectedIndex >= 0 ? catSelect.options[catSelect.selectedIndex].text : "";

    await startBackgroundAiJob("outline", topicOrSummary.slice(0, 60), {
      topic_or_summary: topicOrSummary,
      article_type: document.getElementById("aiArticleType").value,
      detail_level: document.getElementById("aiDetailLevel").value,
      target_audience: document.getElementById("aiTargetAudience").value.trim(),
      category_name: categoryName,
      extra_instruction: document.getElementById("aiWriteExtra").value.trim()
    });
  });

  document.getElementById("aiWriteBtn").addEventListener("click", async () => {
    const topicOrSummary = document.getElementById("aiTopicInput").value.trim();
    if (!topicOrSummary && !aiOutlineSections.length) {
      showAlert("Vui lòng nhập chủ đề hoặc đoạn tóm tắt trước khi tạo bài.", true);
      return;
    }

    const catSelect = document.getElementById("postCategory");
    const categoryName =
      catSelect.selectedIndex >= 0 ? catSelect.options[catSelect.selectedIndex].text : "";

    await startBackgroundAiJob("write", (topicOrSummary || "Bài viết theo dàn ý").slice(0, 60), {
      topic_or_summary: topicOrSummary,
      article_type: document.getElementById("aiArticleType").value,
      detail_level: document.getElementById("aiDetailLevel").value,
      target_audience: document.getElementById("aiTargetAudience").value.trim(),
      category_name: categoryName,
      extra_instruction: document.getElementById("aiWriteExtra").value.trim(),
      outline: aiOutlineSections,
      use_web_search: document.getElementById("aiUseWebSearch").checked,
      include_svg_diagram: document.getElementById("aiIncludeSvg").checked,
      include_checklist: document.getElementById("aiIncludeChecklist").checked
    });
  });

  document.getElementById("aiReviseBtn").addEventListener("click", async () => {
    let sampleHtml = document.getElementById("aiSampleInput").value.trim();
    if (!sampleHtml && quill.getText().trim()) {
      sampleHtml = quill.root.innerHTML;
      document.getElementById("aiSampleInput").value = sampleHtml;
    }
    if (!sampleHtml) {
      showAlert("Vui lòng nhập bài viết mẫu hoặc bấm 'Lấy nội dung đang soạn'.", true);
      return;
    }

    const sampleTitle = document.getElementById("postTitle").value.trim();
    await startBackgroundAiJob("revise", (sampleTitle || "Sửa bài viết mẫu").slice(0, 60), {
      sample_title: sampleTitle,
      sample_html: sampleHtml,
      revise_mode: document.getElementById("aiReviseMode").value,
      instruction: document.getElementById("aiReviseInstruction").value.trim()
    });
  });

  // Inline Selection Revise (Quill)
  document.querySelectorAll("[data-ai-sel]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (aiBusy) return;
      const range = quill.getSelection();
      if (!range || range.length === 0) {
        showAlert("Hãy bôi đen đoạn văn bản cần sửa trong khung soạn thảo trước.", true);
        return;
      }
      const selectedText = quill.getText(range.index, range.length).trim();
      if (!selectedText) {
        showAlert("Đoạn đang chọn không có văn bản.", true);
        return;
      }
      const action = btn.dataset.aiSel;
      const instruction = document.getElementById("aiSelInstruction").value.trim();
      if (action === "custom" && !instruction) {
        showAlert("Hãy nhập lệnh sửa cho đoạn đã chọn.", true);
        return;
      }

      aiAbortController = new AbortController();
      setAiBusy(true, "AI đang sửa đoạn văn đã bôi đen...");
      try {
        const res = await fetch("/api/admin/ai/revise-selection", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          signal: aiAbortController.signal,
          body: JSON.stringify({
            selected_text: selectedText,
            article_title: document.getElementById("postTitle").value.trim(),
            action,
            instruction
          })
        });
        const data = await res.json();
        if (!res.ok) {
          showAlert(data.message || "Lỗi sửa đoạn văn", true);
          return;
        }
        saveAiSnapshot();
        quill.deleteText(range.index, range.length, "user");
        quill.clipboard.dangerouslyPasteHTML(range.index, data.revised_html || "", "user");
        showAlert(`Đã sửa đoạn bôi đen bằng ${data.model_used}!`);
      } catch (err) {
        if (err.name !== "AbortError") {
          showAlert(`Lỗi kết nối tới server: ${err.message}`, true);
        }
      } finally {
        aiAbortController = null;
        setAiBusy(false);
      }
    });
  });

  // Quick Meta Generator (Title + Description + Tags)
  document.getElementById("aiMetaBtn").addEventListener("click", async () => {
    if (aiBusy) return;
    if (!quill.getText().trim() && !document.getElementById("postTitle").value.trim()) {
      showAlert("Hãy nhập nội dung bài viết trước khi sinh Tiêu đề/Mô tả/Tags.", true);
      return;
    }

    aiAbortController = new AbortController();
    setAiBusy(true, "AI đang tóm tắt Tiêu đề, Mô tả & Tags...");
    try {
      const res = await fetch("/api/admin/ai/meta", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        signal: aiAbortController.signal,
        body: JSON.stringify({
          current_title: document.getElementById("postTitle").value.trim(),
          content_html: quill.root.innerHTML
        })
      });
      const data = await res.json();
      if (!res.ok) {
        showAlert(data.message || "Không thể sinh metadata", true);
        return;
      }
      saveAiSnapshot();
      if (data.title) document.getElementById("postTitle").value = data.title;
      if (data.description) document.getElementById("postDesc").value = data.description;
      if (Array.isArray(data.tags)) document.getElementById("postTags").value = data.tags.join(", ");
      showAlert(`Đã sinh Tiêu đề, Mô tả & Tags (${data.model_used})!`);
    } catch (err) {
      if (err.name !== "AbortError") {
        showAlert(`Lỗi kết nối tới server: ${err.message}`, true);
      }
    } finally {
      aiAbortController = null;
      setAiBusy(false);
    }
  });

  // Delegated click handlers (avoid inline onclick)
  document.getElementById("catsTbody").addEventListener("click", (e) => {
    const editBtn = e.target.closest("[data-edit-cat]");
    if (editBtn) {
      window.editCategory(parseInt(editBtn.dataset.editCat, 10));
      return;
    }
    const delBtn = e.target.closest("[data-delete-cat]");
    if (delBtn) {
      window.deleteCategory(parseInt(delBtn.dataset.deleteCat, 10));
    }
  });

  document.getElementById("postsTbody").addEventListener("click", (e) => {
    const editBtn = e.target.closest("[data-edit-post]");
    if (editBtn) {
      window.editPost(parseInt(editBtn.dataset.editPost, 10));
      return;
    }
    const delBtn = e.target.closest("[data-delete-post]");
    if (delBtn) {
      window.deletePost(parseInt(delBtn.dataset.deletePost, 10));
    }
  });

  document.getElementById("aiKeysList").addEventListener("click", (e) => {
    const delBtn = e.target.closest("[data-delete-ai-key]");
    if (delBtn) {
      window.deleteAiKey(parseInt(delBtn.dataset.deleteAiKey, 10));
    }
  });

  // Boot
  initQuill();
  loadMe().then(async () => {
    await loadCategories();
    await loadPosts();
    await loadSettings();
    await pollAiJobsOnce();
    if (aiJobsCache.some((j) => j.status === "running")) {
      ensureAiJobsPolling();
    }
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
