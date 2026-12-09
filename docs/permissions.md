# BANYUX Browser — Site Permissions & External Protocol Policy

## 1. Managed Permission Categories

`browser_core::permissions::PermissionService` governs per-profile, per-origin access across ten permission types:

1. `camera` (`PermissionKind::Camera`)
2. `microphone` (`PermissionKind::Microphone`)
3. `geolocation` (`PermissionKind::Geolocation`)
4. `notifications` (`PermissionKind::Notifications`)
5. `clipboard` (`PermissionKind::Clipboard`)
6. `midi` (`PermissionKind::Midi`)
7. `usb_hid` (`PermissionKind::UsbHid`)
8. `screen_capture` (`PermissionKind::ScreenCapture`)
9. `popups` (`PermissionKind::Popups`)
10. `external_protocol:<scheme>` (`PermissionKind::ExternalProtocol(scheme)`)

---

## 2. Default Policy & Secure-Context Enforcement

- **Ask on Foreground / User Gesture:** When an `https://` (or loopback `http://localhost` / `http://127.0.0.1` / `http://[::1]`) origin requests a permission interactively with no stored override, `evaluate_permission` returns `PermissionDecision::Ask`, delegating to CEF Chrome Views' native permission prompt.
- **Deny Unexpected Background Access:** Requests lacking foreground/user-gesture context or originating from invalid/opaque origins (`about:blank`, `data:`, empty origin) automatically return `PermissionDecision::Deny`.
- **Automatic Plain-HTTP Hardware Denial:** Sensitive hardware capabilities (`Camera`, `Microphone`, `Geolocation`, `Notifications`, `Clipboard`, `Midi`, `UsbHid`, `ScreenCapture`) are automatically denied on non-loopback `http://` origins and cannot be persisted as `Allow`.

---

## 3. Per-Profile Storage, Private Mode & Revocation

- **Normal Profiles:** Stored in SQLite `site_permissions (profile_id, origin, permission_type, decision, updated_at)` with a `UNIQUE(profile_id, origin, permission_type)` constraint. Granting `https://meet.example.com` camera access in `work` leaves `default` and `personal` at `Ask`.
- **Private Browsing Sessions:** Stored exclusively in RAM inside `PrivateSessionManager::ephemeral_permissions` (`0` SQLite rows written) and wiped automatically when the last private window for that profile closes.
- **Revocation UI (`banyux://privacy`):** Users can inspect all stored permission overrides for the active profile and revoke any entry in one click (`POST banyux://api/privacy/permission-revoke`), immediately resetting that `(origin, permission_type)` pair to `Ask`.

---

## 4. External Protocol Handling (`mailto:`, `tel:`, Custom Schemes)

When a main-frame navigation targets a non-web URI scheme:
1. `browser_common::protocol::evaluate_external_protocol` blocks `javascript:`, `vbscript:`, `data:`, `blob:`, `file:`, `filesystem:`, `jar:`, `view-source:`, control characters, whitespace, and leading `-` CLI option injection (`mailto:-oProxyCommand=id`, `tel:--help`).
2. `navigation_policy::evaluate_main_frame_navigation` normalizes the initiator origin and queries `PermissionService` for `external_protocol:<scheme>`.
3. Only when an explicit `Allow` decision exists does BANYUX Browser invoke `Command::new("xdg-open").arg(&sanitized_uri)` directly via `execve` without any shell (`sh -c`) involvement.
