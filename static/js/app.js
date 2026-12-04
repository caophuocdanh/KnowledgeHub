(function () {
  const mainPane = document.getElementById("mainPane");
  const categoryListEl = document.getElementById("categoryList");
  const tagSectionEl = document.getElementById("tagSection");
  const tagCloudEl = document.getElementById("tagCloud");
  const searchInput = document.getElementById("searchInput");
  const sidebar = document.getElementById("sidebar");
  const mobileMenuBtn = document.getElementById("mobileMenuBtn");
  const lightbox = document.getElementById("lightbox");
  const lightboxImg = document.getElementById("lightboxImg");

  let categories = [];
  let tags = [];
  let activeScrollSpy = null;
  let state = {
    category: "",
    tag: "",
    q: "",
    page: 1,
    article: null // { category_slug, post_slug }
  };

  function cleanupScrollSpy() {
    if (activeScrollSpy) {
      window.removeEventListener("scroll", activeScrollSpy);
      activeScrollSpy = null;
    }
  }

  async function copyText(text) {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
      return;
    }
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    document.execCommand("copy");
    document.body.removeChild(ta);
  }

  function escapeHtml(str) {
    return String(str || "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function formatDate(iso) {
    if (!iso) return "";
    return iso.slice(0, 10);
  }

  function parseRouteFromUrl() {
    const path = window.location.pathname.replace(/\/+$/, "") || "/";
    const params = new URLSearchParams(window.location.search);
    const page = parseInt(params.get("page") || "1", 10) || 1;
    const q = params.get("q") || "";

    state.page = page;
    state.q = q;
    searchInput.value = q;

    if (path === "/") {
      state.category = "";
      state.tag = "";
      state.article = null;
      return;
    }

    const parts = path.split("/").filter(Boolean);
    if (parts[0] === "tag" && parts[1]) {
      state.category = "";
      state.tag = decodeURIComponent(parts[1]);
      state.article = null;
    } else if (parts.length === 1) {
      state.category = decodeURIComponent(parts[0]);
      state.tag = "";
      state.article = null;
    } else if (parts.length >= 2) {
      state.category = decodeURIComponent(parts[0]);
      state.tag = "";
      state.article = {
        category_slug: decodeURIComponent(parts[0]),
        post_slug: decodeURIComponent(parts[1])
      };
    }
  }

  function buildUrl() {
    let path = "/";
    if (state.article) {
      path = `/${encodeURIComponent(state.article.category_slug)}/${encodeURIComponent(state.article.post_slug)}`;
    } else if (state.tag) {
      path = `/tag/${encodeURIComponent(state.tag)}`;
    } else if (state.category) {
      path = `/${encodeURIComponent(state.category)}`;
    }
    const qs = new URLSearchParams();
    if (!state.article) {
      if (state.page > 1) qs.set("page", String(state.page));
      if (state.q.trim()) qs.set("q", state.q.trim());
    }
    const qStr = qs.toString();
    return qStr ? `${path}?${qStr}` : path;
  }

  function navigate(push = true) {
    if (push) {
      history.pushState(null, "", buildUrl());
    }
    sidebar.classList.remove("open");
    renderSidebarActive();
    if (state.article) {
      loadArticle(state.article.category_slug, state.article.post_slug);
    } else {
      loadPosts();
    }
  }

  async function loadSidebarData() {
    const [catRes, tagRes] = await Promise.all([
      fetch("/api/categories"),
      fetch("/api/tags")
    ]);
    if (catRes.ok) {
      categories = await catRes.json();
      renderCategories();
    }
    if (tagRes.ok) {
      tags = await tagRes.json();
      renderTags();
    }
  }

  function renderCategories() {
    const totalCount = categories.reduce((sum, c) => sum + (c.post_count || 0), 0);
    let html = `<li class="cat-item ${!state.category && !state.tag ? "active" : ""}" data-cat="">
      <span>Tất cả bài viết</span>
      <span class="cat-count">${totalCount}</span>
    </li>`;

    for (const c of categories) {
      const active = state.category === c.slug ? "active" : "";
      html += `<li class="cat-item ${active}" data-cat="${escapeHtml(c.slug)}">
        <span>${escapeHtml(c.name)}</span>
        <span class="cat-count">${c.post_count}</span>
      </li>`;
    }
    categoryListEl.innerHTML = html;

    categoryListEl.querySelectorAll(".cat-item").forEach((el) => {
      el.addEventListener("click", () => {
        state.category = el.dataset.cat || "";
        state.tag = "";
        state.article = null;
        state.page = 1;
        navigate(true);
      });
    });
  }

  function renderTags() {
    if (!tags.length) {
      tagSectionEl.style.display = "none";
      return;
    }
    tagSectionEl.style.display = "block";
    tagCloudEl.innerHTML = tags
      .map((t) => {
        const active = state.tag === t.slug ? "active" : "";
        return `<span class="tag-pill ${active}" data-tag="${escapeHtml(t.slug)}">#${escapeHtml(t.name)}</span>`;
      })
      .join("");

    tagCloudEl.querySelectorAll(".tag-pill").forEach((el) => {
      el.addEventListener("click", () => {
        const clicked = el.dataset.tag;
        state.tag = state.tag === clicked ? "" : clicked;
        state.category = "";
        state.article = null;
        state.page = 1;
        navigate(true);
      });
    });
  }

  function renderSidebarActive() {
    categoryListEl.querySelectorAll(".cat-item").forEach((el) => {
      const cat = el.dataset.cat || "";
      const isActive = !state.tag && state.category === cat;
      el.classList.toggle("active", isActive);
    });
    tagCloudEl.querySelectorAll(".tag-pill").forEach((el) => {
      el.classList.toggle("active", state.tag === el.dataset.tag);
    });
  }

  async function loadPosts() {
    cleanupScrollSpy();
    mainPane.innerHTML = `<div class="empty-state">Đang tải bài viết...</div>`;
    const qs = new URLSearchParams();
    if (state.category) qs.set("category", state.category);
    if (state.tag) qs.set("tag", state.tag);
    if (state.q.trim()) qs.set("q", state.q.trim());
    qs.set("page", String(state.page));

    const res = await fetch(`/api/posts?${qs.toString()}`);
    if (!res.ok) {
      mainPane.innerHTML = `<div class="empty-state">Không thể tải danh sách bài viết.</div>`;
      return;
    }
    const data = await res.json();

    let heading = "Tất cả bài viết";
    if (state.category) {
      const found = categories.find((c) => c.slug === state.category);
      heading = found ? found.name : state.category;
    } else if (state.tag) {
      const found = tags.find((t) => t.slug === state.tag);
      heading = `Tag: #${found ? found.name : state.tag}`;
    } else if (state.q.trim()) {
      heading = `Tìm kiếm: "${state.q.trim()}"`;
    }
    document.title = `${heading} — KnowledgeHub`;

    let html = `<div class="main-header">
      <h1>${escapeHtml(heading)}</h1>
      <span class="main-meta">${data.total} bài viết</span>
    </div>`;

    if (!data.items.length) {
      html += `<div class="empty-state">Chưa có bài viết nào trong mục này.</div>`;
      mainPane.innerHTML = html;
      return;
    }

    html += `<div class="post-list">`;
    for (const item of data.items) {
      const tagStr = (item.tags || [])
        .map((t) => `<span class="badge-tag">#${escapeHtml(t.name)}</span>`)
        .join(" ");
      html += `
        <article class="post-card" data-cat="${escapeHtml(item.category_slug)}" data-slug="${escapeHtml(item.slug)}">
          <h2 class="post-card-title">${escapeHtml(item.title)}</h2>
          ${item.description ? `<p class="post-card-desc">${escapeHtml(item.description)}</p>` : ""}
          <div class="post-card-meta">
            <span class="badge-cat">${escapeHtml(item.category_name)}</span>
            <span>${formatDate(item.updated_at)}</span>
            ${tagStr}
          </div>
        </article>`;
    }
    html += `</div>`;

    if (data.total_pages > 1) {
      html += `<div class="pagination">`;
      html += `<button class="page-btn" data-page="${data.page - 1}" ${data.page <= 1 ? "disabled" : ""}>← Trước</button>`;
      for (let p = 1; p <= data.total_pages; p++) {
        html += `<button class="page-btn ${p === data.page ? "active" : ""}" data-page="${p}">${p}</button>`;
      }
      html += `<button class="page-btn" data-page="${data.page + 1}" ${data.page >= data.total_pages ? "disabled" : ""}>Sau →</button>`;
      html += `</div>`;
    }

    mainPane.innerHTML = html;

    mainPane.querySelectorAll(".post-card").forEach((card) => {
      card.addEventListener("click", () => {
        state.article = {
          category_slug: card.dataset.cat,
          post_slug: card.dataset.slug
        };
        navigate(true);
      });
    });

    mainPane.querySelectorAll(".page-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        const p = parseInt(btn.dataset.page, 10);
        if (p && p !== state.page) {
          state.page = p;
          navigate(true);
          window.scrollTo({ top: 0, behavior: "smooth" });
        }
      });
    });
  }

  async function loadArticle(catSlug, postSlug) {
    cleanupScrollSpy();
    mainPane.innerHTML = `<div class="empty-state">Đang tải nội dung...</div>`;
    const res = await fetch(
      `/api/posts/${encodeURIComponent(catSlug)}/${encodeURIComponent(postSlug)}`
    );
    if (!res.ok) {
      mainPane.innerHTML = `
        <div class="article-wrap">
          <button class="back-btn" id="backBtn">← Quay lại danh sách</button>
          <div class="empty-state">Không tìm thấy bài viết này.</div>
        </div>`;
      document.getElementById("backBtn").addEventListener("click", () => {
        state.article = null;
        navigate(true);
      });
      return;
    }

    const post = await res.json();
    document.title = `${post.title} — KnowledgeHub`;

    const tagPills = (post.tags || [])
      .map(
        (t) =>
          `<span class="tag-pill" data-tag="${escapeHtml(t.slug)}">#${escapeHtml(t.name)}</span>`
      )
      .join(" ");

    mainPane.innerHTML = `
      <div class="article-layout">
        <div class="article-wrap">
          <div class="breadcrumb">
            <span class="crumb-link" id="crumbHome">Tất cả</span>
            <span>/</span>
            <span class="crumb-link" id="crumbCat">${escapeHtml(post.category_name)}</span>
          </div>
          <div style="display:flex;align-items:center;justify-content:space-between;gap:10px;margin-bottom:18px;flex-wrap:wrap;">
            <button class="back-btn" id="backBtn" style="margin-bottom:0;">← Quay lại danh sách</button>
            <a class="back-btn" id="editArticleBtn" href="/admin?edit=${encodeURIComponent(post.id)}" style="display:none;margin-bottom:0;">✎ Chỉnh sửa bài viết</a>
          </div>
          <h1 class="article-title">${escapeHtml(post.title)}</h1>
          ${post.description ? `<p class="article-desc">${escapeHtml(post.description)}</p>` : ""}
          <div class="article-meta">
            <span class="badge-cat" style="cursor:pointer;" id="articleCatLink">${escapeHtml(post.category_name)}</span>
            <span>Cập nhật: ${formatDate(post.updated_at)}</span>
            ${tagPills}
          </div>
          <div class="article-body" id="articleBody">${post.content_html}</div>
        </div>
        <aside class="article-aside" id="articleAside">
          <div class="aside-card" id="articleInfoBox">
            <div class="aside-title">Thông tin bài viết</div>
            <div class="aside-info-list">
              <div class="aside-info-row">
                <span class="aside-info-label">Thời gian đọc</span>
                <span class="aside-info-val" id="infoReadTime">—</span>
              </div>
              <div class="aside-info-row">
                <span class="aside-info-label">Độ dài</span>
                <span class="aside-info-val" id="infoWordCount">—</span>
              </div>
              <div class="aside-info-row">
                <span class="aside-info-label">Cập nhật</span>
                <span class="aside-info-val">${escapeHtml(formatDate(post.updated_at))}</span>
              </div>
            </div>
          </div>

          <div class="aside-card" id="quickActionsBox">
            <div class="aside-title">Thao tác nhanh</div>
            <div class="aside-actions">
              <div class="aside-btn-row">
                <button type="button" class="aside-btn" id="copyLinkBtn">Sao chép link</button>
                <button type="button" class="aside-btn" id="printBtn">In / PDF</button>
              </div>
              <div class="font-size-group" id="fontSizeGroup">
                <button type="button" class="aside-btn" data-size="14">A-</button>
                <button type="button" class="aside-btn" data-size="16">A</button>
                <button type="button" class="aside-btn" data-size="18">A+</button>
              </div>
              <button type="button" class="aside-btn" id="scrollTopBtn">↑ Lên đầu trang</button>
            </div>
          </div>

          <div class="aside-card" id="tocBox" style="display:none;">
            <div class="aside-title">Mục lục bài viết</div>
            <ul class="toc-list" id="tocList"></ul>
          </div>

          <div class="aside-card" id="relatedBox" style="display:none;">
            <div class="aside-title" id="relatedTitle">Cùng danh mục</div>
            <ul class="related-list" id="relatedList"></ul>
          </div>

          <div class="aside-card" id="exploreBox" style="display:none;">
            <div id="asideTagsWrap" style="display:none;margin-bottom:12px;">
              <div class="aside-title">Tags bài viết</div>
              <div class="aside-tag-list" id="asideTagList"></div>
            </div>
            <div id="asideCatsWrap" style="display:none;">
              <div class="aside-title">Danh mục</div>
              <ul class="aside-cat-list" id="asideCatList"></ul>
            </div>
          </div>

          <div id="postNavBox" style="display:none;"></div>
        </aside>
      </div>`;

    window.scrollTo({ top: 0 });

    // Compute reading stats
    const articleBody = document.getElementById("articleBody");
    const plainText = (articleBody.innerText || articleBody.textContent || "").trim();
    const wordCount = plainText ? plainText.split(/\s+/).length : 0;
    const readMins = Math.max(1, Math.ceil(wordCount / 200));
    const imgCount = articleBody.querySelectorAll("img").length;
    document.getElementById("infoReadTime").textContent = `~${readMins} phút`;
    document.getElementById("infoWordCount").textContent =
      imgCount > 0 ? `${wordCount} từ • ${imgCount} ảnh` : `${wordCount} từ`;

    // Quick actions: Copy link, Print, Font size
    const copyLinkBtn = document.getElementById("copyLinkBtn");
    copyLinkBtn.addEventListener("click", async () => {
      try {
        await copyText(window.location.href);
        copyLinkBtn.textContent = "Đã chép!";
        setTimeout(() => {
          copyLinkBtn.textContent = "Sao chép link";
        }, 1500);
      } catch (_) {}
    });

    document.getElementById("printBtn").addEventListener("click", () => {
      window.print();
    });

    document.getElementById("scrollTopBtn").addEventListener("click", () => {
      window.scrollTo({ top: 0, behavior: "smooth" });
    });

    // Explore box: Article tags + top categories
    const exploreBox = document.getElementById("exploreBox");
    const asideTagsWrap = document.getElementById("asideTagsWrap");
    const asideTagList = document.getElementById("asideTagList");
    const asideCatsWrap = document.getElementById("asideCatsWrap");
    const asideCatList = document.getElementById("asideCatList");
    let showExplore = false;

    if (post.tags && post.tags.length) {
      showExplore = true;
      asideTagsWrap.style.display = "block";
      asideTagList.innerHTML = post.tags
        .map((t) => `<span class="tag-pill" data-tag="${escapeHtml(t.slug)}">#${escapeHtml(t.name)}</span>`)
        .join("");
      asideTagList.querySelectorAll(".tag-pill").forEach((el) => {
        el.addEventListener("click", () => {
          state.tag = el.dataset.tag;
          state.category = "";
          state.article = null;
          state.page = 1;
          navigate(true);
        });
      });
    }

    if (categories && categories.length) {
      showExplore = true;
      asideCatsWrap.style.display = "block";
      const topCats = categories.slice(0, 6);
      asideCatList.innerHTML = topCats
        .map(
          (c) => `
          <li class="aside-cat-item ${c.slug === post.category_slug ? "active" : ""}" data-cat="${escapeHtml(c.slug)}">
            <span>${escapeHtml(c.name)}</span>
            <span class="cat-count">${c.post_count}</span>
          </li>`
        )
        .join("");
      asideCatList.querySelectorAll(".aside-cat-item").forEach((el) => {
        el.addEventListener("click", () => {
          state.category = el.dataset.cat;
          state.tag = "";
          state.article = null;
          state.page = 1;
          navigate(true);
        });
      });
    }

    if (showExplore) {
      exploreBox.style.display = "block";
    }

    const applyFontSize = (size) => {
      articleBody.style.fontSize = `${size}px`;
      localStorage.setItem("kh_font_size", String(size));
      document.querySelectorAll("#fontSizeGroup .aside-btn").forEach((b) => {
        b.classList.toggle("active", b.dataset.size === String(size));
      });
    };
    const savedSize = localStorage.getItem("kh_font_size") || "16";
    applyFontSize(savedSize);
    document.querySelectorAll("#fontSizeGroup .aside-btn").forEach((btn) => {
      btn.addEventListener("click", () => applyFontSize(btn.dataset.size));
    });

    // Build Table of Contents from headings + ScrollSpy
    const headings = Array.from(
      mainPane.querySelectorAll("#articleBody h1, #articleBody h2, #articleBody h3")
    );
    const tocBox = document.getElementById("tocBox");
    const tocList = document.getElementById("tocList");
    if (headings.length > 0) {
      tocBox.style.display = "block";
      const tocItems = [];
      headings.forEach((h, idx) => {
        const hid = `sec-${idx}`;
        h.id = hid;
        const li = document.createElement("li");
        li.className = `toc-item ${h.tagName === "H3" ? "toc-h3" : ""}`;
        li.textContent = h.textContent;
        li.addEventListener("click", () => {
          h.scrollIntoView({ behavior: "smooth", block: "start" });
        });
        tocList.appendChild(li);
        tocItems.push(li);
      });

      const updateTocActive = () => {
        let activeIdx = 0;
        for (let i = 0; i < headings.length; i++) {
          if (headings[i].getBoundingClientRect().top <= 120) {
            activeIdx = i;
          }
        }
        tocItems.forEach((el, i) => el.classList.toggle("active", i === activeIdx));
      };
      updateTocActive();
      let ticking = false;
      activeScrollSpy = () => {
        if (!ticking) {
          window.requestAnimationFrame(() => {
            updateTocActive();
            ticking = false;
          });
          ticking = true;
        }
      };
      window.addEventListener("scroll", activeScrollSpy, { passive: true });
    }

    // Load Related Articles in the same category (fallback to recent posts)
    const renderRelatedList = (items, titleText) => {
      if (!items.length) return;
      document.getElementById("relatedTitle").textContent = titleText;
      document.getElementById("relatedBox").style.display = "block";
      const relList = document.getElementById("relatedList");
      relList.innerHTML = items
        .map(
          (o) =>
            `<li class="related-item" data-cat="${escapeHtml(o.category_slug)}" data-slug="${escapeHtml(o.slug)}">${escapeHtml(o.title)}</li>`
        )
        .join("");
      relList.querySelectorAll(".related-item").forEach((el) => {
        el.addEventListener("click", () => {
          state.article = {
            category_slug: el.dataset.cat,
            post_slug: el.dataset.slug
          };
          navigate(true);
        });
      });
    };

    fetch(`/api/posts?category=${encodeURIComponent(post.category_slug)}&page=1`)
      .then((r) => (r.ok ? r.json() : null))
      .then(async (relData) => {
        const catItems = relData && relData.items ? relData.items : [];
        // Prev / Next navigation within the same category
        const curIdx = catItems.findIndex((x) => x.slug === post.slug);
        const prevPost = curIdx > 0 ? catItems[curIdx - 1] : null;
        const nextPost = curIdx >= 0 && curIdx < catItems.length - 1 ? catItems[curIdx + 1] : null;
        if (prevPost || nextPost) {
          const navBox = document.getElementById("postNavBox");
          navBox.style.display = "block";
          navBox.innerHTML = `
            <div class="aside-nav-pair">
              ${
                prevPost
                  ? `<button type="button" class="aside-nav-btn prev" data-cat="${escapeHtml(prevPost.category_slug)}" data-slug="${escapeHtml(prevPost.slug)}">
                      <span class="aside-nav-dir">← Trước</span>
                      <span class="aside-nav-title">${escapeHtml(prevPost.title)}</span>
                    </button>`
                  : `<div></div>`
              }
              ${
                nextPost
                  ? `<button type="button" class="aside-nav-btn next" data-cat="${escapeHtml(nextPost.category_slug)}" data-slug="${escapeHtml(nextPost.slug)}">
                      <span class="aside-nav-dir">Tiếp →</span>
                      <span class="aside-nav-title">${escapeHtml(nextPost.title)}</span>
                    </button>`
                  : `<div></div>`
              }
            </div>`;
          navBox.querySelectorAll(".aside-nav-btn").forEach((btn) => {
            btn.addEventListener("click", () => {
              state.article = {
                category_slug: btn.dataset.cat,
                post_slug: btn.dataset.slug
              };
              navigate(true);
            });
          });
        }

        const others = catItems.filter((x) => x.slug !== post.slug).slice(0, 6);
        if (others.length) {
          renderRelatedList(others, "Cùng danh mục");
          return;
        }
        const recRes = await fetch("/api/posts?page=1");
        if (!recRes.ok) return;
        const recData = await recRes.json();
        const recent = (recData.items || [])
          .filter((x) => !(x.category_slug === post.category_slug && x.slug === post.slug))
          .slice(0, 5);
        renderRelatedList(recent, "Bài viết gần đây");
      })
      .catch(() => {});

    document.getElementById("crumbHome").addEventListener("click", () => {
      state.category = "";
      state.tag = "";
      state.article = null;
      state.page = 1;
      navigate(true);
    });

    const goCategory = () => {
      state.category = post.category_slug;
      state.tag = "";
      state.article = null;
      state.page = 1;
      navigate(true);
    };
    document.getElementById("crumbCat").addEventListener("click", goCategory);
    document.getElementById("articleCatLink").addEventListener("click", goCategory);

    document.getElementById("backBtn").addEventListener("click", () => {
      state.article = null;
      navigate(true);
    });

    // Show Edit button if admin is logged in
    fetch("/api/admin/me")
      .then((r) => {
        if (r.ok) {
          const editBtn = document.getElementById("editArticleBtn");
          if (editBtn) editBtn.style.display = "inline-flex";
        }
      })
      .catch(() => {});

    // Add Copy buttons to <pre> code blocks
    mainPane.querySelectorAll("#articleBody pre").forEach((pre) => {
      const wrap = document.createElement("div");
      wrap.className = "pre-wrap";
      pre.parentNode.insertBefore(wrap, pre);
      wrap.appendChild(pre);

      const btn = document.createElement("button");
      btn.className = "copy-code-btn";
      btn.textContent = "Copy";
      btn.addEventListener("click", async () => {
        try {
          await navigator.clipboard.writeText(pre.innerText);
          btn.textContent = "Đã copy!";
          setTimeout(() => (btn.textContent = "Copy"), 1500);
        } catch (_) {}
      });
      wrap.appendChild(btn);
    });

    mainPane.querySelectorAll(".tag-pill").forEach((el) => {
      el.addEventListener("click", () => {
        state.tag = el.dataset.tag;
        state.category = "";
        state.article = null;
        state.page = 1;
        navigate(true);
      });
    });

    // Click-to-zoom images inside article
    mainPane.querySelectorAll("#articleBody img").forEach((img) => {
      img.addEventListener("click", () => {
        lightboxImg.src = img.src;
        lightbox.classList.add("open");
      });
    });
  }

  lightbox.addEventListener("click", () => {
    lightbox.classList.remove("open");
    lightboxImg.src = "";
  });

  mobileMenuBtn.addEventListener("click", () => {
    sidebar.classList.toggle("open");
  });

  document.querySelectorAll("[data-link]").forEach((el) => {
    el.addEventListener("click", (e) => {
      e.preventDefault();
      state.category = "";
      state.tag = "";
      state.q = "";
      state.page = 1;
      state.article = null;
      searchInput.value = "";
      navigate(true);
    });
  });

  let searchTimer = null;
  searchInput.addEventListener("input", () => {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => {
      state.q = searchInput.value;
      state.article = null;
      state.page = 1;
      navigate(true);
    }, 280);
  });

  window.addEventListener("popstate", () => {
    parseRouteFromUrl();
    navigate(false);
  });

  // Theme Toggle (Light / Dark)
  const themeToggle = document.getElementById("themeToggle");
  function applyTheme(theme) {
    if (theme === "dark") {
      document.documentElement.setAttribute("data-theme", "dark");
      themeToggle.textContent = "Sáng";
    } else {
      document.documentElement.removeAttribute("data-theme");
      themeToggle.textContent = "Tối";
    }
  }
  applyTheme(localStorage.getItem("kh_theme") || "light");
  themeToggle.addEventListener("click", () => {
    const next = document.documentElement.getAttribute("data-theme") === "dark" ? "light" : "dark";
    localStorage.setItem("kh_theme", next);
    applyTheme(next);
  });

  // Keyboard shortcuts: '/' focuses search, 'Escape' closes lightbox
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && lightbox.classList.contains("open")) {
      lightbox.classList.remove("open");
      lightboxImg.src = "";
      return;
    }
    if (e.key === "/" && document.activeElement !== searchInput && !["INPUT", "TEXTAREA"].includes(document.activeElement.tagName)) {
      e.preventDefault();
      searchInput.focus();
    }
  });

  // Init
  parseRouteFromUrl();
  loadSidebarData().then(() => navigate(false));
})();
