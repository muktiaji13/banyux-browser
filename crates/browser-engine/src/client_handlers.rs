// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::custom_shell::{post_open_tab_in_shell, CMD_BOOKMARK_PAGE, CMD_REOPEN_TAB};
use crate::window_manager::{spawn_chrome_window, EngineContext};
use browser_common::config::percent_encode_query_component;
use browser_common::fs_safe::ensure_dir_no_symlink;
use browser_common::logging::{sanitize_url_for_log, LogLevel};
use browser_core::adblock::{BlockDecision, ResourceContext};
use browser_core::downloads::DownloadState;
use browser_core::navigation_policy::{evaluate_frame_navigation, BrowseInterceptDecision};
use browser_core::permissions::PermissionDecision;
use cef::*;
use std::os::raw::c_int;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

// Verified CEF 158 Chrome Runtime Command IDs (`include/cef_command_ids.h`)
const IDC_HOME: c_int = 33003;
const IDC_NEW_WINDOW: c_int = 34000;
const IDC_NEW_INCOGNITO_WINDOW: c_int = 34001;
const IDC_NEW_TAB: c_int = 34014;
const IDC_CLOSE_TAB: c_int = 34015;
const IDC_RESTORE_TAB: c_int = 34028;
const IDC_BOOKMARK_THIS_TAB: c_int = 35000;
const IDC_SHOW_HISTORY: c_int = 40010;
const IDC_SHOW_BOOKMARK_MANAGER: c_int = 40011;
const IDC_SHOW_DOWNLOADS: c_int = 40012;
const IDC_OPTIONS: c_int = 40015;
const IDC_MANAGE_EXTENSIONS: c_int = 40022;

const PAGE_TRANSITION_CORE_MASK: u32 = 0xFF;
const PAGE_TRANSITION_GENERATED: u32 = 5;

fn resolve_bound_tab_id(engine: &EngineContext, browser_id: Option<i32>, fallback: u64) -> u64 {
    browser_id
        .and_then(|id| engine.lookup_binding(id))
        .map(|b| b.tab_id)
        .unwrap_or(fallback)
}

