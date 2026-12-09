// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist
//
// Custom BANYUX Browser Native Window Shell (CEF Views + Rust).
// Provides a distinctive BANYUX OS two-deck chrome (Top Command/Omnibox Deck + Second-Row Pill Tab Rail),
// a custom BANYUX 3-Dot (`⋮`) Menu (`CefMenuButton` + `CefMenuModel`), true `org.banyux.Browser`
// X11/Wayland window class + embedded BANYUX Blue PNG icons, full keyboard accelerators, and an
// ultra-low-memory 1-BrowserView virtual tab deck that avoids Chromium multi-BrowserView widget crashes.

use crate::client_handlers::BanyuxClient;
use crate::window_manager::{spawn_chrome_window, EngineContext};
use browser_common::omnibox::{classify_omnibox_input, OmniboxResolution};
use cef::*;
use std::os::raw::c_int;
use std::sync::{Arc, Mutex};

const BANYUX_ICON_32_PNG: &[u8] =
    include_bytes!("../../../resources/icons/hicolor/32x32/apps/org.banyux.Browser.png");
const BANYUX_ICON_128_PNG: &[u8] =
    include_bytes!("../../../resources/icons/hicolor/128x128/apps/org.banyux.Browser.png");

// BANYUX OS Signature ARGB Palette
const COL_BG_DEEP: u32 = 0xFF0B_1220;
const COL_BG_RAIL: u32 = 0xFF11_1827;
const COL_SURFACE_BTN: u32 = 0xFF1E_293B;
const COL_OMNIBOX_BG: u32 = 0xFF15_2033;
const COL_BRAND_BLUE: u32 = 0xFF02_84C7;
const COL_ACCENT_SKY: u32 = 0xFF0E_A5E9;
const COL_ACCENT_BRIGHT: u32 = 0xFF38_BDF8;
const COL_PRIVATE_INDIGO: u32 = 0xFF03_69A1;
const COL_TEXT_BRIGHT: u32 = 0xFFF8_FAFC;
const COL_TEXT_MUTED: u32 = 0xFF94_A3B8;
const COL_TEXT_DISABLED: u32 = 0xFF47_5569;

// Custom BANYUX Menu & Accelerator Command IDs (>= MENU_ID_USER_FIRST = 26500)
pub const CMD_NEW_TAB: c_int = 27001;
pub const CMD_CLOSE_TAB: c_int = 27002;
pub const CMD_REOPEN_TAB: c_int = 27003;
const CMD_NEXT_TAB: c_int = 27004;
const CMD_PREV_TAB: c_int = 27005;
const CMD_FOCUS_OMNIBOX: c_int = 27006;
const CMD_RELOAD: c_int = 27007;
const CMD_BACK: c_int = 27008;
const CMD_FORWARD: c_int = 27009;
const CMD_HOME: c_int = 27010;
pub const CMD_BOOKMARK_PAGE: c_int = 27011;
const CMD_NEW_WINDOW: c_int = 27012;
const CMD_NEW_PRIVATE_WINDOW: c_int = 27013;

const CMD_OPEN_BOOKMARKS: c_int = 27020;
const CMD_OPEN_HISTORY: c_int = 27021;
const CMD_OPEN_DOWNLOADS: c_int = 27022;
const CMD_OPEN_EXTENSIONS_BANYUX: c_int = 27023;
const CMD_OPEN_EXTENSIONS_CHROME: c_int = 27024;
const CMD_OPEN_PRIVACY: c_int = 27025;
const CMD_OPEN_PROFILES: c_int = 27026;
const CMD_OPEN_DIAGNOSTICS: c_int = 27027;
const CMD_OPEN_SETTINGS: c_int = 27028;
const CMD_OPEN_ABOUT: c_int = 27029;
const CMD_SUBMENU_EXTENSIONS: c_int = 27030;

const CMD_ZOOM_IN: c_int = 27040;
const CMD_ZOOM_OUT: c_int = 27041;
const CMD_ZOOM_RESET: c_int = 27042;
const CMD_PRINT: c_int = 27043;
const CMD_DEVTOOLS: c_int = 27044;

const CUSTOM_MENU_TOTAL_ITEMS: usize = 18;

#[derive(Clone)]
struct VirtualTabSlot {
    tab_id: u64,
    title: String,
    url: String,
    nav_stack: Vec<String>,
    nav_index: usize,
    suppress_stack_push_once: bool,
    is_loading: bool,
}

impl VirtualTabSlot {
    fn new(tab_id: u64, initial_url: &str) -> Self {
        let start = initial_url.to_string();
        Self {
            tab_id,
            title: "New Tab".to_string(),
            url: start.clone(),
            nav_stack: vec![start],
            nav_index: 0,
            suppress_stack_push_once: true,
            is_loading: true,
        }
    }

    fn record_committed_url(&mut self, committed_url: &str) {
        if committed_url.is_empty() || committed_url == "about:blank" {
            self.url = committed_url.to_string();
            return;
        }
        self.url = committed_url.to_string();
        let norm_new = committed_url.trim_end_matches('/');
        if let Some(cur) = self.nav_stack.get(self.nav_index) {
            if cur.trim_end_matches('/') == norm_new {
                self.suppress_stack_push_once = false;
                return;
            }
        }
        if self.suppress_stack_push_once {
            self.suppress_stack_push_once = false;
            if self.nav_index < self.nav_stack.len() {
                self.nav_stack[self.nav_index] = committed_url.to_string();
            } else {
                self.nav_stack.push(committed_url.to_string());
                self.nav_index = self.nav_stack.len() - 1;
            }
            return;
        }
        if self.nav_index + 1 < self.nav_stack.len() {
            self.nav_stack.truncate(self.nav_index + 1);
        }
        self.nav_stack.push(committed_url.to_string());
        self.nav_index = self.nav_stack.len() - 1;
    }

    fn can_go_back(&self) -> bool {
        self.nav_index > 0
    }

    fn can_go_forward(&self) -> bool {
        self.nav_index + 1 < self.nav_stack.len()
    }
}

#[derive(Default)]
struct ShellUiWidgets {
    window: Option<Window>,
    browser_view: Option<BrowserView>,
    tab_strip_panel: Option<Panel>,
    back_btn: Option<LabelButton>,
    fwd_btn: Option<LabelButton>,
    reload_btn: Option<LabelButton>,
    omnibox: Option<Textfield>,
    star_btn: Option<LabelButton>,
    shield_btn: Option<LabelButton>,
}

#[derive(Default)]
struct ShellMutableData {
    widgets: ShellUiWidgets,
    browser_id: Option<i32>,
    window_closing: bool,
    tabs: Vec<VirtualTabSlot>,
    active_tab_id: u64,
}

pub struct BanyuxShellController {
    pub engine: Arc<EngineContext>,
    pub window_id: u64,
    pub profile_id: i64,
    pub is_private: bool,
    initial_tab_id: u64,
    initial_url: String,
    inner: Mutex<ShellMutableData>,
}

