// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::csrf::CapabilityToken;
use crate::theme::{theme_attr, BANYUX_BASE_CSS};
use browser_common::config::AppConfig;
use browser_core::bookmarks::BookmarkNode;
use browser_core::downloads::{DownloadRecord, DownloadState};
use browser_core::extensions::{ExtensionApiMatrixEntry, ExtensionRecord};
use browser_core::history::HistoryEntry;
use browser_core::permissions::SitePermissionRecord;
use browser_core::profiles::ProfileRecord;
use browser_core::resource::ProcessTreeSnapshot;

const BANYUX_FAVICON_DATA_URI: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 64 64'%3E%3Crect x='4' y='4' width='56' height='56' rx='14' fill='%23141822' stroke='%232563EB' stroke-width='4'/%3E%3Ccircle cx='32' cy='32' r='18' fill='none' stroke='%233B82F6' stroke-width='4'/%3E%3Cellipse cx='32' cy='32' rx='9' ry='18' fill='none' stroke='%2393C5FD' stroke-width='3'/%3E%3Cline x1='14' y1='32' x2='50' y2='32' stroke='%2393C5FD' stroke-width='3'/%3E%3C/svg%3E";

pub fn html_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

pub fn render_shell_document(
    active_host: &str,
    title: &str,
    cfg: &AppConfig,
    nonce: &str,
    token_opt: Option<&CapabilityToken>,
    body_html: &str,
    inline_script: &str,
) -> String {
    // All internal sections live inside the custom BANYUX 3-dot (⋮) menu in the native window shell.
    // Omit any in-page header on `banyux://newtab`, and render only a compact back-to-newtab bar on subpages.
    let header_html = if active_host == "newtab" {
        String::new()
    } else {
        format!(
            "<header class=\"topbar\">\
               <a class=\"brand\" href=\"banyux://newtab\"><span class=\"brand-dot\" aria-hidden=\"true\"></span><span>BANYUX Browser</span> <span class=\"muted\">/ {section}</span></a>\
               <a class=\"btn\" href=\"banyux://newtab\">\u{2190} New Tab</a>\
             </header>",
            section = html_escape(title)
        )
    };

    let token_val = token_opt.map(|t| t.as_hex()).unwrap_or("");

    format!(
        "<!doctype html>\n\
         <html lang=\"en\" data-theme=\"{theme}\">\n\
         <head>\n\
           <meta charset=\"utf-8\">\n\
           <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
           <link rel=\"icon\" type=\"image/svg+xml\" href=\"{favicon}\">\n\
           <title>{title} - BANYUX Browser</title>\n\
           <style nonce=\"{nonce}\">{css}</style>\n\
         </head>\n\
         <body>\n\
           {header_html}\n\
           <main class=\"container\">\n\
             {body_html}\n\
           </main>\n\
           <script nonce=\"{nonce}\">\n\
           (function() {{\n\
             const BANYUX_TOKEN = \"{token_val}\";\n\
             async function banyuxPost(path, payload) {{\n\
               const resp = await fetch(\"/api/\" + path, {{\n\
                 method: \"POST\",\n\
                 headers: {{\n\
                   \"Content-Type\": \"application/json\",\n\
                   \"X-Banyux-Token\": BANYUX_TOKEN\n\
                 }},\n\
                 body: JSON.stringify(payload || {{}})\n\
               }});\n\
               const data = await resp.json().catch(() => ({{}}));\n\
               if (!resp.ok) {{ throw new Error(data.error || (\"HTTP \" + resp.status)); }}\n\
               return data;\n\
             }}\n\
             window.__banyuxPost = banyuxPost;\n\
             {inline_script}\n\
           }})();\n\
           </script>\n\
         </body>\n\
         </html>\n",
        theme = theme_attr(cfg.theme),
        favicon = BANYUX_FAVICON_DATA_URI,
        title = html_escape(title),
        nonce = html_escape(nonce),
        css = BANYUX_BASE_CSS,
        header_html = header_html,
        body_html = body_html,
        token_val = html_escape(token_val),
        inline_script = inline_script,
    )
}