wrap_command_handler! {
    struct BanyuxCommandHandler {
        engine: Arc<EngineContext>,
        window_id: u64,
        tab_id: u64,
        profile_id: i64,
        is_private: bool,
    }

    impl CommandHandler {
        fn is_chrome_app_menu_item_visible(
            &self,
            _browser: Option<&mut Browser>,
            _command_id: c_int,
        ) -> c_int {
            1
        }

        fn is_chrome_app_menu_item_enabled(
            &self,
            _browser: Option<&mut Browser>,
            _command_id: c_int,
        ) -> c_int {
            1
        }

        fn is_chrome_page_action_icon_visible(
            &self,
            _icon_type: ChromePageActionIconType,
        ) -> c_int {
            1
        }

        fn is_chrome_toolbar_button_visible(
            &self,
            _button_type: ChromeToolbarButtonType,
        ) -> c_int {
            1
        }

        fn on_chrome_command(
            &self,
            browser: Option<&mut Browser>,
            command_id: c_int,
            _disposition: WindowOpenDisposition,
        ) -> c_int {
            match command_id {
                IDC_HOME => {
                    let target = if self.is_private {
                        "banyux://newtab?mode=private".to_string()
                    } else {
                        self.engine.core.config().homepage
                    };
                    if let Some(f) = browser.and_then(|b| b.main_frame()) {
                        f.load_url(Some(&CefString::from(target.as_str())));
                    }
                    1
                }
                IDC_NEW_WINDOW => {
                    let hp = self.engine.core.config().homepage;
                    spawn_chrome_window(&self.engine, self.profile_id, false, &hp);
                    1
                }
                IDC_NEW_INCOGNITO_WINDOW => {
                    spawn_chrome_window(
                        &self.engine,
                        self.profile_id,
                        true,
                        "banyux://newtab?mode=private",
                    );
                    1
                }
                IDC_NEW_TAB => {
                    if self.engine.open_tab_in_shell(self.window_id, None) {
                        1
                    } else {
                        0
                    }
                }
                IDC_CLOSE_TAB => {
                    if !self.is_private {
                        if let Some(b) = browser.as_ref() {
                            let active_tab_id =
                                resolve_bound_tab_id(&self.engine, Some(b.identifier()), self.tab_id);
                            if let Some(f) = b.main_frame() {
                                let cur_url = CefString::from(&f.url()).to_string();
                                let _ = self.engine.core.tabs.update_tab_navigation(
                                    self.window_id,
                                    active_tab_id,
                                    &cur_url,
                                    &cur_url,
                                    false,
                                );
                            }
                        }
                    }
                    if let Some(shell) = self.engine.lookup_shell(self.window_id) {
                        if let Some(b_id) = browser.as_ref().map(|b| b.identifier()) {
                            if let Some(binding) = self.engine.lookup_binding(b_id) {
                                shell.request_close_tab(binding.tab_id);
                                return 1;
                            }
                        }
                        shell.request_close_active_tab();
                        return 1;
                    }
                    0
                }
                IDC_RESTORE_TAB => {
                    if self.is_private {
                        return 1;
                    }
                    if let Some(shell) = self.engine.lookup_shell(self.window_id) {
                        shell.execute_shell_command(CMD_REOPEN_TAB);
                        return 1;
                    }
                    let _ = self.engine.core.tabs.reopen_last_closed_tab(self.window_id);
                    0
                }
                IDC_BOOKMARK_THIS_TAB => {
                    if let Some(shell) = self.engine.lookup_shell(self.window_id) {
                        shell.execute_shell_command(CMD_BOOKMARK_PAGE);
                        return 1;
                    }
                    0
                }
                IDC_SHOW_HISTORY => {
                    if self
                        .engine
                        .open_tab_in_shell(self.window_id, Some("banyux://history"))
                    {
                        return 1;
                    }
                    0
                }
                IDC_SHOW_BOOKMARK_MANAGER => {
                    if self
                        .engine
                        .open_tab_in_shell(self.window_id, Some("banyux://bookmarks"))
                    {
                        return 1;
                    }
                    0
                }
                IDC_SHOW_DOWNLOADS => {
                    if self
                        .engine
                        .open_tab_in_shell(self.window_id, Some("banyux://downloads"))
                    {
                        return 1;
                    }
                    0
                }
                IDC_OPTIONS => {
                    if self
                        .engine
                        .open_tab_in_shell(self.window_id, Some("banyux://settings"))
                    {
                        return 1;
                    }
                    0
                }
                IDC_MANAGE_EXTENSIONS => {
                    if self
                        .engine
                        .open_tab_in_shell(self.window_id, Some("banyux://extensions"))
                    {
                        return 1;
                    }
                    0
                }
                _ => 0,
            }
        }
    }
}

wrap_resource_request_handler! {
    struct BanyuxResourceRequestHandler {
        engine: Arc<EngineContext>,
        top_level_url: Option<String>,
        is_main_frame: bool,
    }

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let Some(req) = request else {
                return ReturnValue::CONTINUE;
            };
            let req_url = CefString::from(&req.url()).to_string();
            let cfg = self.engine.core.config();
            match self.engine.core.adblock.should_block(
                cfg.adblock_enabled,
                ResourceContext {
                    request_url: &req_url,
                    top_level_url: self.top_level_url.as_deref(),
                    is_main_frame: self.is_main_frame,
                },
            ) {
                BlockDecision::Allow => ReturnValue::CONTINUE,
                BlockDecision::Block { .. } => ReturnValue::CANCEL,
            }
        }
    }
}

wrap_task! {
    struct DeferredFrameLoadUrlTask {
        frame: Frame,
        url: String,
    }

    impl Task {
        fn execute(&self) {
            self.frame.load_url(Some(&CefString::from(self.url.as_str())));
        }
    }
}

fn post_frame_load_url(frame: &Frame, url: String) {
    let mut task = DeferredFrameLoadUrlTask::new(frame.clone(), url);
    let _ = post_task(ThreadId::UI, Some(&mut task));
}

