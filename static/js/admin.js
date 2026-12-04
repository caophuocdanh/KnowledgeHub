(function () {
  const alertBox = document.getElementById("adminAlert");
  const adminUserLabel = document.getElementById("adminUserLabel");
  const logoutBtn = document.getElementById("logoutBtn");

  let categories = [];
  let quill = null;
  let aiMode = "topic";
  let aiImages = [];
  let aiBusy = false;
  let lastAiSnapshot = null;
  let aiSettingsState = {
    posts_per_page: 15,
    ai_model: "gemini-3.8-flash",
    ai_image_model: "gemini-3.1-flash-image-preview",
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

  function setQuillHtml(html) {
    const clean = html || "";
    if (!clean.trim()) {
      quill.setText("");
      return;
    }
    const delta = quill.clipboard.convert({ html: clean });
    quill.setContents(delta, "user");
  }

  function resetAiStudioForEditor() {
    aiImages = [];
    lastAiSnapshot = null;
    document.getElementById("aiUndoBtn").disabled = true;
    document.getElementById("aiTopicInput").value = "";
    document.getElementById("aiTopicExtraNotes").value = "";
    document.getElementById("aiNotesInput").value = "";
    document.getElementById("aiInlineInstruction").value = "";
    const summaryEl = document.getElementById("aiResearchSummary");
    if (summaryEl) {
      summaryEl.style.display = "none";
      summaryEl.innerHTML = "";
    }
    const quickBox = document.getElementById("aiQuickImgBox");
    if (quickBox) quickBox.style.display = "none";
    renderAiImages();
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
          <button type="button" class="btn btn-sm btn-danger" onclick="deleteAiKey(${k.index})">Xóa</button>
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

  function populateModelSelects(textModels, imageModels, noteText) {
    populateSelectWithCustom(
      "aiModelSelect",
      "aiModelCustom",
      textModels || [],
      aiSettingsState.ai_model
    );
    populateSelectWithCustom(
      "aiImageModelSelect",
      "aiImageModelCustom",
      imageModels || [],
      aiSettingsState.ai_image_model
    );
    const noteEl = document.getElementById("aiModelsNote");
    if (noteEl && noteText) noteEl.textContent = noteText;
  }

  async function loadAiModels() {
    const res = await fetch("/api/admin/ai/models");
    if (!res.ok) return;
    const data = await res.json();
    populateModelSelects(data.models || [], data.image_models || [], data.note || "");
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
  document.getElementById("aiImageModelSelect").addEventListener("change", (e) => {
    document.getElementById("aiImageModelCustom").style.display =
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
    const aiImageModel = getSelectedValueOrCustom(
      "aiImageModelSelect",
      "aiImageModelCustom",
      "gemini-3.1-flash-image-preview"
    );
    const aiTone = document.getElementById("aiSystemTone").value;
    const res = await fetch("/api/admin/settings", {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        posts_per_page: postsPerPage,
        ai_model: aiModel,
        ai_image_model: aiImageModel,
        ai_system_tone: aiTone
      })
    });
    const data = await res.json();
    if (!res.ok) {
      showAlert(data.message || "Lỗi lưu cấu hình AI", true);
      return;
    }
    aiSettingsState.ai_model = aiModel;
    aiSettingsState.ai_image_model = aiImageModel;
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
      aiSettingsState.ai_image_model = getSelectedValueOrCustom(
        "aiImageModelSelect",
        "aiImageModelCustom",
        "gemini-3.1-flash-image-preview"
      );
      populateModelSelects(
        data.models,
        data.image_models || [],
        "Đã đồng bộ model từ Google Gemini API."
      );
    }
  });

  // AI Writing Studio (Post Editor)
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
      aiMode = tab.dataset.aiMode || "topic";
      document.querySelectorAll(".ai-mode-tab").forEach((t) => {
        t.classList.toggle("active", t === tab);
      });
      const isNotes = aiMode === "notes_and_images";
      document.getElementById("aiModeNotesFields").style.display = isNotes ? "block" : "none";
      document.getElementById("aiTopicNotesWrap").style.display = isNotes ? "none" : "block";
      document.getElementById("aiTopicLabel").textContent = isNotes
        ? "Tiêu đề gợi ý (để trống AI tự đặt)"
        : "Chủ đề / Yêu cầu bài viết *";
      document.getElementById("aiTopicInput").placeholder = isNotes
        ? "Tùy chọn: nhập tiêu đề mong muốn hoặc để trống cho AI tự đặt..."
        : "Ví dụ: Hướng dẫn cài đặt và kết nối VPN công ty cho nhân viên mới";
    });
  });

  function renderAiImages() {
    const grid = document.getElementById("aiImageList");
    if (!grid) return;
    if (!aiImages.length) {
      grid.innerHTML = "";
      return;
    }
    grid.innerHTML = aiImages
      .map(
        (img, idx) => `
        <div class="ai-image-card">
          <div class="ai-image-thumb-wrap">
            <img src="${escapeHtml(img.url)}" alt="Ảnh ${idx + 1}">
            <button type="button" class="ai-image-remove" data-remove-idx="${idx}" title="Gỡ ảnh">×</button>
          </div>
          <input type="text" class="form-control ai-image-caption" data-caption-idx="${idx}" value="${escapeHtml(img.caption)}" placeholder="Chú thích ngắn cho ảnh #${idx + 1}...">
          <label class="ai-image-vision">
            <input type="checkbox" data-vision-idx="${idx}" ${img.use_vision ? "checked" : ""}>
            <span>Gemini Vision đọc ảnh</span>
          </label>
        </div>`
      )
      .join("");

    grid.querySelectorAll("[data-remove-idx]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const i = parseInt(btn.dataset.removeIdx, 10);
        aiImages.splice(i, 1);
        renderAiImages();
      });
    });
    grid.querySelectorAll("[data-caption-idx]").forEach((inp) => {
      inp.addEventListener("input", () => {
        const i = parseInt(inp.dataset.captionIdx, 10);
        if (aiImages[i]) aiImages[i].caption = inp.value;
      });
    });
    grid.querySelectorAll("[data-vision-idx]").forEach((chk) => {
      chk.addEventListener("change", () => {
        const i = parseInt(chk.dataset.visionIdx, 10);
        if (aiImages[i]) aiImages[i].use_vision = chk.checked;
      });
    });
  }

  async function uploadAiImageFiles(fileList) {
    const files = Array.from(fileList || []).filter((f) => f && f.type && f.type.startsWith("image/"));
    if (!files.length) return;
    for (const file of files) {
      const fd = new FormData();
      fd.append("file", file);
      const res = await fetch("/api/admin/upload", { method: "POST", body: fd });
      const data = await res.json();
      if (!res.ok) {
        showAlert(data.message || `Lỗi upload ảnh ${file.name}`, true);
        continue;
      }
      const isSvg = file.name.toLowerCase().endsWith(".svg");
      aiImages.push({
        url: data.url,
        caption: "",
        use_vision: !isSvg
      });
    }
    renderAiImages();
  }

  const aiDropzone = document.getElementById("aiImageDropzone");
  const aiImageInput = document.getElementById("aiImageInput");
  aiDropzone.addEventListener("click", () => aiImageInput.click());
  aiImageInput.addEventListener("change", async (e) => {
    await uploadAiImageFiles(e.target.files);
    e.target.value = "";
  });
  aiDropzone.addEventListener("dragover", (e) => {
    e.preventDefault();
    aiDropzone.classList.add("dragover");
  });
  aiDropzone.addEventListener("dragleave", () => {
    aiDropzone.classList.remove("dragover");
  });
  aiDropzone.addEventListener("drop", async (e) => {
    e.preventDefault();
    aiDropzone.classList.remove("dragover");
    if (e.dataTransfer && e.dataTransfer.files) {
      await uploadAiImageFiles(e.dataTransfer.files);
    }
  });
  document.getElementById("aiStudioPanel").addEventListener("paste", async (e) => {
    if (aiMode !== "notes_and_images") return;
    const items = e.clipboardData && e.clipboardData.items;
    if (!items) return;
    const imgFiles = [];
    for (const item of items) {
      if (item.type && item.type.startsWith("image/")) {
        const f = item.getAsFile();
        if (f) imgFiles.push(f);
      }
    }
    if (imgFiles.length) {
      e.preventDefault();
      await uploadAiImageFiles(imgFiles);
    }
  });

  function setAiBusy(busy, message) {
    aiBusy = busy;
    const genBtn = document.getElementById("aiGenerateBtn");
    const banner = document.getElementById("aiStatusBanner");
    const statusText = document.getElementById("aiStatusText");
    const quickImgBtn = document.getElementById("aiQuickImgRunBtn");
    const inlineImgBtn = document.getElementById("aiInlineGenImgBtn");
    if (genBtn) genBtn.disabled = busy;
    if (quickImgBtn) quickImgBtn.disabled = busy;
    if (inlineImgBtn) inlineImgBtn.disabled = busy;
    document.querySelectorAll("[data-ai-assist]").forEach((b) => {
      b.disabled = busy;
    });
    if (banner) banner.style.display = busy ? "inline-flex" : "none";
    if (statusText && message) statusText.textContent = message;
  }

  function renderAiResearchSummary(out) {
    const box = document.getElementById("aiResearchSummary");
    if (!box) return;
    const sources = Array.isArray(out.sources) ? out.sources : [];
    const queries = Array.isArray(out.search_queries) ? out.search_queries : [];
    const genImgs = Array.isArray(out.generated_images) ? out.generated_images : [];
    const warnings = Array.isArray(out.warnings) ? out.warnings : [];

    if (!sources.length && !queries.length && !genImgs.length && !warnings.length) {
      box.style.display = "none";
      box.innerHTML = "";
      return;
    }

    let html = "";
    if (queries.length) {
      html += `<div><strong>Truy vấn đã tìm kiếm trên Internet:</strong> ${queries.map((q) => `<code>${escapeHtml(q)}</code>`).join(" ")}</div>`;
    }
    if (sources.length) {
      html += `<div><strong>Nguồn bài viết tham khảo từ Internet (${sources.length}):</strong><ul class="ai-source-list">${sources
        .slice(0, 8)
        .map(
          (s) =>
            `<li><a href="${escapeHtml(s.url)}" target="_blank" rel="noopener noreferrer">${escapeHtml(s.title || s.url)}</a></li>`
        )
        .join("")}</ul></div>`;
    }
    if (genImgs.length) {
      html += `<div><strong>Ảnh minh họa AI đã tạo &amp; lưu vào máy chủ (${genImgs.length}):</strong><div class="ai-gen-thumbs">${genImgs
        .map(
          (im) =>
            `<img class="ai-gen-thumb" src="${escapeHtml(im.url)}" title="${escapeHtml(im.caption)}" alt="${escapeHtml(im.caption)}">`
        )
        .join("")}</div></div>`;
    }
    if (warnings.length) {
      html += `<div style="color:var(--danger);"><strong>Lưu ý:</strong> ${warnings.map(escapeHtml).join(" | ")}</div>`;
    }

    box.innerHTML = html;
    box.style.display = "flex";
  }

  function saveAiSnapshot() {
    lastAiSnapshot = {
      title: document.getElementById("postTitle").value,
      slug: document.getElementById("postSlug").value,
      description: document.getElementById("postDesc").value,
      tags: document.getElementById("postTags").value,
      html: quill.root.innerHTML
    };
    document.getElementById("aiUndoBtn").disabled = false;
  }

  document.getElementById("aiUndoBtn").addEventListener("click", () => {
    if (!lastAiSnapshot) return;
    document.getElementById("postTitle").value = lastAiSnapshot.title;
    document.getElementById("postSlug").value = lastAiSnapshot.slug;
    document.getElementById("postDesc").value = lastAiSnapshot.description;
    document.getElementById("postTags").value = lastAiSnapshot.tags;
    setQuillHtml(lastAiSnapshot.html);
    lastAiSnapshot = null;
    document.getElementById("aiUndoBtn").disabled = true;
    showAlert("Đã hoàn tác về trạng thái trước khi chạy AI.");
  });

  function applyAiOutput(out, metaOnly = false) {
    saveAiSnapshot();
    if (metaOnly) {
      if (!document.getElementById("postTitle").value.trim() && out.title) {
        document.getElementById("postTitle").value = out.title;
      }
      if (out.description) document.getElementById("postDesc").value = out.description;
      if (Array.isArray(out.tags) && out.tags.length) {
        document.getElementById("postTags").value = out.tags.join(", ");
      }
      return;
    }
    if (out.title) document.getElementById("postTitle").value = out.title;
    if (out.description) document.getElementById("postDesc").value = out.description;
    if (Array.isArray(out.tags)) {
      document.getElementById("postTags").value = out.tags.join(", ");
    }
    if (typeof out.content_html === "string") {
      setQuillHtml(out.content_html);
    }
  }

  document.getElementById("aiGenerateBtn").addEventListener("click", async () => {
    if (aiBusy) return;
    const topic = document.getElementById("aiTopicInput").value.trim();
    const notes =
      aiMode === "notes_and_images"
        ? document.getElementById("aiNotesInput").value.trim()
        : document.getElementById("aiTopicExtraNotes").value.trim();

    if (aiMode === "topic" && !topic) {
      showAlert("Vui lòng nhập chủ đề bài viết trước khi tạo.", true);
      return;
    }
    if (aiMode === "notes_and_images" && !notes && !aiImages.length) {
      showAlert("Vui lòng nhập ý chính hoặc tải lên ít nhất 1 hình ảnh.", true);
      return;
    }
    const existingText = quill.getText().trim();
    if (
      existingText.length > 0 &&
      !confirm("Trình soạn thảo đang có nội dung. Bạn có muốn AI tạo và thay thế nội dung hiện tại không? (Có thể bấm Hoàn tác AI sau đó)")
    ) {
      return;
    }

    const catSelect = document.getElementById("postCategory");
    const categoryName =
      catSelect.selectedIndex >= 0 ? catSelect.options[catSelect.selectedIndex].text : "";
    const useWebSearch = document.getElementById("aiUseWebSearch").checked;
    const autoGenImages = document.getElementById("aiAutoGenImages").checked;
    const maxGenImages = parseInt(document.getElementById("aiMaxImagesSelect").value || "3", 10);

    setAiBusy(
      true,
      useWebSearch || autoGenImages
        ? "Backend đang tìm kiếm Internet, viết bài và tạo ảnh minh họa..."
        : "Backend đang gửi dữ liệu & ảnh tới Gemini để viết bài..."
    );
    try {
      const res = await fetch("/api/admin/ai/generate", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          mode: aiMode,
          topic,
          notes,
          category_name: categoryName,
          style: document.getElementById("aiStyleSelect").value,
          length: document.getElementById("aiLengthSelect").value,
          images: aiMode === "notes_and_images" ? aiImages : [],
          use_web_search: useWebSearch,
          auto_generate_images: autoGenImages,
          max_generated_images: maxGenImages
        })
      });
      const data = await res.json();
      if (!res.ok) {
        showAlert(data.message || "Không thể tạo bài viết từ AI", true);
        return;
      }
      applyAiOutput(data, false);
      renderAiResearchSummary(data);
      showAlert(`AI (${data.model_used}) đã tạo xong bài viết hoàn chỉnh! Hãy kiểm tra lại rồi bấm Lưu.`);
    } catch (err) {
      showAlert(`Lỗi kết nối tới server: ${err.message}`, true);
    } finally {
      setAiBusy(false);
    }
  });

  document.querySelectorAll("[data-ai-assist]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (aiBusy) return;
      const action = btn.dataset.aiAssist;
      const currentHtml = quill.root.innerHTML;
      const currentTitle = document.getElementById("postTitle").value.trim();
      if (!quill.getText().trim() && !currentTitle) {
        showAlert("Trình soạn thảo đang trống, hãy nhập nội dung hoặc dùng AI Tạo bài viết ở trên.", true);
        return;
      }

      setAiBusy(true, "Backend đang xử lý yêu cầu biên tập với Gemini...");
      try {
        const res = await fetch("/api/admin/ai/assist", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            action,
            current_title: currentTitle,
            current_html: currentHtml,
            instruction: document.getElementById("aiInlineInstruction").value.trim(),
            images: aiMode === "notes_and_images" ? aiImages : [],
            use_web_search: document.getElementById("aiUseWebSearch").checked
          })
        });
        const data = await res.json();
        if (!res.ok) {
          showAlert(data.message || "Lỗi biên tập AI", true);
          return;
        }
        applyAiOutput(data, action === "summarize_meta");
        renderAiResearchSummary(data);
        showAlert("AI đã cập nhật nội dung vào trình soạn thảo!");
      } catch (err) {
        showAlert(`Lỗi kết nối tới server: ${err.message}`, true);
      } finally {
        setAiBusy(false);
      }
    });
  });

  // Inline Quick Image Generator for Quill cursor position
  const quickImgBox = document.getElementById("aiQuickImgBox");
  const quickImgPrompt = document.getElementById("aiQuickImgPrompt");
  document.getElementById("aiInlineGenImgBtn").addEventListener("click", () => {
    const isVisible = quickImgBox.style.display !== "none";
    quickImgBox.style.display = isVisible ? "none" : "flex";
    if (!isVisible) {
      if (!quickImgPrompt.value.trim()) {
        const t = document.getElementById("postTitle").value.trim();
        if (t) quickImgPrompt.value = `Minh họa cho: ${t}`;
      }
      quickImgPrompt.focus();
    }
  });
  document.getElementById("aiQuickImgCancelBtn").addEventListener("click", () => {
    quickImgBox.style.display = "none";
  });
  document.getElementById("aiQuickImgRunBtn").addEventListener("click", async () => {
    if (aiBusy) return;
    const prompt = quickImgPrompt.value.trim();
    if (!prompt) {
      showAlert("Hãy nhập mô tả hình ảnh cần AI vẽ.", true);
      return;
    }
    const ratio = document.getElementById("aiQuickImgRatio").value;
    setAiBusy(true, "Backend đang vẽ hình ảnh minh họa và lưu vào máy chủ...");
    try {
      const res = await fetch("/api/admin/ai/generate-image", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          prompt,
          caption: prompt,
          aspect_ratio: ratio
        })
      });
      const data = await res.json();
      if (!res.ok) {
        showAlert(data.message || "Không thể tạo hình ảnh", true);
        return;
      }
      saveAiSnapshot();
      const range = quill.getSelection(true) || { index: quill.getLength() };
      quill.insertEmbed(range.index, "image", data.url, "user");
      quill.setSelection(range.index + 1);
      quickImgBox.style.display = "none";
      quickImgPrompt.value = "";
      showAlert(
        data.warning
          ? `Đã chèn sơ đồ minh họa SVG (${data.warning})`
          : "Đã tạo ảnh minh họa và chèn vào bài viết!"
      );
    } catch (err) {
      showAlert(`Lỗi kết nối tới server: ${err.message}`, true);
    } finally {
      setAiBusy(false);
    }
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