pub fn render_newtab_page(
    cfg: &AppConfig,
    is_private: bool,
    bookmarks: &[BookmarkNode],
    recent_history: &[HistoryEntry],
    nonce: &str,
    token_opt: Option<&CapabilityToken>,
) -> String {
    let private_banner = if is_private {
        "<div class=\"notice private\" role=\"status\">\
           <strong>Private Browsing Session</strong> - Local browsing history, cookies, site storage, and cache \
           are isolated in RAM and cleared once all private windows for this profile close. \
           Private browsing does not make you anonymous to websites you visit, your network administrator, or your ISP.\
         </div>"
    } else {
        ""
    };

    let speed_dial_entries: &[(&str, &str, &str)] = &[
        (
            "YouTube",
            "https://www.youtube.com",
            "<svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><rect x=\"2.5\" y=\"5\" width=\"19\" height=\"14\" rx=\"4\"/><polygon points=\"10,9 15.5,12 10,15\" fill=\"currentColor\" stroke=\"none\"/></svg>",
        ),
        (
            "Google",
            "https://www.google.com",
            "<svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><circle cx=\"11\" cy=\"11\" r=\"7\"/><line x1=\"20\" y1=\"20\" x2=\"16.2\" y2=\"16.2\"/></svg>",
        ),
        (
            "GitHub",
            "https://github.com",
            "<svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><polyline points=\"16 18 22 12 16 6\"/><polyline points=\"8 6 2 12 8 18\"/></svg>",
        ),
        (
            "Wikipedia",
            "https://www.wikipedia.org",
            "<svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><circle cx=\"12\" cy=\"12\" r=\"9\"/><line x1=\"3.5\" y1=\"9\" x2=\"20.5\" y2=\"9\"/><line x1=\"3.5\" y1=\"15\" x2=\"20.5\" y2=\"15\"/><ellipse cx=\"12\" cy=\"12\" rx=\"4.2\" ry=\"9\"/></svg>",
        ),
        (
            "ArchWiki",
            "https://wiki.archlinux.org",
            "<svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M4 19.5A2.5 2.5 0 0 1 6.5 17H20\"/><path d=\"M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z\"/></svg>",
        ),
        (
            "Extensions",
            "banyux://extensions",
            "<svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.7-3.7a6 6 0 0 1-7.9 7.9l-6.9 6.9a2.1 2.1 0 0 1-3-3l6.9-6.9a6 6 0 0 1 7.9-7.9l-3.7 3.7z\"/></svg>",
        ),
        (
            "Downloads",
            "banyux://downloads",
            "<svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4\"/><polyline points=\"7 10 12 15 17 10\"/><line x1=\"12\" y1=\"15\" x2=\"12\" y2=\"3\"/></svg>",
        ),
        (
            "Settings",
            "banyux://settings",
            "<svg viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><line x1=\"4\" y1=\"21\" x2=\"4\" y2=\"14\"/><line x1=\"4\" y1=\"10\" x2=\"4\" y2=\"3\"/><line x1=\"12\" y1=\"21\" x2=\"12\" y2=\"12\"/><line x1=\"12\" y1=\"8\" x2=\"12\" y2=\"3\"/><line x1=\"20\" y1=\"21\" x2=\"20\" y2=\"16\"/><line x1=\"20\" y1=\"12\" x2=\"20\" y2=\"3\"/><line x1=\"1\" y1=\"14\" x2=\"7\" y2=\"14\"/><line x1=\"9\" y1=\"8\" x2=\"15\" y2=\"8\"/><line x1=\"17\" y1=\"16\" x2=\"23\" y2=\"16\"/></svg>",
        ),
    ];

    let mut speed_html = String::new();
    for (name, href, svg_icon) in speed_dial_entries {
        speed_html.push_str(&format!(
            "<a class=\"ff-tile\" href=\"{href}\">\
               <span class=\"ff-tile-box\" aria-hidden=\"true\">{svg_icon}</span>\
               <span class=\"ff-tile-label\">{name}</span>\
             </a>",
            href = html_escape(href),
            svg_icon = svg_icon,
            name = html_escape(name),
        ));
    }

    let mut bm_chips = String::new();
    for bm in bookmarks.iter().filter(|b| !b.is_folder).take(6) {
        if let Some(url) = &bm.url {
            bm_chips.push_str(&format!(
                "<a class=\"ff-chip\" href=\"{url}\" title=\"{url}\">\
                   <span class=\"ff-chip-dot\" aria-hidden=\"true\"></span>\
                   <span>{title}</span>\
                 </a>",
                url = html_escape(url),
                title = html_escape(&bm.title),
            ));
        }
    }
    let bookmarks_sec = if bm_chips.is_empty() {
        String::new()
    } else {
        format!(
            "<section class=\"ff-recent-sec\">\
               <div class=\"ff-sec-head\">\
                 <h2 class=\"ff-sec-title\">Saved Bookmarks</h2>\
                 <a class=\"ff-sec-link\" href=\"banyux://bookmarks\">Manage</a>\
               </div>\
               <div class=\"ff-chip-grid\">{bm_chips}</div>\
             </section>"
        )
    };

    let recent_sec = if is_private {
        String::new()
    } else {
        let mut hist_chips = String::new();
        for h in recent_history.iter().take(6) {
            let label = if h.title.trim().is_empty() {
                h.url.as_str()
            } else {
                h.title.trim()
            };
            hist_chips.push_str(&format!(
                "<a class=\"ff-chip\" href=\"{url}\" title=\"{url}\">\
                   <span class=\"ff-chip-dot\" aria-hidden=\"true\"></span>\
                   <span>{label}</span>\
                 </a>",
                url = html_escape(&h.url),
                label = html_escape(label),
            ));
        }
        if hist_chips.is_empty() {
            String::new()
        } else {
            format!(
                "<section class=\"ff-recent-sec\">\
                   <div class=\"ff-sec-head\">\
                     <h2 class=\"ff-sec-title\">Recent Activity</h2>\
                     <a class=\"ff-sec-link\" href=\"banyux://history\">View all</a>\
                   </div>\
                   <div class=\"ff-chip-grid\">{hist_chips}</div>\
                 </section>"
            )
        }
    };

    let mode_tag = if is_private {
        "<span class=\"ff-brand-tag\">Private</span>"
    } else {
        ""
    };

    let brand_svg = "<svg class=\"ff-brand-mark\" viewBox=\"0 0 64 64\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\" aria-hidden=\"true\">\
      <rect x=\"4\" y=\"4\" width=\"56\" height=\"56\" rx=\"15\" fill=\"#182030\" stroke=\"#2563EB\" stroke-width=\"3\"/>\
      <circle cx=\"32\" cy=\"32\" r=\"17\" stroke=\"#3B82F6\" stroke-width=\"3\"/>\
      <ellipse cx=\"32\" cy=\"32\" rx=\"8.5\" ry=\"17\" stroke=\"#93C5FD\" stroke-width=\"2.2\"/>\
      <line x1=\"15\" y1=\"32\" x2=\"49\" y2=\"32\" stroke=\"#93C5FD\" stroke-width=\"2.2\"/>\
    </svg>";

    let search_svg = "<svg class=\"ff-search-icon\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2.2\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><circle cx=\"11\" cy=\"11\" r=\"7\"/><line x1=\"20\" y1=\"20\" x2=\"16.2\" y2=\"16.2\"/></svg>";
    let arrow_svg = "<svg width=\"16\" height=\"16\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2.3\" stroke-linecap=\"round\" stroke-linejoin=\"round\" aria-hidden=\"true\"><line x1=\"5\" y1=\"12\" x2=\"19\" y2=\"12\"/><polyline points=\"13 6 19 12 13 18\"/></svg>";

    let engine_display = cfg.default_search_engine.display_name();
    let shield_state = if cfg.adblock_enabled {
        "Tracker Shield: Active"
    } else {
        "Tracker Shield: Paused"
    };
    let https_state = if cfg.https_first {
        "HTTPS-First: Enabled"
    } else {
        "HTTPS-First: Standard"
    };

    let body = format!(
        "<div class=\"ff-home\">\
           {private_banner}\
           <div class=\"ff-brand\">\
             {brand_svg}\
             <span class=\"ff-brand-text\">\
               <span class=\"ff-brand-word\">BANYUX</span>\
               <span class=\"ff-brand-sub\">Browser</span>\
             </span>\
             {mode_tag}\
           </div>\
           <form id=\"omnibox-form\" class=\"ff-search-bar\">\
             <span class=\"ff-engine-pill\">{search_svg}<span>{engine}</span></span>\
             <input id=\"omnibox-q\" type=\"search\" placeholder=\"Search with {engine} or enter address\" autofocus aria-label=\"Address or search query\">\
             <button type=\"submit\" class=\"ff-search-submit\" aria-label=\"Go\">{arrow_svg}</button>\
           </form>\
           <p id=\"omnibox-msg\" class=\"muted omnibox-status\"></p>\
           <div class=\"ff-shortcuts\">{speed_html}</div>\
           <div class=\"bx-status-strip\">\
             <a class=\"bx-status-pill\" href=\"banyux://privacy\"><span class=\"bx-status-dot\" aria-hidden=\"true\"></span><span>{shield_state}</span></a>\
             <a class=\"bx-status-pill\" href=\"banyux://settings\"><span class=\"bx-status-dot\" aria-hidden=\"true\"></span><span>{https_state}</span></a>\
             <a class=\"bx-status-pill\" href=\"banyux://profiles\"><span class=\"bx-status-dot\" aria-hidden=\"true\"></span><span>Profiles &amp; Google Account</span></a>\
           </div>\
           {bookmarks_sec}\
           {recent_sec}\
         </div>",
        engine = html_escape(engine_display),
    );

    let script = r#"
      const form = document.getElementById("omnibox-form");
      if (form) {
        form.addEventListener("submit", async (ev) => {
          ev.preventDefault();
          const raw = (document.getElementById("omnibox-q").value || "").trim();
          if (!raw) { return; }
          const msg = document.getElementById("omnibox-msg");
          if (msg) { msg.textContent = ""; }
          try {
            const res = await window.__banyuxPost("omnibox/resolve", { input: raw });
            if (res && res.target_url) { window.location.assign(res.target_url); }
          } catch (err) {
            if (msg) { msg.textContent = err.message; }
          }
        });
      }
    "#;

    render_shell_document("newtab", "New Tab", cfg, nonce, token_opt, &body, script)
}