wrap_request_handler! {
    struct BanyuxRequestHandler {
        engine: Arc<EngineContext>,
        window_id: u64,
        tab_id: u64,
        profile_id: i64,
        is_private: bool,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            user_gesture: c_int,
            _is_redirect: c_int,
        ) -> c_int {
            let (Some(f), Some(req)) = (frame, request) else {
                return 0;
            };
            let is_main = f.is_main() != 0;

            let url = CefString::from(&req.url()).to_string();
            let referrer = CefString::from(&req.referrer_url()).to_string();
            let transition_raw = *req.transition_type().as_ref() as u32;
            let core_transition = transition_raw & PAGE_TRANSITION_CORE_MASK;
            let from_address_bar = (transition_raw & 0x0400_0000) != 0;
            let is_browser_ui_nav = is_main
                && referrer.is_empty()
                && (from_address_bar || matches!(core_transition, 1 | 2 | 5 | 8));
            let initiator = if !referrer.is_empty() {
                Some(referrer)
            } else if is_browser_ui_nav {
                None
            } else if !is_main {
                f.parent()
                    .map(|pf| CefString::from(&pf.url()).to_string())
                    .filter(|u| !u.is_empty())
                    .or_else(|| {
                        browser
                            .and_then(|b| b.main_frame())
                            .map(|mf| CefString::from(&mf.url()).to_string())
                            .filter(|u| !u.is_empty())
                    })
                    .or_else(|| {
                        Some(CefString::from(&f.url()).to_string()).filter(|u| !u.is_empty())
                    })
            } else {
                Some(CefString::from(&f.url()).to_string()).filter(|u| !u.is_empty())
            };

            let is_generated = is_main && core_transition == PAGE_TRANSITION_GENERATED;
            let cfg = self.engine.core.config();

            match evaluate_frame_navigation(
                &url,
                is_main,
                is_generated,
                initiator.as_deref(),
                self.profile_id,
                self.is_private,
                &cfg,
                &self.engine.core.permissions,
            ) {
                BrowseInterceptDecision::Allow => 0,
                BrowseInterceptDecision::RedirectInternal(target) => {
                    if is_main {
                        post_frame_load_url(f, target);
                    }
                    1
                }
                BrowseInterceptDecision::LaunchApprovedExternalProtocol { uri, .. } => {
                    if !uri.starts_with('-') {
                        let _ = Command::new("xdg-open").arg(&uri).spawn();
                    }
                    1
                }
                BrowseInterceptDecision::RequireExternalProtocolConfirmation {
                    scheme,
                    origin,
                    ..
                } => {
                    let _ = self.engine.app_logger.log(
                        LogLevel::Warn,
                        "protocol",
                        &format!("Blocked unconfirmed external protocol '{scheme}:' from {origin}"),
                    );
                    if !is_main {
                        self.engine.record_event(&format!(
                            "SUBFRAME_NAV_BLOCKED:protocol:{scheme}"
                        ));
                    } else if user_gesture != 0 {
                        let confirm_url = format!(
                            "banyux://privacy?confirm_protocol={}&origin={}",
                            percent_encode_query_component(&scheme),
                            percent_encode_query_component(&origin)
                        );
                        post_frame_load_url(f, confirm_url);
                    }
                    1
                }
                BrowseInterceptDecision::BlockNavigation(reason) => {
                    let _ = self.engine.app_logger.log(LogLevel::Warn, "nav", &reason);
                    if !is_main {
                        self.engine
                            .record_event(&format!("SUBFRAME_NAV_BLOCKED:{reason}"));
                    }
                    1
                }
            }
        }

        fn on_certificate_error(
            &self,
            _browser: Option<&mut Browser>,
            cert_error: Errorcode,
            request_url: Option<&CefString>,
            _ssl_info: Option<&mut Sslinfo>,
            _callback: Option<&mut Callback>,
        ) -> c_int {
            let code = *cert_error.as_ref() as i32;
            let raw_url = request_url.map(|u| u.to_string()).unwrap_or_default();
            let safe_url = sanitize_url_for_log(&raw_url);
            let _ = self.engine.app_logger.log(
                LogLevel::Warn,
                "tls",
                &format!(
                    "Blocked invalid TLS certificate (err={code}) for {safe_url}; certificate verification is never bypassed"
                ),
            );
            self.engine
                .record_event(&format!("CERT_ERROR_BLOCKED:{code}"));
            // Return 0 (false) without calling `callback.cont()` so CEF cancels immediately.
            0
        }

        fn resource_request_handler(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            is_navigation: c_int,
            _is_download: c_int,
            request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut c_int>,
        ) -> Option<ResourceRequestHandler> {
            let is_main_frame_nav =
                (is_navigation != 0) && frame.as_ref().map(|f| f.is_main() != 0).unwrap_or(false);
            let top_url = browser
                .and_then(|b| b.main_frame())
                .map(|mf| CefString::from(&mf.url()).to_string())
                .filter(|u| !u.is_empty())
                .or_else(|| {
                    request_initiator
                        .map(|s| s.to_string())
                        .filter(|u| !u.is_empty())
                });

            Some(BanyuxResourceRequestHandler::new(
                self.engine.clone(),
                top_url,
                is_main_frame_nav,
            ))
        }

        fn on_render_process_terminated(
            &self,
            browser: Option<&mut Browser>,
            _status: TerminationStatus,
            error_code: c_int,
            _error_string: Option<&CefString>,
        ) {
            let b_id = browser.as_ref().map(|b| b.identifier());
            let active_tab_id = resolve_bound_tab_id(&self.engine, b_id, self.tab_id);
            let _ = self
                .engine
                .core
                .tabs
                .mark_tab_crashed(self.window_id, active_tab_id, true);
            let _ = self.engine.crash_logger.log(
                LogLevel::Error,
                "renderer",
                &format!(
                    "Sandboxed renderer process terminated (window={}, tab={active_tab_id}, code={error_code}); main browser isolated",
                    self.window_id
                ),
            );
            if let Some(f) = browser.and_then(|b| b.main_frame()) {
                f.load_url(Some(&CefString::from(
                    "banyux://crash?reason=renderer_process_terminated",
                )));
            }
        }
    }
}

