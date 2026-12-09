# BANYUX Browser - Isolated Profiles & Private Browsing Architecture

## 1. True Multi-Profile Isolation

BANYUX Browser enforces complete storage and browser-context separation across profiles (`default`, `work`, `personal`, or custom slugs):

1. **Slug Validation & Direct-Child Layout (`browser_common::paths::validate_profile_slug`):**
   - Every profile slug must match `^[a-z0-9][a-z0-9_-]{0,31}$`.
   - Path traversal (`../etc`, `a/b`, `.hidden`, `-flag`) is rejected before path construction.
   - `CefSettings.root_cache_path` is `~/.config/banyux-browser/profiles`, and each persistent profile directory is a single-level direct child `~/.config/banyux-browser/profiles/<slug>` created with `0700` permissions and `O_NOFOLLOW` symlink verification.
2. **Engine Context Isolation (`CefRequestContext`):**
   - Each profile binds to its own `CefRequestContext`, isolating cookies, HTTP cache, `localStorage`, `IndexedDB`, service workers, and TLS session state at the Chromium network/storage service level.
3. **Application Database Isolation (`profile_id`):**
   - Bookmarks, browsing history, downloads, site permissions, closed tabs, and unpacked extension catalogs are strictly scoped by `profile_id` with `ON DELETE CASCADE` foreign keys.

---

## 2. Per-Profile Ref-Counted Private Browsing (`PrivateSessionManager`)

Private Browsing (`Ctrl+Shift+N` or `banyux-browser --private --profile <slug>`) uses an isolated in-memory session keyed by `source_profile_id`:

- **Ephemeral `CefRequestContext`:** Created with `cache_path = ""` and `persist_session_cookies = 0` so cookies, local storage, and HTTP cache live solely in memory and never mix with either the normal profile or another profile's private windows.
- **Zero-SQLite Guarantee:**
  - `HistoryService::record_visit` is a strict no-op when `is_private == true`.
  - `TabSessionService::close_tab` writes `0` rows to `closed_tabs` when `is_private == true`.
  - `DownloadService` stores private download records and progress exclusively in `PrivateSessionManager::ephemeral_downloads` (`0` rows written to SQLite `downloads`, even if the process crashes mid-session).
- **Multi-Window Reference Counting:**
  - `PrivateSessionManager` tracks `active_windows` per `source_profile_id`.
  - If two private windows are open in `work`, closing the first (`2 -> 1`) keeps the remaining private window's session cookies and ephemeral download list intact.
  - Closing the last private window for `work` (`1 -> 0`) drops `work`'s in-memory `CefRequestContext` and wipes its RAM metadata without disturbing any active private window in `personal`.
- **Extensions Disabled by Default:** Unpacked extensions are excluded from private sessions unless explicitly opted in per extension (`allow_in_private`).

---

## 3. Honest Privacy Disclosure

`banyux://newtab?mode=private` explicitly informs users that Private Browsing isolates local device history, cookies, and cache after all private windows close, and **does not** provide network anonymity from visited websites, workplace/router administrators, or ISPs.