pub fn render_bookmarks_page(
    cfg: &AppConfig,
    bookmarks: &[BookmarkNode],
    nonce: &str,
    token_opt: Option<&CapabilityToken>,
) -> String {
    let mut rows = String::new();
    for node in bookmarks {
        let kind = if node.is_folder { "Folder" } else { "Link" };
        let url_cell = match &node.url {
            Some(u) => {
                let esc_u = html_escape(u);
                format!("<a class=\"trunc-line\" href=\"{esc_u}\" title=\"{esc_u}\">{esc_u}</a>")
            }
            None => "<span class=\"muted\">-</span>".to_string(),
        };
        let esc_title = html_escape(&node.title);
        rows.push_str(&format!(
            "<tr>\
               <td>{kind}</td>\
               <td><strong class=\"trunc-line\" title=\"{esc_title}\">{esc_title}</strong></td>\
               <td>{url_cell}</td>\
               <td><button class=\"danger bm-del\" data-id=\"{}\">Delete</button></td>\
             </tr>",
            node.id
        ));
    }
    if rows.is_empty() {
        rows.push_str(
            "<tr><td colspan=\"4\" class=\"muted\">No bookmarks in this profile.</td></tr>",
        );
    }

    let body = format!(
        "<section class=\"card\">\
           <h1>Bookmarks</h1>\
           <form id=\"bm-add-form\" class=\"row\">\
             <input id=\"bm-title\" type=\"text\" placeholder=\"Title\" required aria-label=\"Bookmark title\">\
             <input id=\"bm-url\" type=\"url\" placeholder=\"https://example.org\" required aria-label=\"Bookmark URL\">\
             <button type=\"submit\" class=\"primary\">Add Bookmark</button>\
           </form>\
           <form id=\"bm-folder-form\" class=\"row\">\
             <input id=\"bm-folder-title\" type=\"text\" placeholder=\"New Folder Name\" required aria-label=\"Folder name\">\
             <button type=\"submit\">Create Folder</button>\
           </form>\
           <p id=\"bm-status\" class=\"muted\"></p>\
         </section>\
         <section class=\"card\">\
           <table class=\"list\">\
             <thead><tr><th style=\"width:76px\">Type</th><th style=\"width:210px\">Title</th><th>URL</th><th style=\"width:96px\">Action</th></tr></thead>\
             <tbody>{rows}</tbody>\
           </table>\
         </section>"
    );

    let script = r#"
      const addForm = document.getElementById("bm-add-form");
      if (addForm) {
        addForm.addEventListener("submit", async (ev) => {
          ev.preventDefault();
          await window.__banyuxPost("bookmarks/add", {
            title: document.getElementById("bm-title").value,
            url: document.getElementById("bm-url").value
          });
          window.location.reload();
        });
      }
      const folderForm = document.getElementById("bm-folder-form");
      if (folderForm) {
        folderForm.addEventListener("submit", async (ev) => {
          ev.preventDefault();
          await window.__banyuxPost("bookmarks/create-folder", {
            title: document.getElementById("bm-folder-title").value
          });
          window.location.reload();
        });
      }
      document.querySelectorAll(".bm-del").forEach((btn) => {
        btn.addEventListener("click", async () => {
          await window.__banyuxPost("bookmarks/remove", { id: Number(btn.dataset.id) });
          window.location.reload();
        });
      });
    "#;

    render_shell_document(
        "bookmarks",
        "Bookmarks",
        cfg,
        nonce,
        token_opt,
        &body,
        script,
    )
}

pub fn render_history_page(
    cfg: &AppConfig,
    entries: &[HistoryEntry],
    nonce: &str,
    token_opt: Option<&CapabilityToken>,
) -> String {
    render_history_page_scoped(cfg, false, entries, nonce, token_opt)
}

pub fn render_history_page_scoped(
    cfg: &AppConfig,
    is_private: bool,
    entries: &[HistoryEntry],
    nonce: &str,
    token_opt: Option<&CapabilityToken>,
) -> String {
    let mut rows = String::new();
    for entry in entries {
        let esc_url = html_escape(&entry.url);
        let esc_title = html_escape(&entry.title);
        rows.push_str(&format!(
            "<tr>\
               <td>\
                 <a class=\"trunc-line\" href=\"{esc_url}\" title=\"{esc_title}\">{esc_title}</a>\
                 <div class=\"muted trunc-line\" title=\"{esc_url}\">{esc_url}</div>\
               </td>\
               <td>{}</td>\
               <td><button class=\"danger hist-del\" data-id=\"{}\">Remove</button></td>\
             </tr>",
            entry.visit_count, entry.id
        ));
    }
    if rows.is_empty() {
        let msg = if is_private {
            "Private Browsing is active - browsing history is isolated in RAM and never written to SQLite."
        } else {
            "No browsing history recorded for this profile."
        };
        rows.push_str(&format!(
            "<tr><td colspan=\"3\" class=\"muted\">{msg}</td></tr>"
        ));
    }

    let clear_btn_html = if is_private {
        "<span class=\"badge badge-priv\">Private Session (Read-Only Normal History)</span>"
    } else {
        "<button id=\"hist-clear-all\" class=\"danger\">Clear All History</button>"
    };

    let body = format!(
        "<section class=\"card\">\
           <div class=\"row\">\
             <h1 class=\"flex-title\">Browsing History</h1>\
             {clear_btn_html}\
           </div>\
           <table class=\"list\">\
             <thead><tr><th>Page</th><th class=\"col-num\">Visits</th><th class=\"col-act\">Action</th></tr></thead>\
             <tbody>{rows}</tbody>\
           </table>\
         </section>"
    );

    let script = r#"
      const clearBtn = document.getElementById("hist-clear-all");
      if (clearBtn) {
        clearBtn.addEventListener("click", async () => {
          await window.__banyuxPost("history/clear", {});
          window.location.reload();
        });
      }
      document.querySelectorAll(".hist-del").forEach((btn) => {
        btn.addEventListener("click", async () => {
          await window.__banyuxPost("history/delete", { id: Number(btn.dataset.id) });
          window.location.reload();
        });
      });
    "#;

    render_shell_document("history", "History", cfg, nonce, token_opt, &body, script)
}