wrap_download_handler! {
    struct BanyuxDownloadHandler {
        engine: Arc<EngineContext>,
        profile_id: i64,
        is_private: bool,
    }

    impl DownloadHandler {
        fn can_download(
            &self,
            _browser: Option<&mut Browser>,
            _url: Option<&CefString>,
            _request_method: Option<&CefString>,
        ) -> c_int {
            let cfg = self.engine.core.config();
            let dl_dir = cfg
                .downloads_dir
                .map(PathBuf::from)
                .unwrap_or_else(|| self.engine.core.paths.default_downloads_dir.clone());
            if let Err(err) = ensure_dir_no_symlink(&dl_dir, 0o700) {
                let _ = self
                    .engine
                    .app_logger
                    .log(LogLevel::Error, "download", &err.to_string());
                self.engine.record_event("DOWNLOAD_BLOCKED_SAFE");
                return 0;
            }
            1
        }

        fn on_before_download(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> c_int {
            let (Some(item), Some(cb)) = (download_item, callback) else {
                return 0;
            };
            let cef_id = item.id();
            let url = CefString::from(&item.url()).to_string();
            let total = item.total_bytes();
            let suggested = suggested_name
                .map(|s| s.to_string())
                .unwrap_or_else(|| "download".to_string());

            let cfg = self.engine.core.config();
            let dl_dir = cfg
                .downloads_dir
                .map(PathBuf::from)
                .unwrap_or_else(|| self.engine.core.paths.default_downloads_dir.clone());

            match self.engine.core.downloads.start_download(
                self.profile_id,
                self.is_private,
                &url,
                &suggested,
                &dl_dir,
                total,
            ) {
                Ok(rec) => {
                    {
                        let mut guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                        guard
                            .download_id_map
                            .insert((self.is_private, cef_id), rec.id);
                    }
                    cb.cont(Some(&CefString::from(rec.destination.as_str())), 0);
                    1
                }
                Err(err) => {
                    let _ = self
                        .engine
                        .app_logger
                        .log(LogLevel::Error, "download", &err.to_string());
                    {
                        let mut guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                        guard
                            .rejected_cef_downloads
                            .insert((self.is_private, cef_id));
                    }
                    self.engine.record_event("DOWNLOAD_BLOCKED_SAFE");
                    // In Chrome style, returning 1 (true) without invoking `cb.cont(...)`
                    // suppresses Chrome's default Save-As fallback and aborts the download cleanly.
                    1
                }
            }
        }

        fn on_download_updated(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = download_item else {
                return;
            };
            let cef_id = item.id();
            let (mapped_id_opt, was_rejected) = {
                let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                (
                    guard
                        .download_id_map
                        .get(&(self.is_private, cef_id))
                        .copied(),
                    guard
                        .rejected_cef_downloads
                        .contains(&(self.is_private, cef_id)),
                )
            };

            if was_rejected {
                if let Some(cb) = callback {
                    cb.cancel();
                }
                return;
            }
            // Note: CEF may invoke `OnDownloadUpdated` once BEFORE `OnBeforeDownload` assigns
            // `download_id_map`; simply ignore pre-registration updates without canceling.
            let Some(rec_id) = mapped_id_opt else {
                return;
            };

            let state = if item.is_complete() != 0 {
                DownloadState::Completed
            } else if item.is_canceled() != 0 {
                DownloadState::Cancelled
            } else if item.is_interrupted() != 0 {
                DownloadState::Failed
            } else {
                DownloadState::InProgress
            };

            {
                let mut guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                if state.is_terminal() {
                    guard.download_callbacks.remove(&(self.is_private, rec_id));
                    guard.download_id_map.remove(&(self.is_private, cef_id));
                } else if let Some(cb) = callback.cloned() {
                    guard
                        .download_callbacks
                        .insert((self.is_private, rec_id), cb);
                }
            }

            let _ = self.engine.core.downloads.update_progress(
                self.profile_id,
                self.is_private,
                rec_id,
                item.received_bytes(),
                item.total_bytes(),
                item.current_speed(),
                state,
                None,
            );
        }
    }
}

wrap_permission_handler! {
    struct BanyuxPermissionHandler {
        engine: Arc<EngineContext>,
        profile_id: i64,
        is_private: bool,
    }

    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> c_int {
            let Some(cb) = callback else {
                return 0;
            };
            let origin = requesting_origin
                .map(|s| s.to_string())
                .unwrap_or_default();

            let decision = self
                .engine
                .core
                .permissions
                .evaluate_cef_media_permission_mask(
                    self.profile_id,
                    self.is_private,
                    &origin,
                    requested_permissions,
                    true,
                );
            match decision {
                PermissionDecision::Allow => {
                    cb.cont(requested_permissions);
                    1
                }
                PermissionDecision::Deny => {
                    cb.cancel();
                    1
                }
                PermissionDecision::Ask => 0,
            }
        }

        fn on_show_permission_prompt(
            &self,
            _browser: Option<&mut Browser>,
            _prompt_id: u64,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> c_int {
            let Some(cb) = callback else {
                return 0;
            };
            let origin = requesting_origin
                .map(|s| s.to_string())
                .unwrap_or_default();

            let decision = self
                .engine
                .core
                .permissions
                .evaluate_cef_permission_prompt_mask(
                    self.profile_id,
                    self.is_private,
                    &origin,
                    requested_permissions,
                    true,
                );
            match decision {
                PermissionDecision::Allow => {
                    cb.cont(PermissionRequestResult::ACCEPT);
                    1
                }
                PermissionDecision::Deny => {
                    cb.cont(PermissionRequestResult::DENY);
                    1
                }
                PermissionDecision::Ask => 0,
            }
        }
    }
}

wrap_download_image_callback! {
    struct TabFaviconDownloadCallback {
        engine: Arc<EngineContext>,
        window_id: u64,
        tab_id: u64,
        icon_url: String,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(
            &self,
            _image_url: Option<&CefString>,
            _http_status_code: c_int,
            image: Option<&mut Image>,
        ) {
            let Some(img) = image.cloned() else {
                return;
            };
            if img.is_empty() != 0 || img.width() == 0 {
                return;
            }
            if let Some(shell) = self.engine.lookup_shell(self.window_id) {
                shell.update_tab_favicon(self.tab_id, &self.icon_url, img);
            }
        }
    }
}

fn select_best_favicon_url(candidates: &[String]) -> Option<String> {
    let valid: Vec<&String> = candidates
        .iter()
        .filter(|u| {
            u.starts_with("https://")
                || u.starts_with("http://")
                || u.starts_with("chrome-extension://")
        })
        .collect();
    if let Some(bitmap_url) = valid.iter().find(|u| {
        let lower = u.to_ascii_lowercase();
        let path_part = lower.split(['?', '#']).next().unwrap_or(&lower);
        !path_part.ends_with(".svg")
    }) {
        return Some((*bitmap_url).clone());
    }
    valid.first().map(|u| (*u).clone())
}

wrap_display_handler! {
    struct BanyuxDisplayHandler {
        engine: Arc<EngineContext>,
        window_id: u64,
        tab_id: u64,
        profile_id: i64,
        is_private: bool,
    }

    impl DisplayHandler {
        fn on_address_change(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            if !frame.map(|f| f.is_main() != 0).unwrap_or(false) {
                return;
            }
            let url_str = url.map(|u| u.to_string()).unwrap_or_default();
            let b_id = browser.as_ref().map(|b| b.identifier());
            let bound_tab_id = resolve_bound_tab_id(&self.engine, b_id, self.tab_id);
            if let Some(shell) = self.engine.lookup_shell(self.window_id) {
                shell.update_tab_url(bound_tab_id, &url_str);
            }
        }

        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            let title_str = title.map(|t| t.to_string()).unwrap_or_default();
            let b_id = browser.as_ref().map(|b| b.identifier());
            let bound_tab_id = resolve_bound_tab_id(&self.engine, b_id, self.tab_id);
            let url_str = browser
                .and_then(|b| b.main_frame())
                .map(|f| CefString::from(&f.url()).to_string())
                .unwrap_or_default();
            let _ = self.engine.core.tabs.update_tab_navigation(
                self.window_id,
                bound_tab_id,
                &url_str,
                &title_str,
                false,
            );
            let _ = self.engine.core.history.update_title_async(
                self.profile_id,
                self.is_private,
                url_str,
                title_str.clone(),
            );
            if let Some(shell) = self.engine.lookup_shell(self.window_id) {
                shell.update_tab_title(bound_tab_id, &title_str);
            }
        }

        fn on_favicon_urlchange(
            &self,
            browser: Option<&mut Browser>,
            icon_urls: Option<&mut CefStringList>,
        ) {
            let (Some(b), Some(list)) = (browser, icon_urls) else {
                return;
            };
            let raw_list: *mut sys::_cef_string_list_t = list.into();
            let candidates: Vec<String> = CefStringList::from(raw_list).into_iter().collect();
            let Some(best_url) = select_best_favicon_url(&candidates) else {
                return;
            };
            let bound_tab_id = resolve_bound_tab_id(&self.engine, Some(b.identifier()), self.tab_id);
            let Some(host) = b.host() else {
                return;
            };
            let mut cb = TabFaviconDownloadCallback::new(
                self.engine.clone(),
                self.window_id,
                bound_tab_id,
                best_url.clone(),
            );
            host.download_image(Some(&CefString::from(best_url.as_str())), 1, 32, 0, Some(&mut cb));
        }

        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: c_int,
        ) -> c_int {
            if let Some(msg) = message {
                let s = msg.to_string();
                if s.starts_with("BANYUX_E2E_EVENT:") {
                    self.engine.record_event(&s);
                }
            }
            0
        }
    }
}