wrap_task! {
    struct DeferredOpenShellTabTask {
        engine: Arc<EngineContext>,
        window_id: u64,
        url: Option<String>,
    }

    impl Task {
        fn execute(&self) {
            let _ = self
                .engine
                .open_tab_in_shell(self.window_id, self.url.as_deref());
        }
    }
}

pub fn post_open_tab_in_shell(engine: Arc<EngineContext>, window_id: u64, url: Option<String>) {
    let mut task = DeferredOpenShellTabTask::new(engine, window_id, url);
    let _ = post_task(ThreadId::UI, Some(&mut task));
}

wrap_task! {
    struct DeferredCloseShellWindowTask {
        shell: Arc<BanyuxShellController>,
    }

    impl Task {
        fn execute(&self) {
            self.shell.close_shell_window();
        }
    }
}

fn make_cef_png_image(png_bytes: &[u8]) -> Option<Image> {
    let img = image_create()?;
    if img.add_png(1.0, Some(png_bytes)) != 0 {
        Some(img)
    } else {
        None
    }
}

fn compact_tab_label(title: &str, url: &str, is_active: bool) -> String {
    let raw = if url.starts_with("banyux://newtab") {
        "New Tab"
    } else if !title.trim().is_empty() && !title.starts_with("banyux://") {
        title.trim()
    } else if let Some(rest) = url.strip_prefix("banyux://") {
        let page = rest.split(['/', '?']).next().unwrap_or("BANYUX");
        match page {
            "bookmarks" => "Bookmarks",
            "history" => "History",
            "downloads" => "Downloads",
            "extensions" => "Extensions",
            "privacy" => "Privacy & Shield",
            "profiles" => "Profiles",
            "settings" => "Settings",
            "diagnostics" => "Diagnostics",
            "crash" => "Tab Crashed",
            _ => "BANYUX",
        }
    } else if !title.trim().is_empty() {
        title.trim()
    } else {
        "Memuat..."
    };

    let mut short = String::new();
    for (idx, ch) in raw.chars().enumerate() {
        if idx >= 20 {
            short.push('…');
            break;
        }
        short.push(ch);
    }
    if is_active {
        format!("● {short}")
    } else {
        format!("  {short}")
    }
}

fn display_url_for_omnibox(url: &str) -> String {
    if url.starts_with("banyux://newtab") || url == "about:blank" {
        String::new()
    } else {
        url.to_string()
    }
}

fn style_nav_button(
    btn: &LabelButton,
    bg: u32,
    fg: u32,
    min_w: c_int,
    height: c_int,
    tooltip: &str,
) {
    btn.set_background_color(bg);
    btn.set_enabled_text_colors(fg);
    btn.set_text_color(ButtonState::DISABLED, COL_TEXT_DISABLED);
    btn.set_font_list(Some(&CefString::from("Sans, Bold 13px")));
    btn.set_minimum_size(Some(&Size {
        width: min_w,
        height,
    }));
    btn.set_maximum_size(Some(&Size { width: 260, height }));
    if !tooltip.is_empty() {
        btn.set_tooltip_text(Some(&CefString::from(tooltip)));
    }
}

impl BanyuxShellController {
    pub fn spawn(
        engine: &Arc<EngineContext>,
        window_id: u64,
        initial_tab_id: u64,
        profile_id: i64,
        is_private: bool,
        initial_url: &str,
    ) -> Arc<Self> {
        let mut init_data = ShellMutableData::default();
        init_data
            .tabs
            .push(VirtualTabSlot::new(initial_tab_id, initial_url));
        init_data.active_tab_id = initial_tab_id;

        let controller = Arc::new(Self {
            engine: engine.clone(),
            window_id,
            profile_id,
            is_private,
            initial_tab_id,
            initial_url: initial_url.to_string(),
            inner: Mutex::new(init_data),
        });
        {
            let mut guard = engine.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.shell_windows.insert(window_id, controller.clone());
        }

        let mut win_delegate = BanyuxShellWindowDelegate::new(controller.clone());
        let _ = window_create_top_level(Some(&mut win_delegate));
        controller
    }