pub fn render_profiles_page(
    cfg: &AppConfig,
    active_profile_id: i64,
    profiles: &[ProfileRecord],
    nonce: &str,
    token_opt: Option<&CapabilityToken>,
) -> String {
    let mut rows = String::new();
    for prof in profiles {
        let badge = if prof.id == active_profile_id {
            " <span class=\"badge\">Active</span>"
        } else {
            ""
        };
        let esc_slug = html_escape(&prof.slug);
        let esc_name = html_escape(&prof.name);
        let esc_dir = html_escape(&prof.directory);
        let open_btn =
            format!("<button class=\"prof-open\" data-slug=\"{esc_slug}\">Open Window</button>");
        let del_btn = if prof.slug == "default" {
            "<span class=\"muted\">Primary</span>".to_string()
        } else {
            format!("<button class=\"danger prof-del\" data-slug=\"{esc_slug}\">Delete</button>")
        };
        rows.push_str(&format!(
            "<tr>\
               <td><strong>{esc_name}</strong>{badge}</td>\
               <td><code>{esc_slug}</code></td>\
               <td><span class=\"muted trunc-line\" title=\"{esc_dir}\">{esc_dir}</span></td>\
               <td><div class=\"row\" style=\"margin:0\">{open_btn} {del_btn}</div></td>\
             </tr>",
        ));
    }

    let body = format!(
        "<section class=\"card\">\
           <div class=\"row\">\
             <h1 style=\"margin:0;flex:1\">Browser Profiles &amp; Google Account Sign-In</h1>\
             <a class=\"btn primary\" href=\"https://accounts.google.com/\">Sign in to Google</a>\
           </div>\
           <p class=\"muted\">Each profile owns an isolated Chromium cookie jar, persistent Google / YouTube / Gmail login session, cache, extensions, site permissions, and SQLite scope.</p>\
           <form id=\"prof-create-form\" class=\"row\">\
             <input id=\"prof-slug\" type=\"text\" placeholder=\"slug (e.g. work, kuliah)\" required aria-label=\"Profile slug\">\
             <input id=\"prof-name\" type=\"text\" placeholder=\"Display Name (e.g. Work Profile)\" required aria-label=\"Profile display name\">\
             <button type=\"submit\" class=\"primary\">Create Profile</button>\
           </form>\
           <p id=\"prof-err\" class=\"muted\"></p>\
         </section>\
         <section class=\"card\">\
           <table class=\"list\">\
             <thead><tr><th class=\"col-med\">Name</th><th class=\"col-act\">Slug</th><th>Isolated Directory</th><th class=\"col-wide-act\">Actions</th></tr></thead>\
             <tbody>{rows}</tbody>\
           </table>\
         </section>"
    );

    let script = r#"
      const form = document.getElementById("prof-create-form");
      if (form) {
        form.addEventListener("submit", async (ev) => {
          ev.preventDefault();
          const errEl = document.getElementById("prof-err");
          try {
            await window.__banyuxPost("profiles/create", {
              slug: document.getElementById("prof-slug").value,
              name: document.getElementById("prof-name").value
            });
            window.location.reload();
          } catch (err) {
            if (errEl) { errEl.textContent = err.message; }
          }
        });
      }
      document.querySelectorAll(".prof-open").forEach((btn) => {
        btn.addEventListener("click", async () => {
          const errEl = document.getElementById("prof-err");
          try {
            await window.__banyuxPost("profiles/launch", { slug: btn.dataset.slug });
          } catch (err) {
            if (errEl) { errEl.textContent = err.message; }
          }
        });
      });
      document.querySelectorAll(".prof-del").forEach((btn) => {
        btn.addEventListener("click", async () => {
          await window.__banyuxPost("profiles/delete", { slug: btn.dataset.slug });
          window.location.reload();
        });
      });
    "#;

    render_shell_document("profiles", "Profiles", cfg, nonce, token_opt, &body, script)
}

pub fn render_settings_page(
    cfg: &AppConfig,
    nonce: &str,
    token_opt: Option<&CapabilityToken>,
) -> String {
    let custom_name = cfg
        .custom_search_engine
        .as_ref()
        .map(|c| c.name.as_str())
        .unwrap_or("");
    let custom_tpl = cfg
        .custom_search_engine
        .as_ref()
        .map(|c| c.url_template.as_str())
        .unwrap_or("");

    let sel = |expected: &str, actual: &str| -> &'static str {
        if expected == actual {
            " selected"
        } else {
            ""
        }
    };
    let chk = |flag: bool| -> &'static str {
        if flag {
            " checked"
        } else {
            ""
        }
    };

    let engine_str = cfg.default_search_engine.as_str();
    let theme_str = theme_attr(cfg.theme);

    let body = format!(
        "<section class=\"card\">\
           <h1>Browser Settings</h1>\
           <form id=\"settings-form\">\
             <div class=\"row\"><label>Homepage <input id=\"st-homepage\" type=\"text\" value=\"{homepage}\"></label></div>\
             <div class=\"row\"><label>Default Profile Slug <input id=\"st-profile\" type=\"text\" value=\"{def_prof}\"></label></div>\
             <div class=\"row\"><label>Search Engine \
               <select id=\"st-engine\">\
                 <option value=\"duckduckgo\"{s_ddg}>DuckDuckGo</option>\
                 <option value=\"google\"{s_ggl}>Google</option>\
                 <option value=\"bing\"{s_bng}>Bing</option>\
                 <option value=\"custom\"{s_cst}>Custom (HTTPS)</option>\
               </select></label>\
             </div>\
             <div class=\"row\">\
               <input id=\"st-cname\" type=\"text\" placeholder=\"Custom Engine Name\" value=\"{cname}\">\
               <input id=\"st-ctpl\" type=\"text\" placeholder=\"https://example.org/search?q={{searchTerms}}\" value=\"{ctpl}\">\
             </div>\
             <div class=\"row\"><label>Theme \
               <select id=\"st-theme\">\
                 <option value=\"system\"{t_sys}>System</option>\
                 <option value=\"dark\"{t_drk}>Dark</option>\
                 <option value=\"light\"{t_lgt}>Light</option>\
               </select></label>\
             </div>\
             <div class=\"row\"><label><input id=\"st-https\" type=\"checkbox\"{c_https}> HTTPS-First Navigation</label></div>\
             <div class=\"row\"><label><input id=\"st-adblock\" type=\"checkbox\"{c_adb}> Built-in Ad &amp; Tracker Blocking</label></div>\
             <div class=\"row\"><label><input id=\"st-restore\" type=\"checkbox\"{c_rst}> Restore Previous Session on Startup</label></div>\
             <button type=\"submit\" class=\"primary\">Save Settings</button>\
             <span id=\"st-msg\" class=\"muted\"></span>\
           </form>\
         </section>\
         <section id=\"passwords\" class=\"card\">\
           <h2>Passwords &amp; Credentials (MVP Security Policy)</h2>\
           <div class=\"notice\">\
             Built-in password storage is disabled in MVP until OS Secret Service / <code>libsecret</code> \
             integration and profile key-ring auditing are complete. BANYUX Browser never stores plaintext \
             passwords in SQLite or creates custom encryption schemes.\
           </div>\
         </section>",
        homepage = html_escape(&cfg.homepage),
        def_prof = html_escape(&cfg.default_profile),
        s_ddg = sel("duckduckgo", engine_str),
        s_ggl = sel("google", engine_str),
        s_bng = sel("bing", engine_str),
        s_cst = sel("custom", engine_str),
        cname = html_escape(custom_name),
        ctpl = html_escape(custom_tpl),
        t_sys = sel("system", theme_str),
        t_drk = sel("dark", theme_str),
        t_lgt = sel("light", theme_str),
        c_https = chk(cfg.https_first),
        c_adb = chk(cfg.adblock_enabled),
        c_rst = chk(cfg.restore_previous_session),
    );

    let script = r#"
      const form = document.getElementById("settings-form");
      if (form) {
        form.addEventListener("submit", async (ev) => {
          ev.preventDefault();
          const msg = document.getElementById("st-msg");
          const engine = document.getElementById("st-engine").value;
          const cname = document.getElementById("st-cname").value.trim();
          const ctpl = document.getElementById("st-ctpl").value.trim();
          const payload = {
            homepage: document.getElementById("st-homepage").value.trim(),
            default_profile: document.getElementById("st-profile").value.trim(),
            default_search_engine: engine,
            custom_search_engine: (engine === "custom" || ctpl.length > 0)
              ? { name: cname || "Custom", url_template: ctpl }
              : null,
            https_first: document.getElementById("st-https").checked,
            theme: document.getElementById("st-theme").value,
            adblock_enabled: document.getElementById("st-adblock").checked,
            restore_previous_session: document.getElementById("st-restore").checked
          };
          try {
            await window.__banyuxPost("settings/update", payload);
            if (msg) { msg.textContent = "Saved."; }
            window.location.reload();
          } catch (err) {
            if (msg) { msg.textContent = err.message; }
          }
        });
      }
    "#;

    render_shell_document("settings", "Settings", cfg, nonce, token_opt, &body, script)
}