wrap_load_handler! {
    struct BanyuxLoadHandler {
        engine: Arc<EngineContext>,
        window_id: u64,
        tab_id: u64,
        profile_id: i64,
        is_private: bool,
    }

    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            is_loading: c_int,
            can_go_back: c_int,
            can_go_forward: c_int,
        ) {
            let b_id = browser.as_ref().map(|b| b.identifier());
            let active_tab_id = resolve_bound_tab_id(&self.engine, b_id, self.tab_id);
            if let Some(shell) = self.engine.lookup_shell(self.window_id) {
                shell.update_tab_loading(
                    active_tab_id,
                    is_loading != 0,
                    can_go_back != 0,
                    can_go_forward != 0,
                );
            }
        }

        fn on_load_end(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            http_status_code: c_int,
        ) {
            let Some(f) = frame else {
                return;
            };
            if f.is_main() == 0 {
                return;
            }
            let b_id = browser.as_ref().map(|b| b.identifier());
            let active_tab_id = resolve_bound_tab_id(&self.engine, b_id, self.tab_id);
            let url = CefString::from(&f.url()).to_string();
            let _ = self.engine.core.tabs.update_tab_navigation(
                self.window_id,
                active_tab_id,
                &url,
                &url,
                false,
            );
            if let Some(shell) = self.engine.lookup_shell(self.window_id) {
                shell.update_tab_url(active_tab_id, &url);
            }
            if http_status_code < 400 {
                let _ = self.engine.core.history.record_visit(
                    self.profile_id,
                    self.is_private,
                    &url,
                    &url,
                );
            }
            self.engine.record_event(&format!(
                "LOAD_END:priv={}:status={http_status_code}:{url}",
                self.is_private
            ));
        }

        fn on_load_error(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            error_code: Errorcode,
            _error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            if frame.map(|f| f.is_main() != 0).unwrap_or(false) {
                let u = failed_url.map(|s| s.to_string()).unwrap_or_default();
                let code = *error_code.as_ref() as i32;
                self.engine
                    .record_event(&format!("LOAD_ERR:priv={}:code={code}:{u}", self.is_private));
            }
        }
    }
}

