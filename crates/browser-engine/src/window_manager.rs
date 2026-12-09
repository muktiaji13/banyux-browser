// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::client_handlers::BanyuxClient;
use crate::scheme_handler::{register_banyux_scheme_on_context, BanyuxSchemeHandlerFactory};
use browser_common::config::ThemeMode;
use browser_common::logging::{LogLevel, RotatingLogger};
use browser_common::omnibox::{classify_omnibox_input, OmniboxResolution};
use browser_core::downloads::DownloadControlAction;
use browser_core::BrowserCore;
use browser_ui::router::WebUiRouter;
use cef::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct BrowserBinding {
    pub browser: Browser,
    pub window_id: u64,
    pub tab_id: u64,
    pub profile_id: i64,
    pub is_private: bool,
}

#[derive(Default)]
pub struct EngineMutableState {
    pub browsers: HashMap<i32, BrowserBinding>,
    pub persistent_contexts: HashMap<i64, RequestContext>,
    pub private_contexts: HashMap<i64, RequestContext>,
    pub download_id_map: HashMap<(bool, u32), i64>,
    pub download_callbacks: HashMap<(bool, i64), DownloadItemCallback>,
    pub e2e_events: Vec<String>,
}

pub struct EngineContext {
    pub core: BrowserCore,
    pub router: WebUiRouter,
    pub default_profile_id: i64,
    pub app_logger: RotatingLogger,
    pub crash_logger: RotatingLogger,
    pub state: Mutex<EngineMutableState>,
}

impl EngineContext {
    pub fn new(
        core: BrowserCore,
        router: WebUiRouter,
        default_profile_id: i64,
        app_logger: RotatingLogger,
        crash_logger: RotatingLogger,
    ) -> Arc<Self> {
        let ctx = Arc::new(Self {
            core,
            router,
            default_profile_id,
            app_logger,
            crash_logger,
            state: Mutex::new(EngineMutableState::default()),
        });

        let weak_ctx = Arc::downgrade(&ctx);
        ctx.core.downloads.set_control_hook(Arc::new(
            move |download_id, is_private, action| -> bool {
                let Some(engine) = weak_ctx.upgrade() else {
                    return false;
                };
                let cb_opt = {
                    let guard = engine.state.lock().unwrap_or_else(|e| e.into_inner());
                    guard
                        .download_callbacks
                        .get(&(is_private, download_id))
                        .cloned()
                };
                if let Some(cb) = cb_opt {
                    match action {
                        DownloadControlAction::Pause => cb.pause(),
                        DownloadControlAction::Resume => cb.resume(),
                        DownloadControlAction::Cancel => cb.cancel(),
                    }
                    true
                } else {
                    false
                }
            },
        ));

        ctx
    }

    pub fn lookup_browser_scope(&self, browser_id: i32) -> Option<(i64, bool)> {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .browsers
            .get(&browser_id)
            .map(|b| (b.profile_id, b.is_private))
    }

    pub fn lookup_binding(&self, browser_id: i32) -> Option<BrowserBinding> {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.browsers.get(&browser_id).cloned()
    }