pub fn render_crash_page(
    cfg: &AppConfig,
    crashed_url: Option<&str>,
    reason: Option<&str>,
    nonce: &str,
) -> String {
    let safe_target = crashed_url
        .filter(|u| {
            u.starts_with("https://") || u.starts_with("http://") || u.starts_with("banyux://")
        })
        .unwrap_or("banyux://newtab");
    let safe_reason = reason.unwrap_or("renderer_process_terminated");

    let body = format!(
        "<section class=\"card\">\
           <div class=\"notice danger\">\
             <h1>Tab Renderer Terminated</h1>\
             <p>The sandboxed renderer subprocess for this tab exited unexpectedly (<code>{}</code>). \
             Other tabs, profiles, and the BANYUX Browser process remain unaffected.</p>\
           </div>\
           <div class=\"row\">\
             <a class=\"btn\" href=\"{}\">Reload Page</a>\
             <a class=\"btn\" href=\"banyux://newtab\">Return to New Tab</a>\
           </div>\
         </section>",
        html_escape(safe_reason),
        html_escape(safe_target)
    );

    render_shell_document("crash", "Tab Crashed", cfg, nonce, None, &body, "")
}

pub fn render_downloads_page(
    cfg: &AppConfig,
    is_private: bool,
    downloads: &[DownloadRecord],
    nonce: &str,
    token_opt: Option<&CapabilityToken>,
) -> String {
    let priv_note = if is_private {
        "<div class=\"notice private\">Private-session downloads are tracked strictly in RAM (zero SQLite entries) and cleared from this list when all private windows for this profile close.</div>"
    } else {
        ""
    };

    let mut rows = String::new();
    for dl in downloads {
        let sha_html = match &dl.sha256 {
            Some(sum) => format!("<code>{}</code>", html_escape(sum)),
            None if dl.state == DownloadState::Completed => format!(
                "<button class=\"dl-sha\" data-id=\"{}\">Calculate SHA-256</button>",
                dl.id
            ),
            None => "<span class=\"muted\">Not calculated</span>".to_string(),
        };

        let mut actions = String::new();
        match dl.state {
            DownloadState::InProgress => {
                actions.push_str(&format!(
                    "<button class=\"dl-ctrl\" data-id=\"{id}\" data-act=\"pause\">Pause</button> \
                     <button class=\"danger dl-ctrl\" data-id=\"{id}\" data-act=\"cancel\">Cancel</button>",
                    id = dl.id
                ));
            }
            DownloadState::Paused => {
                actions.push_str(&format!(
                    "<button class=\"dl-ctrl\" data-id=\"{id}\" data-act=\"resume\">Resume</button> \
                     <button class=\"danger dl-ctrl\" data-id=\"{id}\" data-act=\"cancel\">Cancel</button>",
                    id = dl.id
                ));
            }
            DownloadState::Completed => {
                actions.push_str(&format!(
                    "<button class=\"dl-open\" data-id=\"{id}\">Open File</button> \
                     <button class=\"dl-folder\" data-id=\"{id}\">Open Folder</button>",
                    id = dl.id
                ));
            }
            DownloadState::Cancelled | DownloadState::Failed => {
                if let Some(err) = &dl.error_message {
                    actions.push_str(&format!(
                        "<span class=\"muted\">{}</span>",
                        html_escape(err)
                    ));
                }
            }
        }

        let esc_file = html_escape(&dl.filename);
        let esc_url = html_escape(&dl.url);
        let esc_dest = html_escape(&dl.destination);
        rows.push_str(&format!(
            "<tr>\
               <td>\
                 <strong class=\"trunc-line\" title=\"{esc_file}\">{esc_file}</strong>\
                 <div class=\"muted trunc-line\" title=\"{esc_url}\">Source: {esc_url}</div>\
                 <div class=\"muted trunc-line\" title=\"{esc_dest}\">Path: {esc_dest}</div>\
               </td>\
               <td><code>{}</code><div class=\"muted\">{} / {} B</div></td>\
               <td>{sha_html}</td>\
               <td>{actions}</td>\
             </tr>",
            dl.state.as_str(),
            dl.received_bytes,
            dl.total_bytes,
        ));
    }
    if rows.is_empty() {
        rows.push_str(
            "<tr><td colspan=\"4\" class=\"muted\">No downloads recorded in this session/profile.</td></tr>",
        );
    }

    let body = format!(
        "{priv_note}\
         <section class=\"card\">\
           <h1>Downloads</h1>\
           <p id=\"dl-msg\" class=\"muted\"></p>\
           <table class=\"list\">\
             <thead><tr><th>File &amp; Source</th><th class=\"col-med\">Progress</th><th class=\"col-med\">SHA-256 Checksum</th><th class=\"col-wide-act\">Actions</th></tr></thead>\
             <tbody>{rows}</tbody>\
           </table>\
         </section>"
    );

    let script = r#"
      const msgEl = document.getElementById("dl-msg");
      document.querySelectorAll(".dl-ctrl").forEach((btn) => {
        btn.addEventListener("click", async () => {
          await window.__banyuxPost("downloads/control", {
            id: Number(btn.dataset.id),
            action: btn.dataset.act
          });
          window.location.reload();
        });
      });
      document.querySelectorAll(".dl-sha").forEach((btn) => {
        btn.addEventListener("click", async () => {
          try {
            await window.__banyuxPost("downloads/compute-sha256", { id: Number(btn.dataset.id) });
            window.location.reload();
          } catch (err) {
            if (msgEl) { msgEl.textContent = err.message; }
          }
        });
      });
      document.querySelectorAll(".dl-open").forEach((btn) => {
        btn.addEventListener("click", async () => {
          const id = Number(btn.dataset.id);
          try {
            const res = await window.__banyuxPost("downloads/open-file", { id, confirm_executable: false });
            if (res.requires_confirmation) {
              const ok = window.confirm("Security warning: '" + res.filename + "' is an executable or package. Open anyway?");
              if (ok) {
                await window.__banyuxPost("downloads/open-file", { id, confirm_executable: true });
              }
            }
          } catch (err) {
            if (msgEl) { msgEl.textContent = err.message; }
          }
        });
      });
      document.querySelectorAll(".dl-folder").forEach((btn) => {
        btn.addEventListener("click", async () => {
          try {
            await window.__banyuxPost("downloads/open-folder", { id: Number(btn.dataset.id) });
          } catch (err) {
            if (msgEl) { msgEl.textContent = err.message; }
          }
        });
      });
    "#;

    render_shell_document(
        "downloads",
        "Downloads",
        cfg,
        nonce,
        token_opt,
        &body,
        script,
    )
}

