# BANYUX Browser — Storage Architecture & WAL SQLite Schema

## 1. XDG Base Directory Layout

BANYUX Browser separates configuration, application database, unpacked extensions, logs, cache, and Chromium-owned profile storage across standard Linux XDG directories:

| Purpose | Default Path | Permissions & Policy |
|---|---|---|
| Configuration TOML | `~/.config/banyux-browser/config.toml` | `0600`, `O_NOFOLLOW` atomic temp-file rename, corrupt-file self-healing to `.toml.corrupt`. |
| Chromium Profiles Root | `~/.config/banyux-browser/profiles/` | `0700`, `CefSettings.root_cache_path`. |
| Per-Profile Engine Data | `~/.config/banyux-browser/profiles/<slug>/` | `0700`, owned exclusively by Chromium (`Cookies`, HTTP cache, `IndexedDB`); never edited by Rust. |
| WAL SQLite Database | `~/.local/share/banyux-browser/browser.db` | `0600`, `PRAGMA journal_mode = WAL`, `foreign_keys = ON`. |
| Unpacked Extensions | `~/.local/share/banyux-browser/extensions/p<id>/<slug>/` | `0700`, validated `O_NOFOLLOW` copy outside `profiles/` so CEF `root_cache_path` stays clean. |
| Rotating Application Logs | `~/.local/share/banyux-browser/logs/{browser.log,crash.log}` | `0600`, `2 MiB × 3` rotation with automatic URL/cookie/token/password redaction. |
| Application Cache | `~/.cache/banyux-browser/` | `0700`, separated from profile and configuration directories. |

---

## 2. Dedicated Single-Writer SQLite Worker (`browser-storage`)

To ensure database queries never block CEF's UI or IO threads and prevent `SQLITE_BUSY` contention:
- `StorageWorker::spawn` opens `browser.db` on a dedicated background thread (`banyux-sqlite-worker`) with `busy_timeout = 5000 ms`, `PRAGMA journal_mode = WAL`, `PRAGMA synchronous = NORMAL`, and `PRAGMA foreign_keys = ON`.
- Migrations are tracked in `schema_migrations (version, applied_at)` and applied inside an atomic SQLite transaction.
- `StorageWorker::shutdown` runs `PRAGMA wal_checkpoint(PASSIVE)` and joins the worker thread cleanly on browser exit.

---

## 3. SQLite Schema (`migrations/0001_initial_schema.sql`)

All seven application tables are indexed for the exact queries used by BANYUX Browser:

1. **`profiles`:** `id`, `slug` (`UNIQUE`), `name`, `directory`, `created_at`, `updated_at`.
2. **`bookmarks`:** `id`, `profile_id` (`FK -> profiles.id`), `parent_id` (`FK -> bookmarks.id`), `title`, `url`, `is_folder`, `position`, `created_at`, `updated_at` — indexed by `(profile_id, parent_id, position, id)`.
3. **`history`:** `id`, `profile_id`, `url`, `title`, `visit_count`, `last_visited_at`, `UNIQUE(profile_id, url)` — indexed by `(profile_id, last_visited_at DESC)`.
4. **`downloads`:** `id`, `profile_id`, `url`, `filename`, `destination`, `total_bytes`, `received_bytes`, `state`, `sha256`, `error_message`, `started_at`, `completed_at` — indexed by `(profile_id, started_at DESC, id DESC)`.
5. **`settings`:** `key` (`PRIMARY KEY`), `value`, `updated_at`.
6. **`site_permissions`:** `id`, `profile_id`, `origin`, `permission_type`, `decision`, `updated_at`, `UNIQUE(profile_id, origin, permission_type)` — indexed by `(profile_id, origin)`.
7. **`closed_tabs`:** `id`, `profile_id`, `url`, `title`, `closed_at` — indexed by `(profile_id, closed_at DESC, id DESC)`.