    pub fn release_views(&self) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.window_closing = true;
        guard.widgets = ShellUiWidgets::default();
    }

    pub fn close_shell_window(&self) {
        let win_opt = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.window_closing {
                None
            } else {
                guard.widgets.window.clone()
            }
        };
        if let Some(win) = win_opt {
            win.close();
        }
    }

    pub fn active_tab_id(&self) -> u64 {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.active_tab_id
    }

    pub fn tab_count(&self) -> usize {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.tabs.len()
    }

    pub fn can_active_tab_go_back(&self) -> bool {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .tabs
            .iter()
            .find(|t| t.tab_id == guard.active_tab_id)
            .map(|t| t.can_go_back())
            .unwrap_or(false)
    }

    fn default_newtab_url(&self) -> String {
        if self.is_private {
            "banyux://newtab?mode=private".to_string()
        } else {
            self.engine.core.config().homepage
        }
    }

    pub fn active_browser(&self) -> Option<Browser> {
        let bv = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.widgets.browser_view.clone()
        }?;
        bv.browser()
    }

    pub fn bind_browser_id(&self, _tab_id: u64, browser_id: i32) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.browser_id = Some(browser_id);
    }

    fn sync_binding_active_tab_id(&self, active_tab_id: u64) {
        let bid_opt = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.browser_id
        };
        if let Some(bid) = bid_opt {
            let mut guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(binding) = guard.browsers.get_mut(&bid) {
                binding.tab_id = active_tab_id;
            }
        }
    }

    pub fn open_new_tab(self: &Arc<Self>, target_url_opt: Option<&str>) -> bool {
        let target_url = target_url_opt
            .map(str::to_string)
            .unwrap_or_else(|| self.default_newtab_url());
        let Ok(tab_state) = self
            .engine
            .core
            .tabs
            .open_tab(self.window_id, &target_url, "New Tab")
        else {
            return false;
        };

        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .tabs
                .push(VirtualTabSlot::new(tab_state.tab_id, &target_url));
            guard.active_tab_id = tab_state.tab_id;
        }
        self.sync_binding_active_tab_id(tab_state.tab_id);

        if let Some(mf) = self.active_browser().and_then(|b| b.main_frame()) {
            mf.load_url(Some(&CefString::from(target_url.as_str())));
        }
        self.rebuild_tab_strip_and_sync_toolbar();
        true
    }

    pub fn switch_to_tab(self: &Arc<Self>, target_tab_id: u64) {
        let target_url_opt = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.active_tab_id == target_tab_id {
                return;
            }
            let Some(slot) = guard.tabs.iter_mut().find(|t| t.tab_id == target_tab_id) else {
                return;
            };
            slot.suppress_stack_push_once = true;
            let u = slot.url.clone();
            guard.active_tab_id = target_tab_id;
            Some(u)
        };

        self.sync_binding_active_tab_id(target_tab_id);
        self.engine.core.tabs.focus_window(self.window_id);

        if let Some(target_url) = target_url_opt {
            if !target_url.is_empty() {
                if let Some(mf) = self.active_browser().and_then(|b| b.main_frame()) {
                    mf.load_url(Some(&CefString::from(target_url.as_str())));
                }
            }
        }
        self.rebuild_tab_strip_and_sync_toolbar();
    }

    pub fn cycle_tab(self: &Arc<Self>, delta: isize) {
        let next_tab_opt = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.tabs.len() <= 1 {
                None
            } else {
                let cur_idx = guard
                    .tabs
                    .iter()
                    .position(|t| t.tab_id == guard.active_tab_id)
                    .unwrap_or(0);
                let len = guard.tabs.len() as isize;
                let next_idx = (cur_idx as isize + delta).rem_euclid(len) as usize;
                guard.tabs.get(next_idx).map(|t| t.tab_id)
            }
        };
        if let Some(next_id) = next_tab_opt {
            self.switch_to_tab(next_id);
        }
    }

    pub fn request_close_tab(self: &Arc<Self>, target_tab_id: u64) {
        enum CloseAction {
            CloseWholeWindow(Option<BrowserView>),
            SwitchToRemaining {
                new_active_id: u64,
                load_url: Option<String>,
            },
        }

        let action = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(pos) = guard.tabs.iter().position(|t| t.tab_id == target_tab_id) else {
                return;
            };
            if guard.tabs.len() <= 1 {
                CloseAction::CloseWholeWindow(guard.widgets.browser_view.clone())
            } else {
                let was_active = guard.active_tab_id == target_tab_id;
                guard.tabs.remove(pos);
                let new_active_id = if was_active {
                    let next_idx = pos.min(guard.tabs.len() - 1);
                    let next_tab_id = {
                        let slot = &mut guard.tabs[next_idx];
                        slot.suppress_stack_push_once = true;
                        slot.tab_id
                    };
                    guard.active_tab_id = next_tab_id;
                    next_tab_id
                } else {
                    guard.active_tab_id
                };
                let load_url = if was_active {
                    guard
                        .tabs
                        .iter()
                        .find(|t| t.tab_id == new_active_id)
                        .map(|t| t.url.clone())
                } else {
                    None
                };
                CloseAction::SwitchToRemaining {
                    new_active_id,
                    load_url,
                }
            }
        };

        match action {
            CloseAction::CloseWholeWindow(_bv_opt) => {
                self.close_shell_window();
            }
            CloseAction::SwitchToRemaining {
                new_active_id,
                load_url,
            } => {
                let _ = self
                    .engine
                    .core
                    .tabs
                    .close_tab(self.window_id, target_tab_id);
                self.sync_binding_active_tab_id(new_active_id);
                if let Some(u) = load_url {
                    if !u.is_empty() {
                        if let Some(mf) = self.active_browser().and_then(|b| b.main_frame()) {
                            mf.load_url(Some(&CefString::from(u.as_str())));
                        }
                    }
                }
                self.rebuild_tab_strip_and_sync_toolbar();
            }
        }
    }

    pub fn request_close_active_tab(self: &Arc<Self>) {
        let active_id = self.active_tab_id();
        self.request_close_tab(active_id);
    }

    pub fn on_browser_closed(self: &Arc<Self>, _closing_browser_id: i32) {
        let should_schedule_win_close = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.browser_id = None;
            guard.widgets.browser_view = None;
            !guard.window_closing && guard.widgets.window.is_some()
        };
        if should_schedule_win_close {
            let mut task = DeferredCloseShellWindowTask::new(self.clone());
            let _ = post_task(ThreadId::UI, Some(&mut task));
        }
    }

    pub fn update_tab_title(self: &Arc<Self>, tab_id: u64, title: &str) {
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let target = guard.active_tab_id;
            let lookup_id = if guard.tabs.iter().any(|t| t.tab_id == tab_id) {
                tab_id
            } else {
                target
            };
            if let Some(slot) = guard.tabs.iter_mut().find(|t| t.tab_id == lookup_id) {
                if slot.title == title {
                    return;
                }
                slot.title = title.to_string();
            } else {
                return;
            }
        }
        self.rebuild_tab_strip_and_sync_toolbar();
    }

    pub fn update_tab_url(self: &Arc<Self>, _tab_id: u64, url: &str) {
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let active_id = guard.active_tab_id;
            if let Some(slot) = guard.tabs.iter_mut().find(|t| t.tab_id == active_id) {
                slot.record_committed_url(url);
            }
        }
        self.rebuild_tab_strip_and_sync_toolbar();
    }

    pub fn update_tab_loading(
        self: &Arc<Self>,
        _tab_id: u64,
        is_loading: bool,
        _cef_can_back: bool,
        _cef_can_fwd: bool,
    ) {
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let active_id = guard.active_tab_id;
            if let Some(slot) = guard.tabs.iter_mut().find(|t| t.tab_id == active_id) {
                slot.is_loading = is_loading;
            }
        }
        self.sync_toolbar_only();
    }

    fn sync_toolbar_only(&self) {
        let (active_opt, widgets_snap) = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let active = guard
                .tabs
                .iter()
                .find(|t| t.tab_id == guard.active_tab_id)
                .cloned();
            (
                active,
                (
                    guard.widgets.window.clone(),
                    guard.widgets.back_btn.clone(),
                    guard.widgets.fwd_btn.clone(),
                    guard.widgets.reload_btn.clone(),
                    guard.widgets.omnibox.clone(),
                    guard.widgets.star_btn.clone(),
                    guard.widgets.shield_btn.clone(),
                ),
            )
        };

        let Some(active) = active_opt else {
            return;
        };
        let (win_opt, back_opt, fwd_opt, reload_opt, omni_opt, star_opt, shield_opt) = widgets_snap;

        if let Some(win) = win_opt {
            let suffix = if self.is_private {
                "BANYUX Browser (Private)"
            } else {
                "BANYUX Browser"
            };
            let win_title = if active.title.trim().is_empty() {
                suffix.to_string()
            } else {
                format!("{} — {suffix}", active.title.trim())
            };
            win.set_title(Some(&CefString::from(win_title.as_str())));
        }

        if let Some(back) = back_opt {
            back.set_state(if active.can_go_back() {
                ButtonState::NORMAL
            } else {
                ButtonState::DISABLED
            });
        }
        if let Some(fwd) = fwd_opt {
            fwd.set_state(if active.can_go_forward() {
                ButtonState::NORMAL
            } else {
                ButtonState::DISABLED
            });
        }
        if let Some(reload) = reload_opt {
            let glyph = if active.is_loading {
                " \u{2715} "
            } else {
                " \u{27F3} "
            };
            reload.set_text(Some(&CefString::from(glyph)));
        }
        if let Some(omni) = omni_opt {
            let shown = display_url_for_omnibox(&active.url);
            omni.set_text(Some(&CefString::from(shown.as_str())));
            let empty_range = Range { from: 0, to: 0 };
            omni.apply_text_color(COL_TEXT_BRIGHT, Some(&empty_range));
        }
        if let Some(star) = star_opt {
            let is_bookmarked = !self.is_private
                && !active.url.is_empty()
                && !active.url.starts_with("banyux://")
                && self
                    .engine
                    .core
                    .bookmarks
                    .list_all(self.profile_id)
                    .map(|list| {
                        list.iter()
                            .any(|b| b.url.as_deref() == Some(active.url.as_str()))
                    })
                    .unwrap_or(false);
            if is_bookmarked {
                star.set_text(Some(&CefString::from(" \u{2605} ")));
                star.set_enabled_text_colors(COL_ACCENT_BRIGHT);
            } else {
                star.set_text(Some(&CefString::from(" \u{2606} ")));
                star.set_enabled_text_colors(COL_TEXT_BRIGHT);
            }
        }
        if let Some(shield) = shield_opt {
            let blocked = self.engine.core.adblock.blocked_requests_count();
            let label = if blocked > 0 {
                format!(" Shield {blocked} ")
            } else {
                " Shield ".to_string()
            };
            shield.set_text(Some(&CefString::from(label.as_str())));
        }
    }

    fn rebuild_tab_strip_and_sync_toolbar(self: &Arc<Self>) {
        let (strip_opt, tabs_snap, active_id) = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            (
                guard.widgets.tab_strip_panel.clone(),
                guard.tabs.clone(),
                guard.active_tab_id,
            )
        };

        if let Some(strip) = strip_opt {
            strip.remove_all_child_views();

            for slot in &tabs_snap {
                let is_active = slot.tab_id == active_id;
                let pill_bg = if is_active {
                    if self.is_private {
                        COL_PRIVATE_INDIGO
                    } else {
                        COL_BRAND_BLUE
                    }
                } else {
                    COL_SURFACE_BTN
                };
                let pill_fg = if is_active {
                    COL_TEXT_BRIGHT
                } else {
                    COL_TEXT_MUTED
                };
                let label = compact_tab_label(&slot.title, &slot.url, is_active);

                let mut tab_del = TabSelectButtonDelegate::new(self.clone(), slot.tab_id);
                if let Some(tab_btn) =
                    label_button_create(Some(&mut tab_del), Some(&CefString::from(label.as_str())))
                {
                    style_nav_button(&tab_btn, pill_bg, pill_fg, 118, 28, &slot.url);
                    let mut v = View::from(&tab_btn);
                    strip.add_child_view(Some(&mut v));
                }

                let mut close_del = TabCloseButtonDelegate::new(self.clone(), slot.tab_id);
                if let Some(close_btn) =
                    label_button_create(Some(&mut close_del), Some(&CefString::from("\u{00D7}")))
                {
                    style_nav_button(&close_btn, pill_bg, pill_fg, 26, 28, "Tutup Tab (Ctrl+W)");
                    let mut v = View::from(&close_btn);
                    strip.add_child_view(Some(&mut v));
                }
            }

            let mut add_del = CommandButtonDelegate::new(self.clone(), CMD_NEW_TAB);
            if let Some(add_btn) =
                label_button_create(Some(&mut add_del), Some(&CefString::from(" + Tab ")))
            {
                style_nav_button(
                    &add_btn,
                    COL_ACCENT_SKY,
                    COL_TEXT_BRIGHT,
                    58,
                    28,
                    "Tab Baru (Ctrl+T)",
                );
                let mut v = View::from(&add_btn);
                strip.add_child_view(Some(&mut v));
            }

            strip.layout();
        }

        self.sync_toolbar_only();
    }

    pub fn navigate_omnibox_input(&self, raw_input: &str) {
        let trimmed = raw_input.trim();
        if trimmed.is_empty() {
            return;
        }
        let cfg = self.engine.core.config();
        let target = match classify_omnibox_input(trimmed, &cfg) {
            OmniboxResolution::NavigateUrl(u) => u,
            OmniboxResolution::SearchQuery { target_url, .. } => target_url,
            OmniboxResolution::BlockedScheme(_) => return,
        };
        if let Some(mf) = self.active_browser().and_then(|b| b.main_frame()) {
            mf.load_url(Some(&CefString::from(target.as_str())));
        }
    }

    fn open_or_focus_internal_page(self: &Arc<Self>, url: &str) {
        let existing_tab = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .tabs
                .iter()
                .find(|t| t.url.trim_end_matches('/') == url.trim_end_matches('/'))
                .map(|t| t.tab_id)
        };
        if let Some(tid) = existing_tab {
            self.switch_to_tab(tid);
        } else {
            let _ = self.open_new_tab(Some(url));
        }
    }

    pub fn execute_shell_command(self: &Arc<Self>, cmd: c_int) {
        match cmd {
            CMD_NEW_TAB => {
                let _ = self.open_new_tab(None);
            }
            CMD_CLOSE_TAB => {
                self.request_close_active_tab();
            }
            CMD_REOPEN_TAB => {
                if !self.is_private {
                    if let Ok(Some(restored)) =
                        self.engine.core.tabs.reopen_last_closed_tab(self.window_id)
                    {
                        {
                            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                            guard
                                .tabs
                                .push(VirtualTabSlot::new(restored.tab_id, &restored.url));
                            guard.active_tab_id = restored.tab_id;
                        }
                        self.sync_binding_active_tab_id(restored.tab_id);
                        if let Some(mf) = self.active_browser().and_then(|b| b.main_frame()) {
                            mf.load_url(Some(&CefString::from(restored.url.as_str())));
                        }
                        self.rebuild_tab_strip_and_sync_toolbar();
                    }
                }
            }
            CMD_NEXT_TAB => self.cycle_tab(1),
            CMD_PREV_TAB => self.cycle_tab(-1),
            CMD_FOCUS_OMNIBOX => {
                let omni_opt = {
                    let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    guard.widgets.omnibox.clone()
                };
                if let Some(omni) = omni_opt {
                    omni.request_focus();
                    omni.select_all(0);
                }
            }
            CMD_BACK => {
                let target_opt = {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    let active_id = guard.active_tab_id;
                    guard
                        .tabs
                        .iter_mut()
                        .find(|t| t.tab_id == active_id && t.nav_index > 0)
                        .and_then(|t| {
                            t.nav_index -= 1;
                            t.suppress_stack_push_once = true;
                            t.nav_stack.get(t.nav_index).cloned()
                        })
                };
                if let Some(target_url) = target_opt {
                    if let Some(mf) = self.active_browser().and_then(|b| b.main_frame()) {
                        mf.load_url(Some(&CefString::from(target_url.as_str())));
                    }
                    self.sync_toolbar_only();
                }
            }
            CMD_FORWARD => {
                let target_opt = {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    let active_id = guard.active_tab_id;
                    guard
                        .tabs
                        .iter_mut()
                        .find(|t| t.tab_id == active_id && t.nav_index + 1 < t.nav_stack.len())
                        .and_then(|t| {
                            t.nav_index += 1;
                            t.suppress_stack_push_once = true;
                            t.nav_stack.get(t.nav_index).cloned()
                        })
                };
                if let Some(target_url) = target_opt {
                    if let Some(mf) = self.active_browser().and_then(|b| b.main_frame()) {
                        mf.load_url(Some(&CefString::from(target_url.as_str())));
                    }
                    self.sync_toolbar_only();
                }
            }
            CMD_RELOAD => {
                let is_loading = {
                    let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    guard
                        .tabs
                        .iter()
                        .find(|t| t.tab_id == guard.active_tab_id)
                        .map(|t| t.is_loading)
                        .unwrap_or(false)
                };
                if let Some(b) = self.active_browser() {
                    if is_loading {
                        b.stop_load();
                    } else {
                        b.reload();
                    }
                }
            }
            CMD_HOME => {
                let home = self.default_newtab_url();
                if let Some(mf) = self.active_browser().and_then(|b| b.main_frame()) {
                    mf.load_url(Some(&CefString::from(home.as_str())));
                }
            }
            CMD_BOOKMARK_PAGE => {
                if self.is_private {
                    self.open_or_focus_internal_page("banyux://bookmarks");
                    return;
                }
                let active_meta = {
                    let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    guard
                        .tabs
                        .iter()
                        .find(|t| t.tab_id == guard.active_tab_id)
                        .map(|t| (t.title.clone(), t.url.clone()))
                };
                if let Some((title, url)) = active_meta {
                    if url.is_empty() || url.starts_with("banyux://") {
                        self.open_or_focus_internal_page("banyux://bookmarks");
                        return;
                    }
                    let existing_id = self
                        .engine
                        .core
                        .bookmarks
                        .list_all(self.profile_id)
                        .ok()
                        .and_then(|list| {
                            list.into_iter()
                                .find(|b| b.url.as_deref() == Some(url.as_str()))
                                .map(|b| b.id)
                        });
                    if let Some(bm_id) = existing_id {
                        let _ = self
                            .engine
                            .core
                            .bookmarks
                            .remove_node(self.profile_id, bm_id);
                    } else {
                        let clean_title = if title.trim().is_empty() {
                            url.as_str()
                        } else {
                            title.trim()
                        };
                        let _ = self.engine.core.bookmarks.add_bookmark(
                            self.profile_id,
                            None,
                            clean_title,
                            &url,
                        );
                    }
                    self.sync_toolbar_only();
                }
            }
            CMD_NEW_WINDOW => {
                let hp = self.engine.core.config().homepage;
                spawn_chrome_window(&self.engine, self.profile_id, false, &hp);
            }
            CMD_NEW_PRIVATE_WINDOW => {
                spawn_chrome_window(
                    &self.engine,
                    self.profile_id,
                    true,
                    "banyux://newtab?mode=private",
                );
            }
            CMD_OPEN_BOOKMARKS => self.open_or_focus_internal_page("banyux://bookmarks"),
            CMD_OPEN_HISTORY => self.open_or_focus_internal_page("banyux://history"),
            CMD_OPEN_DOWNLOADS => self.open_or_focus_internal_page("banyux://downloads"),
            CMD_OPEN_EXTENSIONS_BANYUX => self.open_or_focus_internal_page("banyux://extensions"),
            CMD_OPEN_EXTENSIONS_CHROME => self.open_or_focus_internal_page("chrome://extensions"),
            CMD_OPEN_PRIVACY => self.open_or_focus_internal_page("banyux://privacy"),
            CMD_OPEN_PROFILES => self.open_or_focus_internal_page("banyux://profiles"),
            CMD_OPEN_DIAGNOSTICS | CMD_OPEN_ABOUT => {
                self.open_or_focus_internal_page("banyux://diagnostics")
            }
            CMD_OPEN_SETTINGS => self.open_or_focus_internal_page("banyux://settings"),
            CMD_ZOOM_IN => {
                if let Some(host) = self.active_browser().and_then(|b| b.host()) {
                    host.set_zoom_level((host.zoom_level() + 0.5).min(5.0));
                }
            }
            CMD_ZOOM_OUT => {
                if let Some(host) = self.active_browser().and_then(|b| b.host()) {
                    host.set_zoom_level((host.zoom_level() - 0.5).max(-3.0));
                }
            }
            CMD_ZOOM_RESET => {
                if let Some(host) = self.active_browser().and_then(|b| b.host()) {
                    host.set_zoom_level(0.0);
                }
            }
            CMD_PRINT => {
                if let Some(host) = self.active_browser().and_then(|b| b.host()) {
                    host.print();
                }
            }
            CMD_DEVTOOLS => {
                if let Some(host) = self.active_browser().and_then(|b| b.host()) {
                    if host.has_dev_tools() != 0 {
                        host.close_dev_tools();
                    } else {
                        let wi = WindowInfo::default();
                        let bs = BrowserSettings::default();
                        host.show_dev_tools(Some(&wi), None, Some(&bs), None);
                    }
                }
            }
            _ => {}
        }
    }
}

