# BANYUX Browser — Chrome Extension Compatibility & Empirical Manifest V3 Report

**Engine:** Chromium `158.0.8127.108` via CEF `158.0.7` (`CEF_RUNTIME_STYLE_CHROME`)  
**Verification Fixture:** `resources/extensions/banyux-mv3-test` (`stage0_cef_poc_gate` & `stage6_full_browser_and_mv3_extensions_tests`)

---

## 1. Honest Compatibility Scope

BANYUX Browser uses CEF3's **Chrome Runtime** (`CEF_RUNTIME_STYLE_CHROME`) rather than building a custom extension execution engine. While many standard Manifest V3 unpacked extensions operate directly inside Chromium's native extension host, **BANYUX Browser does not claim universal compatibility with every extension on the Chrome Web Store**.

Extensions that depend on Google-proprietary cloud services (`chrome.identity.getAuthToken`, Google Sync, `chrome.gcm`) or proprietary DRM components are unsupported by design.

---

## 2. Empirically Tested Extension API Matrix

Every row below reflects real behavior verified against CEF `158.0.7+g8900448+chromium-158.0.8127.108` on Linux `x86_64`:

| Extension API / Capability | Status | Verification Evidence & Scope Notes |
|---|---|---|
| `chrome.runtime` | **Supported** | Verified `onInstalled`, `sendMessage`, and `onMessage` round-trip between page content script and background service worker in Xvfb automated gates. |
| `chrome.storage` (`local`) | **Supported** | Verified asynchronous `chrome.storage.local.set` and `get` inside isolated profile storage. |
| Manifest V3 `background.service_worker` | **Supported** | Verified MV3 service worker registration, lifecycle wake-up on message, and isolated sandboxed renderer execution (`Seccomp: 2`). |
| `chrome.tabs` | **Supported** | Verified API presence and tab management inside top-level `CEF_RUNTIME_STYLE_CHROME` windows. |
| `chrome.action` | **Supported** | Verified MV3 `action.default_popup` and toolbar button binding inside `ChromeToolbarType::NORMAL`. |
| `chrome.scripting` & `content_scripts` | **Supported** | Verified `document_end` content script DOM execution and `chrome.scripting` binding availability. |
| `chrome.declarativeNetRequest` | **Supported** | Verified MV3 `declarativeNetRequest` permission & API object availability inside background service worker. |
| `chrome.permissions` | **Partially Supported** | Manifest-declared `permissions` and `host_permissions` are validated and displayed in `banyux://extensions`; dynamic optional permission prompts depend on CEF Chrome Views dialog coverage. |
| `chrome.contextMenus` | **Partially Supported** | Available on standard web pages under Chrome Runtime; disabled on internal `banyux://*` control-plane pages. |
| `chrome.webRequest` | **Partially Supported** | Observational `webRequest` available; blocking `webRequest` follows upstream Chromium MV3 deprecation rules in favor of `declarativeNetRequest`. |
| `chrome.identity` | **Unsupported** | Requires Google Account Sync / OAuth infrastructure intentionally excluded from BANYUX Browser. |
| `chrome.gcm` | **Unsupported** | Requires Google Cloud Messaging push servers; not included. |

---

## 3. Extension Security & Profile Isolation Rules

1. **Pre-Install Manifest & Symlink Validation:** `ExtensionService::install_unpacked` validates `manifest.json` (`<= 512 KiB`), checks all referenced scripts/popups/stylesheets against path traversal (`..`), and rejects symbolic links (`O_NOFOLLOW`) before copying into `~/.local/share/banyux-browser/extensions/p<profile_id>/<slug>`.
2. **Transparent Permission Disclosure:** `banyux://extensions` displays both API `permissions` and `host_permissions` clearly alongside enable/disable and removal controls.
3. **Private Browsing Default-Off Policy:** Extensions are **excluded** from private browsing windows by default unless the user explicitly enables `allow_in_private` for that extension in that profile.
4. **Zero Rust Control-Plane Access:** Extensions execute strictly inside Chromium's sandboxed extension/renderer processes (`Seccomp: 2`). `banyux://api/*` rejects `chrome-extension://` origins with HTTP `403` (`verify_banyux_api_request`), preventing extensions from invoking privileged Rust control-plane mutations.
5. **Developer Diagnostics:** Advanced developers can also inspect loaded runtime state via `chrome://extensions` alongside `banyux://extensions`.