wrap_life_span_handler! {
    struct BanyuxLifeSpanHandler {
        engine: Arc<EngineContext>,
        window_id: u64,
        tab_id: u64,
        profile_id: i64,
        is_private: bool,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _popup_id: c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut c_int>,
        ) -> c_int {
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            let url_lower = url.trim().to_ascii_lowercase();
            let source_url = frame
                .map(|f| CefString::from(&f.url()).to_string())
                .or_else(|| {
                    browser
                        .and_then(|b| b.main_frame())
                        .map(|mf| CefString::from(&mf.url()).to_string())
                })
                .unwrap_or_default();
            let source_lower = source_url.trim().to_ascii_lowercase();
            let from_internal = source_lower.starts_with("banyux://")
                || source_lower.starts_with("chrome://")
                || source_lower.starts_with("devtools://");
            let target_is_privileged = url_lower.starts_with("banyux://")
                || url_lower.starts_with("chrome://")
                || url_lower.starts_with("devtools://")
                || url_lower.starts_with("chrome-devtools://")
                || url_lower.starts_with("file://");

            if !from_internal && (user_gesture == 0 || target_is_privileged) {
                return 1;
            }

            // Preserve true popup windows (such as Google OAuth Sign-In dialogs) so `window.opener`
            // remains connected for postMessage authentication callbacks.
            if target_disposition == WindowOpenDisposition::NEW_POPUP {
                return 0;
            }
            if self.engine.lookup_shell(self.window_id).is_some()
                && !url_lower.starts_with("devtools://")
                && !url_lower.starts_with("chrome-devtools://")
            {
                if url.is_empty()
                    || url_lower == "about:blank"
                    || url_lower.starts_with("chrome://new-tab-page")
                    || url_lower.starts_with("chrome://newtab")
                {
                    post_open_tab_in_shell(self.engine.clone(), self.window_id, None);
                    return 1;
                }
                if url_lower.starts_with("https://")
                    || url_lower.starts_with("http://")
                    || url_lower.starts_with("banyux://")
                    || url_lower.starts_with("chrome-extension://")
                {
                    post_open_tab_in_shell(self.engine.clone(), self.window_id, Some(url));
                    return 1;
                }
            }
            0
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(b) = browser.cloned() else {
                return;
            };
            let _ = self.engine.register_browser(
                b,
                self.window_id,
                self.tab_id,
                self.profile_id,
                self.is_private,
            );
        }

        fn do_close(&self, browser: Option<&mut Browser>) -> c_int {
            if let (Some(b), Some(shell)) = (browser, self.engine.lookup_shell(self.window_id)) {
                if shell.intercept_alloy_tab_do_close(b.identifier()) {
                    return 1;
                }
            }
            0
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            let Some(closing) = browser else {
                return;
            };
            if self.engine.unregister_browser(closing) {
                quit_message_loop();
            }
        }
    }
}