wrap_button_delegate! {
    struct CommandButtonDelegate {
        shell: Arc<BanyuxShellController>,
        command_id: c_int,
    }

    impl ViewDelegate {}

    impl ButtonDelegate {
        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            self.shell.execute_shell_command(self.command_id);
        }
    }
}

wrap_button_delegate! {
    struct TabSelectButtonDelegate {
        shell: Arc<BanyuxShellController>,
        tab_id: u64,
    }

    impl ViewDelegate {}

    impl ButtonDelegate {
        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            self.shell.switch_to_tab(self.tab_id);
        }
    }
}

wrap_button_delegate! {
    struct TabCloseButtonDelegate {
        shell: Arc<BanyuxShellController>,
        tab_id: u64,
    }

    impl ViewDelegate {}

    impl ButtonDelegate {
        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            self.shell.request_close_tab(self.tab_id);
        }
    }
}

wrap_textfield_delegate! {
    struct BanyuxOmniboxDelegate {
        shell: Arc<BanyuxShellController>,
    }

    impl ViewDelegate {}

    impl TextfieldDelegate {
        fn on_key_event(
            &self,
            textfield: Option<&mut Textfield>,
            event: Option<&KeyEvent>,
        ) -> c_int {
            let (Some(tf), Some(ev)) = (textfield, event) else {
                return 0;
            };
            if (ev.type_ == KeyEventType::RAWKEYDOWN || ev.type_ == KeyEventType::KEYDOWN)
                && ev.windows_key_code == 13
            {
                let raw = CefString::from(&tf.text()).to_string();
                self.shell.navigate_omnibox_input(&raw);
                return 1;
            }
            0
        }
    }
}