pub fn render_privacy_page(
    cfg: &AppConfig,
    domain_rules_count: usize,
    blocked_requests_count: u64,
    allowlisted_hosts: &[String],
    permissions: &[SitePermissionRecord],
    nonce: &str,
    token_opt: Option<&CapabilityToken>,
) -> String {
    render_privacy_page_with_prompt(
        cfg,
        false,
        domain_rules_count,
        blocked_requests_count,
        allowlisted_hosts,
        permissions,
        None,
        nonce,
        token_opt,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_privacy_page_with_prompt(
    cfg: &AppConfig,
    is_private: bool,
    domain_rules_count: usize,
    blocked_requests_count: u64,
    allowlisted_hosts: &[String],
    permissions: &[SitePermissionRecord],
    pending_protocol: Option<(&str, &str)>,
    nonce: &str,
    token_opt: Option<&CapabilityToken>,
) -> String {
    let mut allow_rows = String::new();
    for host in allowlisted_hosts {
        allow_rows.push_str(&format!(
            "<tr>\
               <td><code>{}</code></td>\
               <td><button class=\"danger adb-rm\" data-host=\"{}\">Remove</button></td>\
             </tr>",
            html_escape(host),
            html_escape(host)
        ));
    }
    if allow_rows.is_empty() {
        allow_rows.push_str(
            "<tr><td colspan=\"2\" class=\"muted\">No sites allowlisted (protection active everywhere).</td></tr>",
        );
    }

    let mut perm_rows = String::new();
    for rec in permissions {
        perm_rows.push_str(&format!(
            "<tr>\
               <td><code>{}</code></td>\
               <td>{}</td>\
               <td><strong>{}</strong></td>\
               <td><button class=\"danger perm-rev\" data-origin=\"{}\" data-kind=\"{}\">Revoke</button></td>\
             </tr>",
            html_escape(&rec.origin),
            html_escape(&rec.permission_type),
            html_escape(rec.decision.as_str()),
            html_escape(&rec.origin),
            html_escape(&rec.permission_type),
        ));
    }
    if perm_rows.is_empty() {
        perm_rows.push_str(
            "<tr><td colspan=\"4\" class=\"muted\">No stored site permission overrides in this scope (default policy: Ask on user gesture, Deny unexpected background access).</td></tr>",
        );
    }

    let (prefill_origin, prefill_perm, confirm_banner) = match pending_protocol {
        Some((scheme, origin)) => {
            let safe_scheme: String = scheme
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, '+' | '-' | '.'))
                .collect();
            let perm_key = format!("external_protocol:{}", safe_scheme.to_ascii_lowercase());
            let banner = format!(
                "<p class=\"warn\"><strong>External Application Confirmation Required:</strong> \
                 Origin <code>{}</code> requested to launch external protocol <code>{}:</code>. \
                 Review and save an explicit Allow or Deny rule below before re-opening the link.</p>",
                html_escape(origin),
                html_escape(&safe_scheme)
            );
            (html_escape(origin), html_escape(&perm_key), banner)
        }
        None => (String::new(), "notifications".to_string(), String::new()),
    };

    let scope_label = if is_private {
        "Ephemeral Private Session Site Permissions (RAM-Only)"
    } else {
        "Per-Profile Site Permissions"
    };

    let body = format!(
        "<section class=\"card\">\
           <h1>Privacy, Ad/Tracker Protection &amp; Site Permissions</h1>\
           <p>Built-in Ad &amp; Tracker Blocking: <strong>{adb_state}</strong> \
              ({domain_rules_count} domain filters active, <strong>{blocked_requests_count}</strong> tracker requests blocked this session).</p>\
           <form id=\"adb-allow-form\" class=\"row\">\
             <input id=\"adb-host\" type=\"text\" placeholder=\"example.org (disable blocker on site)\" required aria-label=\"Allowlist hostname\">\
             <button type=\"submit\">Add to Allowlist</button>\
           </form>\
           <table class=\"list\">\
             <thead><tr><th>Allowlisted Site</th><th>Action</th></tr></thead>\
             <tbody>{allow_rows}</tbody>\
           </table>\
         </section>\
         <section class=\"card\">\
           <h2>{scope_label}</h2>\
           {confirm_banner}\
           <form id=\"perm-set-form\" class=\"row\" style=\"margin-bottom:12px\">\
             <input id=\"perm-origin\" type=\"text\" value=\"{prefill_origin}\" placeholder=\"https://example.org\" required aria-label=\"Origin URL\">\
             <input id=\"perm-type\" type=\"text\" value=\"{prefill_perm}\" placeholder=\"camera | notifications | external_protocol:mailto\" required aria-label=\"Permission type\">\
             <select id=\"perm-decision\" aria-label=\"Permission decision\">\
               <option value=\"allow\">Allow</option>\
               <option value=\"deny\">Deny</option>\
             </select>\
             <button type=\"submit\">Save Permission Rule</button>\
           </form>\
           <table class=\"list\">\
             <thead><tr><th>Origin</th><th>Permission</th><th>Decision</th><th>Action</th></tr></thead>\
             <tbody>{perm_rows}</tbody>\
           </table>\
         </section>",
        adb_state = if cfg.adblock_enabled { "Enabled" } else { "Disabled" },
    );

    let script = r#"
      const allowForm = document.getElementById("adb-allow-form");
      if (allowForm) {
        allowForm.addEventListener("submit", async (ev) => {
          ev.preventDefault();
          await window.__banyuxPost("privacy/allowlist-add", {
            host: document.getElementById("adb-host").value
          });
          window.location.reload();
        });
      }
      const permSetForm = document.getElementById("perm-set-form");
      if (permSetForm) {
        permSetForm.addEventListener("submit", async (ev) => {
          ev.preventDefault();
          await window.__banyuxPost("privacy/permission-set", {
            origin: document.getElementById("perm-origin").value,
            permission_type: document.getElementById("perm-type").value,
            decision: document.getElementById("perm-decision").value
          });
          window.location.reload();
        });
      }
      document.querySelectorAll(".adb-rm").forEach((btn) => {
        btn.addEventListener("click", async () => {
          await window.__banyuxPost("privacy/allowlist-remove", { host: btn.dataset.host });
          window.location.reload();
        });
      });
      document.querySelectorAll(".perm-rev").forEach((btn) => {
        btn.addEventListener("click", async () => {
          await window.__banyuxPost("privacy/permission-revoke", {
            origin: btn.dataset.origin,
            permission_type: btn.dataset.kind
          });
          window.location.reload();
        });
      });
    "#;

    render_shell_document(
        "privacy",
        "Privacy & Permissions",
        cfg,
        nonce,
        token_opt,
        &body,
        script,
    )
}