    pub fn record_event(&self, evt: &str) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.e2e_events.push(evt.to_string());
    }

    pub fn apply_context_preferences(&self, req_ctx: &RequestContext) {
        let cfg = self.core.config();
        let variant = match cfg.theme {
            ThemeMode::System => ColorVariant::SYSTEM,
            ThemeMode::Dark => ColorVariant::DARK,
            ThemeMode::Light => ColorVariant::LIGHT,
        };
        req_ctx.set_chrome_color_scheme(variant, 0);

        if let Some(mut val_false) = value_create() {
            let _ = val_false.set_bool(0);
            let mut err = CefString::default();
            let _ = req_ctx.set_preference(
                Some(&CefString::from("credentials_enable_service")),
                Some(&mut val_false),
                Some(&mut err),
            );
        }
        if let Some(mut val_https) = value_create() {
            let _ = val_https.set_bool(i32::from(cfg.https_first));
            let mut err = CefString::default();
            let _ = req_ctx.set_preference(
                Some(&CefString::from("https_only_mode_enabled")),
                Some(&mut val_https),
                Some(&mut err),
            );
        }
    }

    pub fn get_or_create_request_context(
        self: &Arc<Self>,
        profile_id: i64,
        is_private: bool,
    ) -> Option<RequestContext> {
        {
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if is_private {
                if let Some(existing) = guard.private_contexts.get(&profile_id) {
                    return Some(existing.clone());
                }
            } else if let Some(existing) = guard.persistent_contexts.get(&profile_id) {
                return Some(existing.clone());
            }
        }

        let created = if is_private {
            let settings = RequestContextSettings {
                cache_path: CefString::from(""),
                persist_session_cookies: 0,
                ..Default::default()
            };
            request_context_create_context(Some(&settings), None)?
        } else if profile_id == self.default_profile_id {
            request_context_get_global_context()?
        } else {
            let prof = self.core.profiles.get_by_id(profile_id).ok().flatten()?;
            let settings = RequestContextSettings {
                cache_path: CefString::from(prof.directory.as_str()),
                persist_session_cookies: 1,
                ..Default::default()
            };
            request_context_create_context(Some(&settings), None)?
        };
        self.apply_context_preferences(&created);
        register_banyux_scheme_on_context(&created, self.clone(), profile_id, is_private);

        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if is_private {
            guard.private_contexts.insert(profile_id, created.clone());
        } else {
            guard
                .persistent_contexts
                .insert(profile_id, created.clone());
        }
        Some(created)
    }

    pub fn register_global_scheme(self: &Arc<Self>) {
        let scheme = CefString::from("banyux");
        let mut factory =
            BanyuxSchemeHandlerFactory::new(self.clone(), self.default_profile_id, false);
        let _ = register_scheme_handler_factory(Some(&scheme), None, Some(&mut factory));
    }

    pub fn unregister_browser(&self, closing: &mut Browser) -> bool {
        let browser_id = closing.identifier();
        let removed_opt = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.browsers.remove(&browser_id)
        };

        if let Some(binding) = removed_opt {
            if let Some((prof_id, was_priv, should_purge)) =
                self.core.tabs.close_window(binding.window_id)
            {
                if was_priv && should_purge {
                    let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                    guard.private_contexts.remove(&prof_id);
                    let _ = self.app_logger.log(
                        LogLevel::Info,
                        "privacy",
                        &format!("Purged ephemeral private RequestContext for profile {prof_id}"),
                    );
                }
            }
        }

        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.browsers.is_empty()
    }
}

wrap_window_delegate! {
    struct BanyuxWindowDelegate {
        browser_view: RefCell<Option<BrowserView>>,
        is_private: bool,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size {
                width: 1220,
                height: 800,
            }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let bv_opt = self.browser_view.borrow().clone();
            if let (Some(win), Some(bv)) = (window, bv_opt) {
                let title = if self.is_private {
                    "BANYUX Browser (Private Browsing)"
                } else {
                    "BANYUX Browser"
                };
                win.set_title(Some(&CefString::from(title)));
                let mut view: View = (&bv).into();
                win.add_child_view(Some(&mut view));
                win.show();
            }
        }

        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            *self.browser_view.borrow_mut() = None;
        }

        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            let bv_opt = self.browser_view.borrow().clone();
            if let Some(bv) = bv_opt {
                if let Some(browser) = bv.browser() {
                    if let Some(host) = browser.host() {
                        return host.try_close_browser();
                    }
                }
            }
            1
        }

        fn initial_show_state(&self, _window: Option<&mut Window>) -> ShowState {
            ShowState::NORMAL
        }

        fn window_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::CHROME
        }
    }
}