wrap_menu_model_delegate! {
    struct BanyuxMenuDelegate {
        shell: Arc<BanyuxShellController>,
    }

    impl MenuModelDelegate {
        fn execute_command(
            &self,
            _menu_model: Option<&mut MenuModel>,
            command_id: c_int,
            _event_flags: EventFlags,
        ) {
            self.shell.execute_shell_command(command_id);
        }
    }
}

fn build_banyux_three_dot_menu(shell: &Arc<BanyuxShellController>) -> Option<MenuModel> {
    let mut delegate = BanyuxMenuDelegate::new(shell.clone());
    let model = menu_model_create(Some(&mut delegate))?;

    let _ = model.add_item(CMD_NEW_TAB, Some(&CefString::from("Tab Baru\tCtrl+T")));
    let _ = model.add_item(
        CMD_NEW_WINDOW,
        Some(&CefString::from("Jendela Baru\tCtrl+N")),
    );
    let _ = model.add_item(
        CMD_NEW_PRIVATE_WINDOW,
        Some(&CefString::from("Jendela Privat Baru\tCtrl+Shift+N")),
    );
    let _ = model.add_item(
        CMD_REOPEN_TAB,
        Some(&CefString::from("Buka Kembali Tab Tertutup\tCtrl+Shift+T")),
    );
    let _ = model.set_enabled(CMD_REOPEN_TAB, i32::from(!shell.is_private));

    let _ = model.add_separator();
    let _ = model.add_item(
        CMD_OPEN_BOOKMARKS,
        Some(&CefString::from("Bookmark\tCtrl+Shift+O")),
    );
    let _ = model.add_item(
        CMD_OPEN_HISTORY,
        Some(&CefString::from("Riwayat (History)\tCtrl+H")),
    );
    let _ = model.add_item(
        CMD_OPEN_DOWNLOADS,
        Some(&CefString::from("Unduhan (Downloads)\tCtrl+J")),
    );
    if let Some(ext_sub) = model.add_sub_menu(
        CMD_SUBMENU_EXTENSIONS,
        Some(&CefString::from("Ekstensi (Extensions)")),
    ) {
        let _ = ext_sub.add_item(
            CMD_OPEN_EXTENSIONS_BANYUX,
            Some(&CefString::from("Manajer Ekstensi BANYUX")),
        );
        let _ = ext_sub.add_item(
            CMD_OPEN_EXTENSIONS_CHROME,
            Some(&CefString::from(
                "Panel Runtime Chromium (chrome://extensions)",
            )),
        );
    } else {
        let _ = model.add_item(
            CMD_OPEN_EXTENSIONS_BANYUX,
            Some(&CefString::from("Ekstensi (Extensions)")),
        );
    }
    let _ = model.add_item(
        CMD_OPEN_PRIVACY,
        Some(&CefString::from("Privasi & Perisai Iklan")),
    );
    let _ = model.add_item(CMD_OPEN_PROFILES, Some(&CefString::from("Profil Browser")));
    let _ = model.add_item(
        CMD_OPEN_DIAGNOSTICS,
        Some(&CefString::from("Diagnostik RAM & Sandbox")),
    );
    let _ = model.add_item(
        CMD_OPEN_SETTINGS,
        Some(&CefString::from("Pengaturan (Settings)")),
    );

    let _ = model.add_separator();
    let _ = model.add_item(
        CMD_ZOOM_IN,
        Some(&CefString::from("Perbesar Tampilan (+)\tCtrl++")),
    );
    let _ = model.add_item(
        CMD_ZOOM_OUT,
        Some(&CefString::from("Perkecil Tampilan (-)\tCtrl+-")),
    );
    let _ = model.add_item(
        CMD_ZOOM_RESET,
        Some(&CefString::from("Ukuran Normal (100%)\tCtrl+0")),
    );
    let _ = model.add_item(
        CMD_PRINT,
        Some(&CefString::from("Cetak Halaman...\tCtrl+P")),
    );
    let _ = model.add_item(
        CMD_DEVTOOLS,
        Some(&CefString::from("Developer Tools (Inspect)\tF12")),
    );

    let _ = model.add_separator();
    let _ = model.add_item(
        CMD_OPEN_ABOUT,
        Some(&CefString::from("Tentang BANYUX Browser")),
    );

    Some(model)
}