wrap_client! {
    pub struct BanyuxClient {
        engine: Arc<EngineContext>,
        window_id: u64,
        tab_id: u64,
        profile_id: i64,
        is_private: bool,
    }

    impl Client {
        fn command_handler(&self) -> Option<CommandHandler> {
            Some(BanyuxCommandHandler::new(
                self.engine.clone(),
                self.window_id,
                self.tab_id,
                self.profile_id,
                self.is_private,
            ))
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(BanyuxDisplayHandler::new(
                self.engine.clone(),
                self.window_id,
                self.tab_id,
                self.profile_id,
                self.is_private,
            ))
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(BanyuxDownloadHandler::new(
                self.engine.clone(),
                self.profile_id,
                self.is_private,
            ))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(BanyuxLifeSpanHandler::new(
                self.engine.clone(),
                self.window_id,
                self.tab_id,
                self.profile_id,
                self.is_private,
            ))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(BanyuxLoadHandler::new(
                self.engine.clone(),
                self.window_id,
                self.tab_id,
                self.profile_id,
                self.is_private,
            ))
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(BanyuxPermissionHandler::new(
                self.engine.clone(),
                self.profile_id,
                self.is_private,
            ))
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(BanyuxRequestHandler::new(
                self.engine.clone(),
                self.window_id,
                self.tab_id,
                self.profile_id,
                self.is_private,
            ))
        }
    }
}