pub fn render_extensions_page(
    cfg: &AppConfig,
    extensions: &[ExtensionRecord],
    matrix: &[ExtensionApiMatrixEntry],
    nonce: &str,
    token_opt: Option<&CapabilityToken>,
) -> String {
    let mut ext_rows = String::new();
    for ext in extensions {
        let perms = if ext.permissions.is_empty() && ext.host_permissions.is_empty() {
            "<span class=\"muted\">None declared</span>".to_string()
        } else {
            let mut all = ext.permissions.clone();
            all.extend(ext.host_permissions.clone());
            html_escape(&all.join(", "))
        };
        let state_label = if ext.enabled { "Enabled" } else { "Disabled" };
        let toggle_label = if ext.enabled { "Disable" } else { "Enable" };
        let next_enabled = if ext.enabled { "false" } else { "true" };
        let priv_label = if ext.allow_in_private {
            "Allowed in Private"
        } else {
            "Off in Private"
        };
        let next_priv = if ext.allow_in_private {
            "false"
        } else {
            "true"
        };

        ext_rows.push_str(&format!(
            "<tr>\
               <td><strong>{}</strong> <code>v{}</code> <code>MV{}</code><div class=\"muted\">{}</div></td>\
               <td>{}</td>\
               <td><strong>{}</strong><div class=\"muted\">{}</div></td>\
               <td>\
                 <button class=\"ext-toggle\" data-slug=\"{slug}\" data-enabled=\"{next_enabled}\">{toggle_label}</button> \
                 <button class=\"ext-priv\" data-slug=\"{slug}\" data-allow=\"{next_priv}\">Toggle Private</button> \
                 <button class=\"danger ext-rm\" data-slug=\"{slug}\">Remove</button>\
               </td>\
             </tr>",
            html_escape(&ext.name),
            html_escape(&ext.version),
            ext.manifest_version,
            html_escape(&ext.description),
            perms,
            state_label,
            priv_label,
            slug = html_escape(&ext.slug),
        ));
    }
    if ext_rows.is_empty() {
        ext_rows.push_str(
            "<tr><td colspan=\"4\" class=\"muted\">No unpacked extensions installed in this profile.</td></tr>",
        );
    }

    let mut matrix_rows = String::new();
    for item in matrix {
        matrix_rows.push_str(&format!(
            "<tr><td><code>{}</code></td><td><strong>{}</strong></td><td class=\"muted\">{}</td></tr>",
            html_escape(&item.api),
            html_escape(item.status.label()),
            html_escape(&item.verification_notes),
        ));
    }

    let body = format!(
        "<section class=\"card\">\
           <div class=\"row\">\
             <h1 style=\"margin:0;flex:1\">Extensions (CEF Chrome Runtime)</h1>\
             <a class=\"btn\" href=\"chrome://extensions\">Open Chromium Runtime Extensions Panel</a>\
           </div>\
           <div class=\"notice\">\
             BANYUX Browser supports unpacked Manifest V3 extensions through CEF Chrome Runtime. \
             It does not claim universal Chrome Web Store compatibility; extensions are disabled in Private Browsing unless explicitly allowed. \
             Changes to startup <code>--load-extension</code> directories take full effect on next profile launch (live toolbar pinning &amp; service workers are also available at <code>chrome://extensions</code>).\
           </div>\
           <form id=\"ext-install-form\" class=\"row\">\
             <input id=\"ext-slug\" type=\"text\" placeholder=\"slug (e.g. ublock-dev)\" required aria-label=\"Extension slug\">\
             <input id=\"ext-dir\" type=\"text\" placeholder=\"/absolute/path/to/unpacked-extension\" required aria-label=\"Unpacked directory path\">\
             <button type=\"submit\" class=\"primary\">Install Unpacked</button>\
           </form>\
           <p id=\"ext-msg\" class=\"muted\"></p>\
           <table class=\"list\">\
             <thead><tr><th>Extension</th><th>Declared Permissions</th><th>Status</th><th>Actions</th></tr></thead>\
             <tbody>{ext_rows}</tbody>\
           </table>\
         </section>\
         <section class=\"card\">\
           <h2>Empirically Tested Chrome Extension API Matrix</h2>\
           <table class=\"list\">\
             <thead><tr><th>API</th><th>Status</th><th>Verification Scope</th></tr></thead>\
             <tbody>{matrix_rows}</tbody>\
           </table>\
         </section>"
    );

    let script = r#"
      const msgEl = document.getElementById("ext-msg");
      const form = document.getElementById("ext-install-form");
      if (form) {
        form.addEventListener("submit", async (ev) => {
          ev.preventDefault();
          try {
            await window.__banyuxPost("extensions/install-unpacked", {
              slug: document.getElementById("ext-slug").value.trim(),
              source_dir: document.getElementById("ext-dir").value.trim()
            });
            window.location.reload();
          } catch (err) {
            if (msgEl) { msgEl.textContent = err.message; }
          }
        });
      }
      document.querySelectorAll(".ext-toggle").forEach((btn) => {
        btn.addEventListener("click", async () => {
          await window.__banyuxPost("extensions/toggle", {
            slug: btn.dataset.slug,
            enabled: btn.dataset.enabled === "true"
          });
          window.location.reload();
        });
      });
      document.querySelectorAll(".ext-priv").forEach((btn) => {
        btn.addEventListener("click", async () => {
          await window.__banyuxPost("extensions/allow-private", {
            slug: btn.dataset.slug,
            allow_in_private: btn.dataset.allow === "true"
          });
          window.location.reload();
        });
      });
      document.querySelectorAll(".ext-rm").forEach((btn) => {
        btn.addEventListener("click", async () => {
          await window.__banyuxPost("extensions/remove", { slug: btn.dataset.slug });
          window.location.reload();
        });
      });
    "#;

    render_shell_document(
        "extensions",
        "Extensions",
        cfg,
        nonce,
        token_opt,
        &body,
        script,
    )
}