wrap_menu_button_delegate! {
    struct BanyuxMenuButtonDelegate {
        shell: Arc<BanyuxShellController>,
    }

    impl ViewDelegate {}
    impl ButtonDelegate {}

    impl MenuButtonDelegate {
        fn on_menu_button_pressed(
            &self,
            menu_button: Option<&mut MenuButton>,
            screen_point: Option<&Point>,
            _button_pressed_lock: Option<&mut MenuButtonPressedLock>,
        ) {
            let Some(mb) = menu_button else {
                return;
            };
            let Some(mut menu_model) = build_banyux_three_dot_menu(&self.shell) else {
                return;
            };
            let bounds = mb.bounds_in_screen();
            let anchor_pt = if bounds.width > 0 && bounds.height > 0 {
                Point {
                    x: bounds.x + bounds.width,
                    y: bounds.y + bounds.height,
                }
            } else {
                screen_point.cloned().unwrap_or(Point { x: 0, y: 0 })
            };
            mb.show_menu(
                Some(&mut menu_model),
                Some(&anchor_pt),
                MenuAnchorPosition::TOPRIGHT,
            );
        }
    }
}

wrap_browser_view_delegate! {
    struct BanyuxShellBvDelegate {}

    impl ViewDelegate {}

    impl BrowserViewDelegate {
        fn chrome_toolbar_type(&self, _browser_view: Option<&mut BrowserView>) -> ChromeToolbarType {
            ChromeToolbarType::NONE
        }

        fn browser_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::CHROME
        }
    }
}

fn register_window_accelerators(win: &Window) {
    win.set_accelerator(CMD_NEW_TAB, b'T' as c_int, 0, 1, 0, 1);
    win.set_accelerator(CMD_CLOSE_TAB, b'W' as c_int, 0, 1, 0, 1);
    win.set_accelerator(CMD_REOPEN_TAB, b'T' as c_int, 1, 1, 0, 1);
    win.set_accelerator(CMD_NEXT_TAB, 9, 0, 1, 0, 1);
    win.set_accelerator(CMD_PREV_TAB, 9, 1, 1, 0, 1);
    win.set_accelerator(CMD_FOCUS_OMNIBOX, b'L' as c_int, 0, 1, 0, 1);
    win.set_accelerator(CMD_NEW_WINDOW, b'N' as c_int, 0, 1, 0, 1);
    win.set_accelerator(CMD_NEW_PRIVATE_WINDOW, b'N' as c_int, 1, 1, 0, 1);
    win.set_accelerator(CMD_DEVTOOLS, 123, 0, 0, 0, 1);
    win.set_accelerator(CMD_RELOAD, 116, 0, 0, 0, 1);

    win.set_accelerator(CMD_RELOAD, b'R' as c_int, 0, 1, 0, 0);
    win.set_accelerator(CMD_BOOKMARK_PAGE, b'D' as c_int, 0, 1, 0, 0);
    win.set_accelerator(CMD_OPEN_HISTORY, b'H' as c_int, 0, 1, 0, 0);
    win.set_accelerator(CMD_OPEN_DOWNLOADS, b'J' as c_int, 0, 1, 0, 0);
    win.set_accelerator(CMD_OPEN_BOOKMARKS, b'O' as c_int, 1, 1, 0, 0);
    win.set_accelerator(CMD_PRINT, b'P' as c_int, 0, 1, 0, 0);
    win.set_accelerator(CMD_ZOOM_IN, 187, 0, 1, 0, 0);
    win.set_accelerator(CMD_ZOOM_OUT, 189, 0, 1, 0, 0);
    win.set_accelerator(CMD_ZOOM_RESET, b'0' as c_int, 0, 1, 0, 0);
    win.set_accelerator(CMD_BACK, 37, 0, 0, 1, 0);
    win.set_accelerator(CMD_FORWARD, 39, 0, 0, 1, 0);
}