wrap_task! {
    struct RedirectDefaultClientToShellTask {
        engine: Arc<EngineContext>,
        profile_id: i64,
        target_url: Option<String>,
        open_tab: bool,
        stock_browser: Option<Browser>,
    }

    impl Task {
        fn execute(&self) {
            if self.open_tab {
                self.engine
                    .open_url_in_active_or_new_shell(self.profile_id, self.target_url.as_deref());
                self.engine
                    .record_event("DEFAULT_CLIENT_REDIRECTED_TO_SHELL");
            }
            if let Some(b) = &self.stock_browser {
                if let Some(host) = b.host() {
                    host.close_browser(1);
                }
            }
        }
    }
}

fn strip_url_query_and_slash(raw: &str) -> &str {
    raw.split(['?', '#'])
        .next()
        .unwrap_or(raw)
        .trim_end_matches('/')
}

fn handle_default_client_navigation(
    engine: &Arc<EngineContext>,
    profile_id: i64,
    redirected: &AtomicBool,
    startup_dedup_url: &Mutex<Option<String>>,
    url: &str,
    stock_browser: Option<Browser>,
) {
    if url.is_empty() || url == "about:blank" {
        return;
    }
    if !redirected.swap(true, Ordering::SeqCst) {
        let is_dup_startup = {
            let mut guard = startup_dedup_url.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(expected) = guard.as_ref() {
                let exact_match = expected.trim_end_matches('/') == url.trim_end_matches('/');
                let base_match = !expected.starts_with("banyux://")
                    && strip_url_query_and_slash(expected) == strip_url_query_and_slash(url);
                if exact_match || base_match {
                    *guard = None;
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        let target_opt =
            if url.starts_with("chrome://newtab") || url.starts_with("chrome://new-tab-page") {
                None
            } else {
                Some(url.to_string())
            };
        let mut task = RedirectDefaultClientToShellTask::new(
            engine.clone(),
            profile_id,
            target_opt,
            !is_dup_startup,
            stock_browser,
        );
        let _ = post_task(ThreadId::UI, Some(&mut task));
    }
}

wrap_request_handler! {
    struct DefaultClientRedirectReqHandler {
        engine: Arc<EngineContext>,
        profile_id: i64,
        redirected: Arc<AtomicBool>,
        startup_dedup_url: Arc<Mutex<Option<String>>>,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: c_int,
            _is_redirect: c_int,
        ) -> c_int {
            let (Some(f), Some(req)) = (frame, request) else {
                return 0;
            };
            if f.is_main() == 0 {
                return 0;
            }
            let url = CefString::from(&req.url()).to_string();
            if url.is_empty() || url == "about:blank" {
                return 0;
            }
            handle_default_client_navigation(
                &self.engine,
                self.profile_id,
                &self.redirected,
                &self.startup_dedup_url,
                &url,
                browser.cloned(),
            );
            1
        }
    }
}

wrap_load_handler! {
    struct DefaultClientRedirectLoadHandler {
        engine: Arc<EngineContext>,
        profile_id: i64,
        redirected: Arc<AtomicBool>,
        startup_dedup_url: Arc<Mutex<Option<String>>>,
    }

    impl LoadHandler {
        fn on_load_start(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _transition_type: TransitionType,
        ) {
            let Some(f) = frame else {
                return;
            };
            if f.is_main() == 0 {
                return;
            }
            let url = CefString::from(&f.url()).to_string();
            handle_default_client_navigation(
                &self.engine,
                self.profile_id,
                &self.redirected,
                &self.startup_dedup_url,
                &url,
                browser.cloned(),
            );
        }
    }
}

// Intercepts stock Chromium windows created internally by Chrome extensions (e.g. post-install
// welcome tabs via `chrome.tabs.create`) and opens them as a new tab inside BANYUX Browser.
wrap_client! {
    pub struct BanyuxDefaultRedirectClient {
        engine: Arc<EngineContext>,
        profile_id: i64,
        redirected: Arc<AtomicBool>,
        startup_dedup_url: Arc<Mutex<Option<String>>>,
    }

    impl Client {
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(DefaultClientRedirectReqHandler::new(
                self.engine.clone(),
                self.profile_id,
                self.redirected.clone(),
                self.startup_dedup_url.clone(),
            ))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(DefaultClientRedirectLoadHandler::new(
                self.engine.clone(),
                self.profile_id,
                self.redirected.clone(),
                self.startup_dedup_url.clone(),
            ))
        }
    }
}