wrap_browser_view_delegate! {
    struct BanyuxBrowserViewDelegate {}

    impl ViewDelegate {}

    impl BrowserViewDelegate {
        fn chrome_toolbar_type(&self, _browser_view: Option<&mut BrowserView>) -> ChromeToolbarType {
            ChromeToolbarType::NORMAL
        }

        fn browser_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::CHROME
        }
    }
}

pub fn spawn_chrome_window(
    engine: &Arc<EngineContext>,
    profile_id: i64,
    is_private: bool,
    initial_url: &str,
) {
    let win_session = engine
        .core
        .tabs
        .open_window(profile_id, is_private, initial_url);
    let tab_id = win_session.tabs.first().map(|t| t.tab_id).unwrap_or(1);

    let mut req_ctx = engine.get_or_create_request_context(profile_id, is_private);
    let mut client = BanyuxClient::new(
        engine.clone(),
        win_session.window_id,
        tab_id,
        profile_id,
        is_private,
    );
    let mut bv_delegate = BanyuxBrowserViewDelegate::new();
    let browser_settings = BrowserSettings::default();
    let target_url = CefString::from(initial_url);

    let browser_view = browser_view_create(
        Some(&mut client),
        Some(&target_url),
        Some(&browser_settings),
        None,
        req_ctx.as_mut(),
        Some(&mut bv_delegate),
    );
    let mut win_delegate = BanyuxWindowDelegate::new(RefCell::new(browser_view), is_private);
    window_create_top_level(Some(&mut win_delegate));
}

pub fn handle_relaunch_command_line(engine: &Arc<EngineContext>, cmd: &CommandLine) {
    let profile_switch = CefString::from("profile");
    let open_page_switch = CefString::from("open-page");
    let private_switch = CefString::from("private");

    let is_private = cmd.has_switch(Some(&private_switch)) != 0;

    let profile_id = if cmd.has_switch(Some(&profile_switch)) != 0 {
        let slug = CefString::from(&cmd.switch_value(Some(&profile_switch))).to_string();
        engine
            .core
            .profiles
            .get_by_slug(&slug)
            .ok()
            .flatten()
            .map(|p| p.id)
            .unwrap_or(engine.default_profile_id)
    } else {
        engine.default_profile_id
    };

    let cfg = engine.core.config();
    let target_url = if cmd.has_switch(Some(&open_page_switch)) != 0 {
        let page = CefString::from(&cmd.switch_value(Some(&open_page_switch))).to_string();
        format!("banyux://{}", page.trim_matches('/'))
    } else {
        let mut args_list = CefStringList::new();
        cmd.arguments(Some(&mut args_list));
        if let Some(raw) = args_list.into_iter().next() {
            match classify_omnibox_input(&raw, &cfg) {
                OmniboxResolution::NavigateUrl(u) => u,
                OmniboxResolution::SearchQuery { target_url, .. } => target_url,
                OmniboxResolution::BlockedScheme(_) => cfg.homepage,
            }
        } else if is_private {
            "banyux://newtab?mode=private".to_string()
        } else {
            cfg.homepage
        }
    };

    if is_private {
        spawn_chrome_window(engine, profile_id, true, &target_url);
        return;
    }

    // Route external .desktop / CLI URLs strictly to an existing non-private window if available
    if let Some(target_win_id) = engine
        .core
        .tabs
        .resolve_external_url_target_window(profile_id)
    {
        let browser_opt = {
            let guard = engine.state.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .browsers
                .values()
                .find(|b| !b.is_private && b.window_id == target_win_id)
                .map(|b| b.browser.clone())
        };
        if let Some(browser) = browser_opt {
            if let Some(main_frame) = browser.main_frame() {
                main_frame.load_url(Some(&CefString::from(target_url.as_str())));
                return;
            }
        }
    }

    spawn_chrome_window(engine, profile_id, false, &target_url);
}