wrap_window_delegate! {
    struct BanyuxShellWindowDelegate {
        shell: Arc<BanyuxShellController>,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size {
                width: 1260,
                height: 820,
            }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(win) = window.cloned() else {
                return;
            };

            let title = if self.shell.is_private {
                "BANYUX Browser (Private)"
            } else {
                "BANYUX Browser"
            };
            win.set_title(Some(&CefString::from(title)));
            win.set_background_color(COL_BG_DEEP);

            let mut icon_ok = false;
            if let Some(mut ic32) = make_cef_png_image(BANYUX_ICON_32_PNG) {
                win.set_window_icon(Some(&mut ic32));
                icon_ok = true;
            }
            if let Some(mut ic128) = make_cef_png_image(BANYUX_ICON_128_PNG) {
                win.set_window_app_icon(Some(&mut ic128));
                icon_ok = true;
            }

            let root_box_settings = BoxLayoutSettings {
                horizontal: 0,
                between_child_spacing: 0,
                cross_axis_alignment: AxisAlignment::STRETCH,
                ..Default::default()
            };
            let root_box = win.set_to_box_layout(Some(&root_box_settings));

            // 1. Top Command & Omnibox Deck (BANYUX Deep Midnight Chrome)
            let cmd_panel_opt = panel_create(None);
            let mut back_btn_opt = None;
            let mut fwd_btn_opt = None;
            let mut reload_btn_opt = None;
            let mut omnibox_opt = None;
            let mut star_btn_opt = None;
            let mut shield_btn_opt = None;

            if let Some(cmd_panel) = cmd_panel_opt {
                cmd_panel.set_background_color(COL_BG_DEEP);
                let cmd_box_settings = BoxLayoutSettings {
                    horizontal: 1,
                    inside_border_insets: Insets {
                        top: 6,
                        left: 10,
                        bottom: 6,
                        right: 10,
                    },
                    between_child_spacing: 6,
                    cross_axis_alignment: AxisAlignment::CENTER,
                    minimum_cross_axis_size: 42,
                    ..Default::default()
                };
                let cmd_box = cmd_panel.set_to_box_layout(Some(&cmd_box_settings));

                let brand_label = if self.shell.is_private {
                    " \u{25C6} BANYUX PRIVATE "
                } else {
                    " \u{25C6} BANYUX "
                };
                let brand_bg = if self.shell.is_private {
                    COL_PRIVATE_INDIGO
                } else {
                    COL_BRAND_BLUE
                };
                let mut brand_del =
                    CommandButtonDelegate::new(self.shell.clone(), CMD_OPEN_DIAGNOSTICS);
                if let Some(brand_btn) =
                    label_button_create(Some(&mut brand_del), Some(&CefString::from(brand_label)))
                {
                    style_nav_button(
                        &brand_btn,
                        brand_bg,
                        COL_TEXT_BRIGHT,
                        88,
                        30,
                        "Tentang & Diagnostik BANYUX Browser",
                    );
                    let mut v = View::from(&brand_btn);
                    cmd_panel.add_child_view(Some(&mut v));
                }

                let mut back_del = CommandButtonDelegate::new(self.shell.clone(), CMD_BACK);
                if let Some(btn) =
                    label_button_create(Some(&mut back_del), Some(&CefString::from(" \u{2190} ")))
                {
                    style_nav_button(
                        &btn,
                        COL_SURFACE_BTN,
                        COL_TEXT_BRIGHT,
                        34,
                        30,
                        "Kembali (Alt+Left)",
                    );
                    btn.set_state(ButtonState::DISABLED);
                    let mut v = View::from(&btn);
                    cmd_panel.add_child_view(Some(&mut v));
                    back_btn_opt = Some(btn);
                }

                let mut fwd_del = CommandButtonDelegate::new(self.shell.clone(), CMD_FORWARD);
                if let Some(btn) =
                    label_button_create(Some(&mut fwd_del), Some(&CefString::from(" \u{2192} ")))
                {
                    style_nav_button(
                        &btn,
                        COL_SURFACE_BTN,
                        COL_TEXT_BRIGHT,
                        34,
                        30,
                        "Maju (Alt+Right)",
                    );
                    btn.set_state(ButtonState::DISABLED);
                    let mut v = View::from(&btn);
                    cmd_panel.add_child_view(Some(&mut v));
                    fwd_btn_opt = Some(btn);
                }

                let mut reload_del = CommandButtonDelegate::new(self.shell.clone(), CMD_RELOAD);
                if let Some(btn) =
                    label_button_create(Some(&mut reload_del), Some(&CefString::from(" \u{27F3} ")))
                {
                    style_nav_button(
                        &btn,
                        COL_SURFACE_BTN,
                        COL_TEXT_BRIGHT,
                        34,
                        30,
                        "Muat Ulang (Ctrl+R)",
                    );
                    let mut v = View::from(&btn);
                    cmd_panel.add_child_view(Some(&mut v));
                    reload_btn_opt = Some(btn);
                }

                let mut home_del = CommandButtonDelegate::new(self.shell.clone(), CMD_HOME);
                if let Some(btn) =
                    label_button_create(Some(&mut home_del), Some(&CefString::from(" \u{2302} ")))
                {
                    style_nav_button(
                        &btn,
                        COL_SURFACE_BTN,
                        COL_TEXT_BRIGHT,
                        34,
                        30,
                        "Halaman Utama (New Tab)",
                    );
                    let mut v = View::from(&btn);
                    cmd_panel.add_child_view(Some(&mut v));
                }

                let mut omni_del = BanyuxOmniboxDelegate::new(self.shell.clone());
                if let Some(tf) = textfield_create(Some(&mut omni_del)) {
                    tf.set_background_color(COL_OMNIBOX_BG);
                    tf.set_font_list(Some(&CefString::from("Sans, 13px")));
                    tf.set_placeholder_text(Some(&CefString::from(
                        "Cari atau ketik alamat web (mis. youtube.com)...",
                    )));
                    tf.set_accessible_name(Some(&CefString::from("BANYUX Address and Search Bar")));
                    let empty_range = Range { from: 0, to: 0 };
                    tf.apply_text_color(COL_TEXT_BRIGHT, Some(&empty_range));
                    let mut v = View::from(&tf);
                    cmd_panel.add_child_view(Some(&mut v));
                    if let Some(cb) = &cmd_box {
                        cb.set_flex_for_view(Some(&mut v), 1);
                    }
                    omnibox_opt = Some(tf);
                }

                let mut star_del =
                    CommandButtonDelegate::new(self.shell.clone(), CMD_BOOKMARK_PAGE);
                if let Some(btn) =
                    label_button_create(Some(&mut star_del), Some(&CefString::from(" \u{2606} ")))
                {
                    style_nav_button(
                        &btn,
                        COL_SURFACE_BTN,
                        COL_TEXT_BRIGHT,
                        34,
                        30,
                        "Simpan Bookmark (Ctrl+D)",
                    );
                    let mut v = View::from(&btn);
                    cmd_panel.add_child_view(Some(&mut v));
                    star_btn_opt = Some(btn);
                }

                let mut shield_del =
                    CommandButtonDelegate::new(self.shell.clone(), CMD_OPEN_PRIVACY);
                if let Some(btn) =
                    label_button_create(Some(&mut shield_del), Some(&CefString::from(" Shield ")))
                {
                    style_nav_button(
                        &btn,
                        COL_SURFACE_BTN,
                        COL_ACCENT_BRIGHT,
                        66,
                        30,
                        "Privasi & Perisai Iklan BANYUX",
                    );
                    let mut v = View::from(&btn);
                    cmd_panel.add_child_view(Some(&mut v));
                    shield_btn_opt = Some(btn);
                }

                let mut menu_del = BanyuxMenuButtonDelegate::new(self.shell.clone());
                if let Some(mb) =
                    menu_button_create(Some(&mut menu_del), Some(&CefString::from(" \u{22EE} ")))
                {
                    mb.set_background_color(COL_BRAND_BLUE);
                    mb.set_enabled_text_colors(COL_TEXT_BRIGHT);
                    mb.set_font_list(Some(&CefString::from("Sans, Bold 15px")));
                    mb.set_minimum_size(Some(&Size {
                        width: 36,
                        height: 30,
                    }));
                    mb.set_tooltip_text(Some(&CefString::from("Menu BANYUX Browser")));
                    let mut v = View::from(&mb);
                    cmd_panel.add_child_view(Some(&mut v));
                }

                let mut cmd_view = View::from(&cmd_panel);
                win.add_child_view(Some(&mut cmd_view));
            }

            // 2. Second-Row BANYUX Pill Tab Rail (Below Command Deck!)
            let tab_strip_opt = panel_create(None);
            if let Some(strip) = &tab_strip_opt {
                strip.set_background_color(COL_BG_RAIL);
                let strip_box = BoxLayoutSettings {
                    horizontal: 1,
                    inside_border_insets: Insets {
                        top: 4,
                        left: 10,
                        bottom: 5,
                        right: 10,
                    },
                    between_child_spacing: 5,
                    cross_axis_alignment: AxisAlignment::CENTER,
                    minimum_cross_axis_size: 36,
                    ..Default::default()
                };
                let _ = strip.set_to_box_layout(Some(&strip_box));
                let mut strip_view = View::from(strip);
                win.add_child_view(Some(&mut strip_view));
            }

            // 3. Single Active CefBrowserView Content Deck (1:1 Widget ownership, Flex = 1)
            let mut req_ctx = self
                .shell
                .engine
                .get_or_create_request_context(self.shell.profile_id, self.shell.is_private);
            let mut client = BanyuxClient::new(
                self.shell.engine.clone(),
                self.shell.window_id,
                self.shell.initial_tab_id,
                self.shell.profile_id,
                self.shell.is_private,
            );
            let mut bv_delegate = BanyuxShellBvDelegate::new();
            let browser_settings = BrowserSettings::default();
            let url_cef = CefString::from(self.shell.initial_url.as_str());
            let bv_opt = browser_view_create(
                Some(&mut client),
                Some(&url_cef),
                Some(&browser_settings),
                None,
                req_ctx.as_mut(),
                Some(&mut bv_delegate),
            );

            {
                let mut guard = self.shell.inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.widgets = ShellUiWidgets {
                    window: Some(win.clone()),
                    browser_view: bv_opt.clone(),
                    tab_strip_panel: tab_strip_opt,
                    back_btn: back_btn_opt,
                    fwd_btn: fwd_btn_opt,
                    reload_btn: reload_btn_opt,
                    omnibox: omnibox_opt,
                    star_btn: star_btn_opt,
                    shield_btn: shield_btn_opt,
                };
            }

            if let Some(bv) = &bv_opt {
                let mut bv_view = View::from(bv);
                win.add_child_view(Some(&mut bv_view));
                if let Some(rb) = &root_box {
                    rb.set_flex_for_view(Some(&mut bv_view), 1);
                }
            }

            register_window_accelerators(&win);
            self.shell.rebuild_tab_strip_and_sync_toolbar();

            self.shell.engine.record_event(&format!(
                "CUSTOM_SHELL_READY:wm_class=org.banyux.Browser:icon={icon_ok}:menu_items={CUSTOM_MENU_TOTAL_ITEMS}"
            ));

            win.show();
        }

        fn on_window_closing(&self, _window: Option<&mut Window>) {
            let mut guard = self.shell.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.window_closing = true;
        }

        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            self.shell.release_views();
            let should_quit = {
                let mut guard = self
                    .shell
                    .engine
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                guard.shell_windows.remove(&self.shell.window_id);
                guard.browsers.is_empty() && guard.shell_windows.is_empty()
            };
            if should_quit {
                quit_message_loop();
            }
        }

        fn can_close(&self, _window: Option<&mut Window>) -> c_int {
            let bv_opt = {
                let guard = self.shell.inner.lock().unwrap_or_else(|e| e.into_inner());
                if guard.browser_id.is_none() {
                    None
                } else {
                    guard.widgets.browser_view.clone()
                }
            };
            if let Some(bv) = bv_opt {
                if let Some(browser) = bv.browser() {
                    if let Some(host) = browser.host() {
                        return host.try_close_browser();
                    }
                }
            }
            1
        }

        fn on_accelerator(&self, _window: Option<&mut Window>, command_id: c_int) -> c_int {
            self.shell.execute_shell_command(command_id);
            1
        }

        fn initial_show_state(&self, _window: Option<&mut Window>) -> ShowState {
            ShowState::NORMAL
        }

        fn window_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::CHROME
        }

        fn linux_window_properties(
            &self,
            _window: Option<&mut Window>,
            properties: Option<&mut LinuxWindowProperties>,
        ) -> c_int {
            let Some(props) = properties else {
                return 0;
            };
            props.wayland_app_id = CefString::from("org.banyux.Browser");
            props.wm_class_class = CefString::from("org.banyux.Browser");
            props.wm_class_name = CefString::from("banyux-browser");
            props.wm_role_name = CefString::from("browser");
            1
        }
    }
}