pub fn render_diagnostics_page(
    cfg: &AppConfig,
    snapshot: &ProcessTreeSnapshot,
    sqlite_size_bytes: u64,
    nonce: &str,
    token_opt: Option<&CapabilityToken>,
) -> String {
    let mut rows = String::new();
    for entry in &snapshot.entries {
        let sb_badge = if entry.seccomp_mode == 2 {
            "<code>Seccomp: 2 (Active)</code>"
        } else {
            "<span class=\"muted\">Coordinator / Host</span>"
        };
        rows.push_str(&format!(
            "<tr>\
               <td><code>{}</code></td>\
               <td><strong>{}</strong></td>\
               <td>{sb_badge}</td>\
               <td>{} KiB ({:.1} MiB)</td>\
               <td class=\"muted\">{} KiB</td>\
             </tr>",
            entry.pid,
            html_escape(entry.role.label()),
            entry.pss_kib,
            (entry.pss_kib as f64) / 1024.0,
            entry.rss_kib,
        ));
    }

    let body = format!(
        "<section class=\"card\">\
           <div class=\"row\">\
             <h1 style=\"margin:0;flex:1\">Resource &amp; Sandbox Diagnostics</h1>\
             <a class=\"btn\" href=\"banyux://diagnostics\">Refresh On-Demand</a>\
           </div>\
           <p class=\"muted\">Sampled directly from Linux <code>/proc/&lt;pid&gt;/smaps_rollup</code> (Proportional Set Size) with zero background timers when this page is closed.</p>\
           <ul>\
             <li><strong>Engine:</strong> CEF <code>158.0.7</code> / Chromium <code>158.0.8127.108</code> (<code>CEF_RUNTIME_STYLE_CHROME</code>)</li>\
             <li><strong>Total Process Tree PSS (Actual Physical RAM):</strong> <strong>{} KiB ({:.1} MiB)</strong> across {} processes</li>\
             <li><strong>Summed VmRSS (Task Manager sum, shared libcef.so double-counted):</strong> {} KiB ({:.1} MiB)</li>\
             <li><strong>Renderer Seccomp-BPF Sandbox:</strong> <strong>{}</strong> ({} active renderer processes)</li>\
             <li><strong>WAL SQLite Database Size:</strong> {} KiB</li>\
           </ul>\
         </section>\
         <section class=\"card\">\
           <h2>Live Browser Process Tree</h2>\
           <table class=\"list\">\
             <thead><tr><th>PID</th><th>Role</th><th>Linux Sandbox</th><th>Actual PSS</th><th>VmRSS</th></tr></thead>\
             <tbody>{rows}</tbody>\
           </table>\
         </section>",
        snapshot.total_pss_kib,
        (snapshot.total_pss_kib as f64) / 1024.0,
        snapshot.total_processes,
        snapshot.total_rss_kib,
        (snapshot.total_rss_kib as f64) / 1024.0,
        if snapshot.all_renderers_seccomp_sandboxed {
            "Verified Active (Seccomp: 2)"
        } else if snapshot.renderer_processes == 0 {
            "No External Renderer Active"
        } else {
            "Degraded"
        },
        snapshot.renderer_processes,
        sqlite_size_bytes / 1024,
    );

    render_shell_document(
        "diagnostics",
        "Diagnostics",
        cfg,
        nonce,
        token_opt,
        &body,
        "",
    )
}

pub fn render_about_page(
    cfg: &AppConfig,
    nonce: &str,
    token_opt: Option<&CapabilityToken>,
) -> String {
    let brand_svg = "<svg class=\"ff-brand-mark brand-about-mark\" viewBox=\"0 0 64 64\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\" aria-hidden=\"true\">\
      <rect x=\"4\" y=\"4\" width=\"56\" height=\"56\" rx=\"15\" fill=\"#182030\" stroke=\"#2563EB\" stroke-width=\"3\"/>\
      <circle cx=\"32\" cy=\"32\" r=\"17\" stroke=\"#3B82F6\" stroke-width=\"3\"/>\
      <ellipse cx=\"32\" cy=\"32\" rx=\"8.5\" ry=\"17\" stroke=\"#93C5FD\" stroke-width=\"2.2\"/>\
      <line x1=\"15\" y1=\"32\" x2=\"49\" y2=\"32\" stroke=\"#93C5FD\" stroke-width=\"2.2\"/>\
    </svg>";

    let body = format!(
        "<section class=\"card\">\
           <div class=\"row row-about-head\">\
             {brand_svg}\
             <div>\
               <h1 class=\"flex-title\">BANYUX Browser</h1>\
               <div class=\"muted\">Version <code>{}</code> | Application ID <code>org.banyux.Browser</code></div>\
             </div>\
           </div>\
           <p>BANYUX Browser adalah browser desktop modern berbasis Chromium dan Rust yang dirancang khusus untuk ekosistem <strong>BANYUX OS</strong> serta distribusi Linux modern.</p>\
           <ul class=\"clean-list\">\
             <li><span><strong>Application Shell &amp; Core</strong></span><span>Rust (Native CEF Views + SQLite WAL)</span></li>\
             <li><span><strong>Web Rendering Engine</strong></span><span>Chromium <code>158.0.8127.108</code> (CEF <code>158.0.7</code> Chrome Runtime)</span></li>\
             <li><span><strong>Security Architecture</strong></span><span>Linux Seccomp-BPF Sandbox + Full Site Isolation</span></li>\
             <li><span><strong>Extension Support</strong></span><span>Chromium Manifest V3 Extensions</span></li>\
             <li><span><strong>Default Search Engine</strong></span><span>{}</span></li>\
             <li><span><strong>License</strong></span><span>GPL-3.0-or-later (Original Code) + Chromium/CEF Third-Party Licenses</span></li>\
           </ul>\
           <div class=\"row row-about-actions\">\
             <a class=\"btn primary\" href=\"banyux://diagnostics\">Lihat Diagnostik RAM &amp; Sandbox</a>\
             <a class=\"btn\" href=\"banyux://settings\">Pengaturan Browser</a>\
             <a class=\"btn\" href=\"banyux://profiles\">Kelola Profil</a>\
           </div>\
         </section>",
        env!("CARGO_PKG_VERSION"),
        html_escape(cfg.default_search_engine.display_name()),
    );

    render_shell_document(
        "about",
        "About BANYUX Browser",
        cfg,
        nonce,
        token_opt,
        &body,
        "",
    )
}
