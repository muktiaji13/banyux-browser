// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist
//
// Firefox Proton-inspired BANYUX Browser native window shell built on CEF Views.
// Hosts live per-tab BrowserViews inside a multi-tab content deck (background tabs stay alive
// and enter Chromium's native hidden-tab throttling without reloading), renders real website
// favicons on floating island tabs, and provides in-window SDF vector-icon flyout menus for
// the toolbar Profile Switcher and 3-line Hamburger Application Menu on both X11 and Wayland.

use crate::client_handlers::BanyuxClient;
use crate::shell_icons::{
    apply_icon_button_states, render_icon_image, IconButtonPalette, IconGlyph,
};
use crate::window_manager::{spawn_chrome_window, EngineContext};
use browser_common::omnibox::{classify_omnibox_input, OmniboxResolution};
use cef::*;
use std::os::raw::c_int;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

const BANYUX_ICON_32_PNG: &[u8] =
    include_bytes!("../../../resources/icons/hicolor/32x32/apps/org.banyux.Browser.png");
const BANYUX_ICON_128_PNG: &[u8] =
    include_bytes!("../../../resources/icons/hicolor/128x128/apps/org.banyux.Browser.png");

// Firefox Proton structure infused with BANYUX Executive Cobalt & Graphite Slate tokens
const COL_TABBAR_BG: u32 = 0xFF13_1720;
const COL_TOOLBAR_BG: u32 = 0xFF1B_212E;
const COL_TOOLBAR_SEP: u32 = 0xFF2B_3447;

const COL_TAB_ACTIVE_BG: u32 = 0xFF27_3042;
const COL_TAB_ACTIVE_BORDER: u32 = 0xFF38_455E;
const COL_TAB_PRIV_ACTIVE_BG: u32 = 0xFF23_2742;
const COL_TAB_INACTIVE_BG: u32 = 0xFF13_1720;
const COL_TAB_DIVIDER: u32 = 0xFF25_2E40;
const COL_TAB_ACCENT_LINE: u32 = 0xFF3B_82F6;
const COL_TAB_PRIV_LINE: u32 = 0xFF81_8CF8;

const COL_CAPSULE_BG: u32 = 0xFF12_161F;
const COL_CAPSULE_BORDER: u32 = 0xFF31_3C52;
const COL_CAPSULE_FOCUS: u32 = 0xFF3B_82F6;

const COL_POPUP_BG: u32 = 0xFF1B_212E;
const COL_POPUP_HEADER_BG: u32 = 0xFF22_2A3B;
const COL_POPUP_BORDER: u32 = 0xFF32_3D52;

const COL_ICON_NORMAL: u32 = 0xFFCB_D5E1;
const COL_ICON_MUTED: u32 = 0xFF94_A3B8;
const COL_ICON_DISABLED: u32 = 0xFF47_5569;
const COL_ICON_HOVER_FG: u32 = 0xFF60_A5FA;
const COL_ICON_HOVER_BG: u32 = 0xFF26_2F42;
const COL_ICON_PRESS_BG: u32 = 0xFF1D_4ED8;

const COL_TEXT_BRIGHT: u32 = 0xFFF1_F5F9;
const COL_TEXT_MUTED: u32 = 0xFF94_A3B8;

const TAB_STRIP_LEADING_VIEWS: c_int = 2;

// Custom command IDs (>= MENU_ID_USER_FIRST = 26500)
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
pub const CMD_OPEN_DIAGNOSTICS: c_int = 27027;
const CMD_OPEN_SETTINGS: c_int = 27028;
pub const CMD_OPEN_ABOUT: c_int = 27029;
const CMD_OPEN_GOOGLE_LOGIN: c_int = 27031;

const CMD_ZOOM_IN: c_int = 27040;
const CMD_ZOOM_OUT: c_int = 27041;
const CMD_ZOOM_RESET: c_int = 27042;
const CMD_PRINT: c_int = 27043;
const CMD_DEVTOOLS: c_int = 27044;
pub const CMD_TOGGLE_FULLSCREEN: c_int = 27045;
pub const CMD_TOGGLE_APP_MENU: c_int = 27046;
pub const CMD_TOGGLE_PROFILE_MENU: c_int = 27047;
const CMD_DISMISS_POPUP: c_int = 27048;

const CUSTOM_MENU_TOTAL_ITEMS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivePopupKind {
    AppMenu,
    ProfileMenu,
}

#[derive(Clone)]
struct VirtualTabSlot {
    tab_id: u64,
    title: String,
    url: String,
    is_loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    favicon: Option<Image>,
    favicon_url: String,
    browser_view: Option<BrowserView>,
    browser_id: Option<i32>,
    is_chrome_style: bool,
}

impl VirtualTabSlot {
    fn new(
        tab_id: u64,
        initial_url: &str,
        browser_view: Option<BrowserView>,
        is_chrome_style: bool,
    ) -> Self {
        Self {
            tab_id,
            title: "New Tab".to_string(),
            url: initial_url.to_string(),
            is_loading: true,
            can_go_back: false,
            can_go_forward: false,
            favicon: None,
            favicon_url: String::new(),
            browser_view,
            browser_id: None,
            is_chrome_style,
        }
    }
}

wrap_panel_delegate! {
    struct ColoredPanelDelegate {
        argb: Arc<AtomicU32>,
        fixed_width: c_int,
        fixed_height: c_int,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            if self.fixed_width > 0 || self.fixed_height > 0 {
                Size {
                    width: self.fixed_width.max(1),
                    height: self.fixed_height.max(1),
                }
            } else {
                Size::default()
            }
        }

        fn minimum_size(&self, _view: Option<&mut View>) -> Size {
            if self.fixed_width > 0 || self.fixed_height > 0 {
                Size {
                    width: self.fixed_width,
                    height: self.fixed_height,
                }
            } else {
                Size::default()
            }
        }

        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(v) = view {
                v.set_background_color(self.argb.load(Ordering::Relaxed));
            }
        }
    }

    impl PanelDelegate {}
}

#[derive(Clone)]
struct ThemedPanel {
    panel: Panel,
    argb: Arc<AtomicU32>,
}

impl ThemedPanel {
    fn create(initial_argb: u32, fixed_height: c_int) -> Option<Self> {
        Self::create_sized(initial_argb, 0, fixed_height)
    }

    fn create_sized(initial_argb: u32, fixed_width: c_int, fixed_height: c_int) -> Option<Self> {
        let argb = Arc::new(AtomicU32::new(initial_argb));
        let mut del = ColoredPanelDelegate::new(argb.clone(), fixed_width, fixed_height);
        let panel = panel_create(Some(&mut del))?;
        panel.set_background_color(initial_argb);
        Some(Self { panel, argb })
    }

    fn set_color(&self, argb: u32) {
        self.argb.store(argb, Ordering::Relaxed);
        self.panel.set_background_color(argb);
    }
}

#[derive(Clone)]
struct TabIslandViews {
    row_panel: ThemedPanel,
    frame_panel: ThemedPanel,
    card_panel: ThemedPanel,
    accent_bar: ThemedPanel,
    body_panel: ThemedPanel,
    divider_bar: ThemedPanel,
    select_btn: LabelButton,
    select_fg: Arc<AtomicU32>,
    close_btn: LabelButton,
}

#[derive(Default)]
struct ShellUiWidgets {
    window: Option<Window>,
    workspace_row_panel: Option<ThemedPanel>,
    content_deck_panel: Option<ThemedPanel>,
    content_deck_layout: Option<BoxLayout>,
    flyout_border_panel: Option<ThemedPanel>,
    app_menu_card: Option<ThemedPanel>,
    profile_menu_card: Option<ThemedPanel>,
    parked_chrome_bv: Option<(BrowserView, Option<i32>)>,
    popup_kind: Option<ActivePopupKind>,
    tab_strip_panel: Option<ThemedPanel>,
    cmd_panel: Option<ThemedPanel>,
    separator_panel: Option<ThemedPanel>,
    url_border_panel: Option<ThemedPanel>,
    url_inner_panel: Option<ThemedPanel>,
    tab_islands: Vec<TabIslandViews>,
    crest_btn: Option<LabelButton>,
    add_tab_btn: Option<LabelButton>,
    back_btn: Option<LabelButton>,
    fwd_btn: Option<LabelButton>,
    reload_btn: Option<LabelButton>,
    home_btn: Option<LabelButton>,
    omnibox: Option<Textfield>,
    star_btn: Option<LabelButton>,
    shield_btn: Option<LabelButton>,
    ext_btn: Option<LabelButton>,
    profile_btn: Option<LabelButton>,
    fullscreen_btn: Option<LabelButton>,
    menu_btn: Option<LabelButton>,
}

#[derive(Default)]
struct ShellMutableData {
    widgets: ShellUiWidgets,
    window_closing: bool,
    fullscreen_active: bool,
    reload_showing_stop: bool,
    star_showing_filled: bool,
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

#[derive(Clone)]
enum ShellUiAction {
    ExecuteCommand(c_int),
    SelectSlot(usize),
    CloseSlot(usize),
    CloseTabId(u64),
    NavigateOmnibox(String),
    LaunchProfileWindow(i64),
}

// Views callbacks execute while C++ widgets are still on the call stack.
// Deferring shell mutations onto ThreadId::UI ensures the active CefButtonView
// unwinds completely before any state or layout update runs.
wrap_task! {
    struct DeferredShellActionTask {
        shell: Arc<BanyuxShellController>,
        action: ShellUiAction,
    }

    impl Task {
        fn execute(&self) {
            match &self.action {
                ShellUiAction::ExecuteCommand(cmd) => self.shell.execute_shell_command(*cmd),
                ShellUiAction::SelectSlot(idx) => {
                    self.shell.dismiss_popup_menu();
                    if let Some(tab_id) = self.shell.tab_id_at_slot(*idx) {
                        self.shell.switch_to_tab(tab_id);
                    }
                }
                ShellUiAction::CloseSlot(idx) => {
                    self.shell.dismiss_popup_menu();
                    if let Some(tab_id) = self.shell.tab_id_at_slot(*idx) {
                        self.shell.request_close_tab(tab_id);
                    }
                }
                ShellUiAction::CloseTabId(tab_id) => {
                    self.shell.dismiss_popup_menu();
                    self.shell.request_close_tab(*tab_id);
                }
                ShellUiAction::NavigateOmnibox(raw) => {
                    self.shell.dismiss_popup_menu();
                    self.shell.navigate_omnibox_input(raw);
                }
                ShellUiAction::LaunchProfileWindow(prof_id) => {
                    self.shell.dismiss_popup_menu();
                    let hp = self.shell.engine.core.config().homepage;
                    spawn_chrome_window(&self.shell.engine, *prof_id, false, &hp);
                }
            }
        }
    }
}

fn post_shell_action(shell: &Arc<BanyuxShellController>, action: ShellUiAction) {
    let mut task = DeferredShellActionTask::new(shell.clone(), action);
    let _ = post_task(ThreadId::UI, Some(&mut task));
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

fn compact_tab_label(title: &str, url: &str) -> String {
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
            "about" => "About BANYUX",
            "crash" => "Tab Crashed",
            _ => "BANYUX",
        }
    } else if !title.trim().is_empty() {
        title.trim()
    } else {
        "Loading..."
    };

    let mut short = String::from(" ");
    for (idx, ch) in raw.chars().enumerate() {
        if idx >= 21 {
            short.push('…');
            break;
        }
        short.push(ch);
    }
    short
}

fn display_url_for_omnibox(url: &str) -> String {
    if url.starts_with("banyux://newtab") || url == "about:blank" {
        String::new()
    } else {
        url.to_string()
    }
}

fn toolbar_icon_palette(normal_fg: u32, radius_dip: f32) -> IconButtonPalette {
    IconButtonPalette {
        normal_fg,
        hover_fg: COL_ICON_HOVER_FG,
        hover_bg: COL_ICON_HOVER_BG,
        press_bg: COL_ICON_PRESS_BG,
        disabled_fg: COL_ICON_DISABLED,
        radius_dip,
    }
}

fn create_firefox_icon_button(
    shell: &Arc<BanyuxShellController>,
    cmd: c_int,
    glyph: IconGlyph,
    dip_size: u32,
    normal_fg: u32,
    tooltip: &str,
) -> Option<LabelButton> {
    let mut del = CommandButtonDelegate::new(shell.clone(), cmd);
    let btn = label_button_create(Some(&mut del), Some(&CefString::from("")))?;
    let sz = Size {
        width: dip_size as c_int,
        height: dip_size as c_int,
    };
    btn.set_minimum_size(Some(&sz));
    btn.set_maximum_size(Some(&sz));
    btn.set_ink_drop_enabled(0);
    btn.set_background_color(0x0000_0000);
    apply_icon_button_states(&btn, glyph, dip_size, toolbar_icon_palette(normal_fg, 7.0));
    if !tooltip.is_empty() {
        btn.set_tooltip_text(Some(&CefString::from(tooltip)));
        btn.set_accessible_name(Some(&CefString::from(tooltip)));
    }
    Some(btn)
}

fn apply_banyux_views_theme(win: &Window) {
    use sys::cef_color_id_t as cid;
    let pairs: &[(cid, u32)] = &[
        (cid::CEF_ColorPrimaryBackground, COL_TOOLBAR_BG),
        (cid::CEF_ColorPrimaryForeground, COL_TEXT_BRIGHT),
        (cid::CEF_ColorSecondaryForeground, COL_TEXT_MUTED),
        (cid::CEF_ColorButtonBackground, 0x0000_0000),
        (cid::CEF_ColorButtonBackgroundPressed, COL_ICON_PRESS_BG),
        (cid::CEF_ColorButtonBorder, 0x0000_0000),
        (cid::CEF_ColorButtonBorderDisabled, 0x0000_0000),
        (cid::CEF_ColorButtonForeground, COL_TEXT_BRIGHT),
        (cid::CEF_ColorButtonForegroundDisabled, COL_ICON_DISABLED),
        (cid::CEF_ColorButtonHoverBackgroundText, COL_TAB_ACTIVE_BG),
        (cid::CEF_ColorFocusableBorderFocused, 0x0000_0000),
        (cid::CEF_ColorFocusableBorderUnfocused, 0x0000_0000),
        (cid::CEF_ColorMenuBackground, COL_POPUP_BG),
        (cid::CEF_ColorMenuBorder, COL_POPUP_BORDER),
        (
            cid::CEF_ColorMenuItemBackgroundHighlighted,
            COL_ICON_PRESS_BG,
        ),
        (cid::CEF_ColorMenuItemBackgroundSelected, COL_ICON_PRESS_BG),
        (cid::CEF_ColorMenuItemForeground, COL_TEXT_BRIGHT),
        (cid::CEF_ColorMenuItemForegroundDisabled, COL_ICON_DISABLED),
        (cid::CEF_ColorMenuItemForegroundSelected, 0xFFFF_FFFF),
        (cid::CEF_ColorMenuSeparator, COL_TOOLBAR_SEP),
        (cid::CEF_ColorTextfieldBackground, COL_CAPSULE_BG),
        (cid::CEF_ColorTextfieldForeground, COL_TEXT_BRIGHT),
        (cid::CEF_ColorTextfieldForegroundPlaceholder, COL_TEXT_MUTED),
        (
            cid::CEF_ColorTextfieldSelectionBackground,
            COL_ICON_PRESS_BG,
        ),
        (cid::CEF_ColorTextfieldSelectionForeground, 0xFFFF_FFFF),
        (cid::CEF_ColorTextfieldOutline, 0x0000_0000),
        (cid::CEF_ColorTextfieldOutlineDisabled, 0x0000_0000),
        (cid::CEF_ColorTextfieldOutlineInvalid, 0x0000_0000),
        (cid::CEF_ColorTooltipBackground, COL_TAB_ACTIVE_BG),
        (cid::CEF_ColorTooltipForeground, COL_TEXT_BRIGHT),
    ];
    for (id, argb) in pairs {
        win.set_theme_color(*id as c_int, *argb);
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
        let init_data = ShellMutableData {
            active_tab_id: initial_tab_id,
            ..Default::default()
        };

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
        for slot in &mut guard.tabs {
            slot.browser_view = None;
            slot.favicon = None;
        }
        guard.widgets = ShellUiWidgets::default();
    }

    pub fn close_shell_window(&self) {
        let win_opt = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.widgets.popup_kind = None;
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

    pub fn dismiss_popup_menu(&self) {
        let (flyout_opt, ws_opt, win_opt) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.widgets.popup_kind.is_none() {
                return;
            }
            guard.widgets.popup_kind = None;
            (
                guard.widgets.flyout_border_panel.clone(),
                guard.widgets.workspace_row_panel.clone(),
                guard.widgets.window.clone(),
            )
        };
        if let Some(flyout) = flyout_opt {
            flyout.panel.set_visible(0);
        }
        if let Some(ws) = ws_opt {
            ws.panel.layout();
        }
        if let Some(win) = win_opt {
            win.layout();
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

    fn tab_id_at_slot(&self, slot_index: usize) -> Option<u64> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.tabs.get(slot_index).map(|t| t.tab_id)
    }

    pub fn can_active_tab_go_back(&self) -> bool {
        if let Some(b) = self.active_browser() {
            if b.can_go_back() != 0 {
                return true;
            }
        }
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .tabs
            .iter()
            .find(|t| t.tab_id == guard.active_tab_id)
            .map(|t| t.can_go_back)
            .unwrap_or(false)
    }

    #[doc(hidden)]
    pub fn is_popup_menu_open(&self) -> bool {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.widgets.popup_kind.is_some()
    }

    #[doc(hidden)]
    pub fn simulate_tab_strip_child_click(&self, slot_idx: c_int) -> bool {
        if slot_idx < 0 {
            return false;
        }
        let (win, target_btn) = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(w) = guard.widgets.window.clone() else {
                return false;
            };
            let Some(island) = guard.widgets.tab_islands.get(slot_idx as usize) else {
                return false;
            };
            (w, island.select_btn.clone())
        };
        let bounds = target_btn.bounds_in_screen();
        if bounds.width <= 0 || bounds.height <= 0 {
            return false;
        }
        let cx = bounds.x + bounds.width / 2;
        let cy = bounds.y + bounds.height / 2;
        win.send_mouse_move(cx, cy);
        win.send_mouse_events(MouseButtonType::LEFT, 1, 1);
        true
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
            guard
                .tabs
                .iter()
                .find(|t| t.tab_id == guard.active_tab_id)
                .and_then(|t| t.browser_view.clone())
        }?;
        bv.browser()
    }

    pub fn bind_browser_id(&self, tab_id: u64, browser_id: i32) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = guard.tabs.iter_mut().find(|t| t.tab_id == tab_id) {
            slot.browser_id = Some(browser_id);
        }
    }

    pub fn intercept_alloy_tab_do_close(self: &Arc<Self>, closing_browser_id: i32) -> bool {
        let target_tab_opt = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.window_closing || guard.tabs.len() <= 1 {
                return false;
            }
            guard
                .tabs
                .iter()
                .find(|t| !t.is_chrome_style && t.browser_id == Some(closing_browser_id))
                .map(|t| t.tab_id)
        };
        if let Some(tid) = target_tab_opt {
            post_shell_action(self, ShellUiAction::CloseTabId(tid));
            true
        } else {
            false
        }
    }

    fn spawn_and_attach_tab_browser_view(
        &self,
        tab_id: u64,
        initial_url: &str,
        use_chrome_style: bool,
        visible: bool,
    ) -> Option<BrowserView> {
        let (deck_opt, deck_layout_opt, win_opt) = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.window_closing {
                return None;
            }
            (
                guard.widgets.content_deck_panel.clone(),
                guard.widgets.content_deck_layout.clone(),
                guard.widgets.window.clone(),
            )
        };
        let deck = deck_opt?;

        let mut req_ctx = self
            .engine
            .get_or_create_request_context(self.profile_id, self.is_private);
        let mut client = BanyuxClient::new(
            self.engine.clone(),
            self.window_id,
            tab_id,
            self.profile_id,
            self.is_private,
        );
        let browser_settings = BrowserSettings::default();
        let url_cef = CefString::from(initial_url);

        let bv = if use_chrome_style {
            let mut bv_del = BanyuxShellChromeBvDelegate::new();
            browser_view_create(
                Some(&mut client),
                Some(&url_cef),
                Some(&browser_settings),
                None,
                req_ctx.as_mut(),
                Some(&mut bv_del),
            )?
        } else {
            let mut bv_del = BanyuxShellAlloyBvDelegate::new();
            browser_view_create(
                Some(&mut client),
                Some(&url_cef),
                Some(&browser_settings),
                None,
                req_ctx.as_mut(),
                Some(&mut bv_del),
            )?
        };

        bv.set_prefer_accelerators(1);
        bv.set_visible(i32::from(visible));
        let mut bv_view = View::from(&bv);
        deck.panel.add_child_view(Some(&mut bv_view));
        if let Some(dl) = &deck_layout_opt {
            dl.set_flex_for_view(Some(&mut bv_view), 1);
        }
        if let Some(win) = &win_opt {
            apply_banyux_views_theme(win);
        }
        Some(bv)
    }

    fn apply_tab_deck_visibility(&self) {
        let (bvs_with_vis, active_bv_opt, deck_opt, ws_opt, win_opt) = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.window_closing {
                return;
            }
            let active_id = guard.active_tab_id;
            let mut pairs = Vec::with_capacity(guard.tabs.len());
            let mut active_bv = None;
            for slot in &guard.tabs {
                if let Some(bv) = &slot.browser_view {
                    let is_act = slot.tab_id == active_id;
                    if is_act {
                        active_bv = Some(bv.clone());
                    }
                    pairs.push((bv.clone(), is_act));
                }
            }
            (
                pairs,
                active_bv,
                guard.widgets.content_deck_panel.clone(),
                guard.widgets.workspace_row_panel.clone(),
                guard.widgets.window.clone(),
            )
        };

        for (bv, is_act) in bvs_with_vis {
            bv.set_visible(i32::from(is_act));
        }
        if let Some(deck) = deck_opt {
            deck.panel.layout();
        }
        if let Some(ws) = ws_opt {
            ws.panel.layout();
        }
        if let Some(win) = win_opt {
            win.layout();
        }
        if let Some(act_bv) = active_bv_opt {
            act_bv.request_focus();
        }
    }

    fn reapply_chrome_surfaces(self: &Arc<Self>) {
        let snap = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.window_closing {
                return;
            }
            (
                guard.widgets.window.clone(),
                guard.widgets.tab_strip_panel.clone(),
                guard.widgets.cmd_panel.clone(),
                guard.widgets.separator_panel.clone(),
                guard.widgets.url_border_panel.clone(),
                guard.widgets.url_inner_panel.clone(),
                guard.widgets.omnibox.clone(),
                [
                    guard.widgets.crest_btn.clone(),
                    guard.widgets.add_tab_btn.clone(),
                    guard.widgets.back_btn.clone(),
                    guard.widgets.fwd_btn.clone(),
                    guard.widgets.reload_btn.clone(),
                    guard.widgets.home_btn.clone(),
                    guard.widgets.star_btn.clone(),
                    guard.widgets.shield_btn.clone(),
                    guard.widgets.ext_btn.clone(),
                    guard.widgets.profile_btn.clone(),
                    guard.widgets.fullscreen_btn.clone(),
                    guard.widgets.menu_btn.clone(),
                ],
            )
        };
        if let Some(win) = snap.0 {
            win.set_background_color(COL_TABBAR_BG);
        }
        if let Some(strip) = snap.1 {
            strip.set_color(COL_TABBAR_BG);
        }
        if let Some(cmd) = snap.2 {
            cmd.set_color(COL_TOOLBAR_BG);
        }
        if let Some(sep) = snap.3 {
            sep.set_color(COL_TOOLBAR_SEP);
        }
        let omni_focused = snap.6.as_ref().map(|o| o.has_focus() != 0).unwrap_or(false);
        if let Some(ub) = snap.4 {
            ub.set_color(if omni_focused {
                COL_CAPSULE_FOCUS
            } else {
                COL_CAPSULE_BORDER
            });
        }
        if let Some(ui) = snap.5 {
            ui.set_color(COL_CAPSULE_BG);
        }
        if let Some(omni) = snap.6 {
            omni.set_background_color(COL_CAPSULE_BG);
            let empty_range = Range { from: 0, to: 0 };
            omni.apply_text_color(COL_TEXT_BRIGHT, Some(&empty_range));
        }
        for btn in snap.7.into_iter().flatten() {
            btn.set_background_color(0x0000_0000);
        }
        self.sync_tab_strip_and_toolbar(false);
    }

    fn allocate_tab_view(
        &self,
        tab_id: u64,
        target_url: &str,
    ) -> (Option<BrowserView>, Option<i32>, bool) {
        let parked_opt = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.widgets.parked_chrome_bv.take()
        };
        if let Some((parked_bv, parked_bid)) = parked_opt {
            let resolved_bid = parked_bid.or_else(|| parked_bv.browser().map(|b| b.identifier()));
            if let Some(bid) = resolved_bid {
                let mut eguard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(binding) = eguard.browsers.get_mut(&bid) {
                    binding.tab_id = tab_id;
                }
            }
            if let Some(mf) = parked_bv.browser().and_then(|b| b.main_frame()) {
                mf.load_url(Some(&CefString::from(target_url)));
            }
            parked_bv.set_visible(1);
            (Some(parked_bv), resolved_bid, true)
        } else {
            let bv_opt = self.spawn_and_attach_tab_browser_view(tab_id, target_url, false, true);
            let bid = bv_opt
                .as_ref()
                .and_then(|bv| bv.browser().map(|b| b.identifier()));
            (bv_opt, bid, false)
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

        let (bv_opt, bid_opt, is_chrome) = self.allocate_tab_view(tab_state.tab_id, &target_url);
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let mut slot = VirtualTabSlot::new(tab_state.tab_id, &target_url, bv_opt, is_chrome);
            if slot.browser_id.is_none() {
                slot.browser_id = bid_opt;
            }
            guard.tabs.push(slot);
            guard.active_tab_id = tab_state.tab_id;
        }
        self.apply_tab_deck_visibility();
        self.sync_tab_strip_and_toolbar(true);
        true
    }

    pub fn switch_to_tab(self: &Arc<Self>, target_tab_id: u64) {
        let changed = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.active_tab_id == target_tab_id
                || !guard.tabs.iter().any(|t| t.tab_id == target_tab_id)
            {
                false
            } else {
                guard.active_tab_id = target_tab_id;
                true
            }
        };
        if !changed {
            return;
        }

        self.engine.core.tabs.focus_window(self.window_id);
        self.apply_tab_deck_visibility();
        self.sync_tab_strip_and_toolbar(true);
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
            CloseWholeWindow,
            DetachSingleTab {
                removed_slot: VirtualTabSlot,
                deck_panel: Option<ThemedPanel>,
            },
        }

        let action = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(pos) = guard.tabs.iter().position(|t| t.tab_id == target_tab_id) else {
                return;
            };
            if guard.tabs.len() <= 1 {
                CloseAction::CloseWholeWindow
            } else {
                let was_active = guard.active_tab_id == target_tab_id;
                let removed_slot = guard.tabs.remove(pos);
                if was_active {
                    let next_idx = pos.min(guard.tabs.len() - 1);
                    guard.active_tab_id = guard.tabs[next_idx].tab_id;
                }
                CloseAction::DetachSingleTab {
                    removed_slot,
                    deck_panel: guard.widgets.content_deck_panel.clone(),
                }
            }
        };

        match action {
            CloseAction::CloseWholeWindow => self.close_shell_window(),
            CloseAction::DetachSingleTab {
                mut removed_slot,
                deck_panel,
            } => {
                let _ = self
                    .engine
                    .core
                    .tabs
                    .close_tab(self.window_id, target_tab_id);

                if removed_slot.is_chrome_style {
                    if let Some(bv) = removed_slot.browser_view.take() {
                        bv.set_visible(0);
                        if let Some(mf) = bv.browser().and_then(|b| b.main_frame()) {
                            mf.load_url(Some(&CefString::from("about:blank")));
                        }
                        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                        guard.widgets.parked_chrome_bv = Some((bv, removed_slot.browser_id));
                    }
                } else if let Some(bv) = removed_slot.browser_view.take() {
                    bv.set_visible(0);
                    if let Some(deck) = deck_panel {
                        let mut v = View::from(&bv);
                        deck.panel.remove_child_view(Some(&mut v));
                    }
                    drop(bv);
                }

                self.apply_tab_deck_visibility();
                self.sync_tab_strip_and_toolbar(true);
            }
        }
    }

    pub fn request_close_active_tab(self: &Arc<Self>) {
        let active_id = self.active_tab_id();
        self.request_close_tab(active_id);
    }

    pub fn on_browser_closed(self: &Arc<Self>, closing_browser_id: i32) {
        let should_schedule_win_close = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            for slot in &mut guard.tabs {
                if slot.browser_id == Some(closing_browser_id) {
                    slot.browser_id = None;
                    slot.browser_view = None;
                }
            }
            if guard
                .widgets
                .parked_chrome_bv
                .as_ref()
                .and_then(|(_, bid)| *bid)
                == Some(closing_browser_id)
            {
                guard.widgets.parked_chrome_bv = None;
            }
            let any_live_tab = guard
                .tabs
                .iter()
                .any(|t| t.browser_id.is_some() || t.browser_view.is_some());
            !guard.window_closing && guard.widgets.window.is_some() && !any_live_tab
        };
        if should_schedule_win_close {
            let mut task = DeferredCloseShellWindowTask::new(self.clone());
            let _ = post_task(ThreadId::UI, Some(&mut task));
        }
    }

    pub fn update_tab_title(self: &Arc<Self>, tab_id: u64, title: &str) {
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(slot) = guard.tabs.iter_mut().find(|t| t.tab_id == tab_id) else {
                return;
            };
            if slot.title == title {
                return;
            }
            slot.title = title.to_string();
        }
        self.sync_tab_strip_and_toolbar(false);
    }

    pub fn update_tab_favicon(self: &Arc<Self>, tab_id: u64, icon_url: &str, image: Image) {
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let Some(slot) = guard.tabs.iter_mut().find(|t| t.tab_id == tab_id) else {
                return;
            };
            if slot.url.starts_with("banyux://") {
                return;
            }
            slot.favicon_url = icon_url.to_string();
            slot.favicon = Some(image);
        }
        self.sync_tab_strip_and_toolbar(false);
    }

    pub fn update_tab_url(self: &Arc<Self>, tab_id: u64, url: &str) {
        let is_active = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let active_id = guard.active_tab_id;
            let Some(slot) = guard.tabs.iter_mut().find(|t| t.tab_id == tab_id) else {
                return;
            };
            if url.starts_with("banyux://")
                || (!slot.url.is_empty()
                    && extract_origin_host(&slot.url) != extract_origin_host(url))
            {
                slot.favicon = None;
                slot.favicon_url.clear();
            }
            slot.url = url.to_string();
            slot.tab_id == active_id
        };
        self.sync_tab_strip_and_toolbar(is_active);
    }

    pub fn update_tab_loading(
        self: &Arc<Self>,
        tab_id: u64,
        is_loading: bool,
        cef_can_back: bool,
        cef_can_fwd: bool,
    ) {
        let is_active = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let active_id = guard.active_tab_id;
            let Some(slot) = guard.tabs.iter_mut().find(|t| t.tab_id == tab_id) else {
                return;
            };
            slot.is_loading = is_loading;
            slot.can_go_back = cef_can_back;
            slot.can_go_forward = cef_can_fwd;
            slot.tab_id == active_id
        };
        if is_active {
            self.sync_toolbar_only(false);
        }
    }

    fn apply_fullscreen_chrome_visibility(&self, fullscreen: bool) {
        self.dismiss_popup_menu();
        let (win_opt, strip_opt, cmd_opt, sep_opt) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.window_closing {
                return;
            }
            guard.fullscreen_active = fullscreen;
            (
                guard.widgets.window.clone(),
                guard.widgets.tab_strip_panel.clone(),
                guard.widgets.cmd_panel.clone(),
                guard.widgets.separator_panel.clone(),
            )
        };
        let vis = i32::from(!fullscreen);
        if let Some(strip) = strip_opt {
            strip.panel.set_visible(vis);
        }
        if let Some(cmd) = cmd_opt {
            cmd.panel.set_visible(vis);
        }
        if let Some(sep) = sep_opt {
            sep.panel.set_visible(vis);
        }
        if let Some(win) = win_opt {
            win.layout();
        }
        self.engine.record_event(&format!(
            "FULLSCREEN_TRANSITION:fullscreen={}",
            i32::from(fullscreen)
        ));
    }

    fn sync_toolbar_only(&self, force_omnibox_url: bool) {
        let is_bookmarked_check_url = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .tabs
                .iter()
                .find(|t| t.tab_id == guard.active_tab_id)
                .map(|t| t.url.clone())
                .unwrap_or_default()
        };
        let is_bookmarked = !self.is_private
            && !is_bookmarked_check_url.is_empty()
            && !is_bookmarked_check_url.starts_with("banyux://")
            && self
                .engine
                .core
                .bookmarks
                .list_all(self.profile_id)
                .map(|list| {
                    list.iter()
                        .any(|b| b.url.as_deref() == Some(is_bookmarked_check_url.as_str()))
                })
                .unwrap_or(false);

        let (active_opt, need_reload_swap, need_star_swap, widgets_snap) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.window_closing {
                return;
            }
            let active = guard
                .tabs
                .iter()
                .find(|t| t.tab_id == guard.active_tab_id)
                .cloned();
            let reload_swap = active
                .as_ref()
                .map(|a| a.is_loading != guard.reload_showing_stop)
                .unwrap_or(false);
            if let Some(a) = &active {
                guard.reload_showing_stop = a.is_loading;
            }
            let star_swap = is_bookmarked != guard.star_showing_filled;
            guard.star_showing_filled = is_bookmarked;
            (
                active,
                reload_swap,
                star_swap,
                (
                    guard.widgets.window.clone(),
                    guard.widgets.back_btn.clone(),
                    guard.widgets.fwd_btn.clone(),
                    guard.widgets.reload_btn.clone(),
                    guard.widgets.omnibox.clone(),
                    guard.widgets.url_border_panel.clone(),
                    guard.widgets.star_btn.clone(),
                    guard.widgets.shield_btn.clone(),
                ),
            )
        };

        let Some(active) = active_opt else {
            return;
        };
        let (
            win_opt,
            back_opt,
            fwd_opt,
            reload_opt,
            omni_opt,
            url_border_opt,
            star_opt,
            shield_opt,
        ) = widgets_snap;

        if let Some(win) = win_opt {
            let suffix = if self.is_private {
                "BANYUX Browser (Private)"
            } else {
                "BANYUX Browser"
            };
            let win_title = if active.title.trim().is_empty() {
                suffix.to_string()
            } else {
                format!("{} - {suffix}", active.title.trim())
            };
            win.set_title(Some(&CefString::from(win_title.as_str())));
        }

        let live_browser = active.browser_view.as_ref().and_then(|bv| bv.browser());
        let can_back = live_browser
            .as_ref()
            .map(|b| b.can_go_back() != 0)
            .unwrap_or(active.can_go_back);
        let can_fwd = live_browser
            .as_ref()
            .map(|b| b.can_go_forward() != 0)
            .unwrap_or(active.can_go_forward);

        if let Some(back) = back_opt {
            back.set_state(if can_back {
                ButtonState::NORMAL
            } else {
                ButtonState::DISABLED
            });
        }
        if let Some(fwd) = fwd_opt {
            fwd.set_state(if can_fwd {
                ButtonState::NORMAL
            } else {
                ButtonState::DISABLED
            });
        }
        if need_reload_swap {
            if let Some(reload) = reload_opt {
                let glyph = if active.is_loading {
                    IconGlyph::Stop
                } else {
                    IconGlyph::Reload
                };
                apply_icon_button_states(
                    &reload,
                    glyph,
                    32,
                    toolbar_icon_palette(COL_ICON_NORMAL, 7.0),
                );
            }
        }
        if let Some(omni) = &omni_opt {
            let focused = omni.has_focus() != 0;
            if let Some(ub) = url_border_opt {
                ub.set_color(if focused {
                    COL_CAPSULE_FOCUS
                } else {
                    COL_CAPSULE_BORDER
                });
            }
            if force_omnibox_url || !focused {
                let shown = display_url_for_omnibox(&active.url);
                let cur = CefString::from(&omni.text()).to_string();
                if cur != shown {
                    omni.set_text(Some(&CefString::from(shown.as_str())));
                    let empty_range = Range { from: 0, to: 0 };
                    omni.apply_text_color(COL_TEXT_BRIGHT, Some(&empty_range));
                }
            }
        }
        if need_star_swap {
            if let Some(star) = star_opt {
                let (glyph, fg) = if is_bookmarked {
                    (IconGlyph::StarFilled, COL_ICON_HOVER_FG)
                } else {
                    (IconGlyph::StarOutline, COL_ICON_MUTED)
                };
                apply_icon_button_states(&star, glyph, 28, toolbar_icon_palette(fg, 6.0));
            }
        }
        if let Some(shield) = shield_opt {
            let blocked = self.engine.core.adblock.blocked_requests_count();
            let tip = if blocked > 0 {
                format!("Perisai Privasi BANYUX Aktif ({blocked} tracker diblokir)")
            } else {
                "Perisai Privasi & Pemblokir Iklan BANYUX Aktif".to_string()
            };
            shield.set_tooltip_text(Some(&CefString::from(tip.as_str())));
        }
    }

    fn build_tab_island(&self, shell_arc: &Arc<Self>, slot_idx: usize) -> Option<TabIslandViews> {
        let row_panel = ThemedPanel::create(COL_TABBAR_BG, 0)?;
        let row_layout = BoxLayoutSettings {
            horizontal: 1,
            between_child_spacing: 3,
            cross_axis_alignment: AxisAlignment::CENTER,
            ..Default::default()
        };
        let _ = row_panel.panel.set_to_box_layout(Some(&row_layout));

        let frame_panel = ThemedPanel::create(COL_TABBAR_BG, 0)?;
        let frame_layout = BoxLayoutSettings {
            horizontal: 0,
            inside_border_insets: Insets {
                top: 1,
                left: 1,
                bottom: 1,
                right: 1,
            },
            cross_axis_alignment: AxisAlignment::STRETCH,
            ..Default::default()
        };
        let _ = frame_panel.panel.set_to_box_layout(Some(&frame_layout));

        let card_panel = ThemedPanel::create(COL_TAB_INACTIVE_BG, 0)?;
        let card_layout = BoxLayoutSettings {
            horizontal: 0,
            between_child_spacing: 0,
            cross_axis_alignment: AxisAlignment::STRETCH,
            ..Default::default()
        };
        let _ = card_panel.panel.set_to_box_layout(Some(&card_layout));

        let accent_bar = ThemedPanel::create(COL_TABBAR_BG, 2)?;
        let mut v_acc = View::from(&accent_bar.panel);
        card_panel.panel.add_child_view(Some(&mut v_acc));

        let body_panel = ThemedPanel::create(COL_TAB_INACTIVE_BG, 0)?;
        let body_layout = BoxLayoutSettings {
            horizontal: 1,
            inside_border_insets: Insets {
                top: 2,
                left: 9,
                bottom: 3,
                right: 6,
            },
            between_child_spacing: 3,
            cross_axis_alignment: AxisAlignment::CENTER,
            minimum_cross_axis_size: 28,
            ..Default::default()
        };
        let _ = body_panel.panel.set_to_box_layout(Some(&body_layout));

        let select_fg = Arc::new(AtomicU32::new(COL_TEXT_MUTED));
        let mut sel_del =
            TabSlotSelectDelegate::new(shell_arc.clone(), slot_idx, select_fg.clone());
        let select_btn =
            label_button_create(Some(&mut sel_del), Some(&CefString::from(" New Tab")))?;
        select_btn.set_horizontal_alignment(HorizontalAlignment::LEFT);
        select_btn.set_font_list(Some(&CefString::from("Sans, 12px")));
        select_btn.set_background_color(0x0000_0000);
        select_btn.set_ink_drop_enabled(0);
        select_btn.set_minimum_size(Some(&Size {
            width: 138,
            height: 24,
        }));
        select_btn.set_maximum_size(Some(&Size {
            width: 210,
            height: 24,
        }));
        if let Some(mut globe_norm) =
            render_icon_image(IconGlyph::TabGlobe, 16, COL_ICON_HOVER_FG, None, 4.0)
        {
            select_btn.set_image(ButtonState::NORMAL, Some(&mut globe_norm));
        }

        let mut cls_del = TabSlotCloseDelegate::new(shell_arc.clone(), slot_idx);
        let close_btn = label_button_create(Some(&mut cls_del), Some(&CefString::from("")))?;
        let cls_sz = Size {
            width: 22,
            height: 22,
        };
        close_btn.set_minimum_size(Some(&cls_sz));
        close_btn.set_maximum_size(Some(&cls_sz));
        close_btn.set_background_color(0x0000_0000);
        close_btn.set_ink_drop_enabled(0);
        close_btn.set_tooltip_text(Some(&CefString::from("Tutup Tab (Ctrl+W)")));
        apply_icon_button_states(
            &close_btn,
            IconGlyph::TabClose,
            22,
            IconButtonPalette {
                normal_fg: COL_ICON_MUTED,
                hover_fg: COL_TEXT_BRIGHT,
                hover_bg: COL_CAPSULE_BORDER,
                press_bg: COL_ICON_PRESS_BG,
                disabled_fg: COL_ICON_DISABLED,
                radius_dip: 5.0,
            },
        );

        let mut v_sel = View::from(&select_btn);
        body_panel.panel.add_child_view(Some(&mut v_sel));
        let mut v_cls = View::from(&close_btn);
        body_panel.panel.add_child_view(Some(&mut v_cls));

        let mut v_body = View::from(&body_panel.panel);
        card_panel.panel.add_child_view(Some(&mut v_body));

        let mut v_card = View::from(&card_panel.panel);
        frame_panel.panel.add_child_view(Some(&mut v_card));

        let divider_bar = ThemedPanel::create_sized(COL_TABBAR_BG, 1, 16)?;
        let mut v_frame = View::from(&frame_panel.panel);
        row_panel.panel.add_child_view(Some(&mut v_frame));
        let mut v_div = View::from(&divider_bar.panel);
        row_panel.panel.add_child_view(Some(&mut v_div));

        Some(TabIslandViews {
            row_panel,
            frame_panel,
            card_panel,
            accent_bar,
            body_panel,
            divider_bar,
            select_btn,
            select_fg,
            close_btn,
        })
    }

    fn sync_tab_strip_and_toolbar(self: &Arc<Self>, force_omnibox_url: bool) {
        let (strip_opt, tabs_snap, active_id, existing_len) = {
            let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.window_closing {
                return;
            }
            (
                guard.widgets.tab_strip_panel.clone(),
                guard.tabs.clone(),
                guard.active_tab_id,
                guard.widgets.tab_islands.len(),
            )
        };

        if let Some(strip) = strip_opt {
            if tabs_snap.len() > existing_len {
                let mut newly_created = Vec::new();
                for slot_idx in existing_len..tabs_snap.len() {
                    if let Some(island) = self.build_tab_island(self, slot_idx) {
                        let mut v_row = View::from(&island.row_panel.panel);
                        strip.panel.add_child_view_at(
                            Some(&mut v_row),
                            TAB_STRIP_LEADING_VIEWS + slot_idx as c_int,
                        );
                        newly_created.push(island);
                    }
                }
                if !newly_created.is_empty() {
                    let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    guard.widgets.tab_islands.extend(newly_created);
                }
            }

            let islands_snap = {
                let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.widgets.tab_islands.clone()
            };

            let active_globe =
                render_icon_image(IconGlyph::TabGlobe, 16, COL_ICON_HOVER_FG, None, 4.0);
            let inactive_globe =
                render_icon_image(IconGlyph::TabGlobe, 16, COL_ICON_MUTED, None, 4.0);

            let tab_count = tabs_snap.len().max(1);
            let dyn_min_w = (640 / tab_count as c_int).clamp(36, 138);
            let dyn_max_w = (960 / tab_count as c_int).clamp(56, 210);

            for (idx, island) in islands_snap.iter().enumerate() {
                if let Some(slot) = tabs_snap.get(idx) {
                    let is_active = slot.tab_id == active_id;
                    let next_is_active = tabs_snap
                        .get(idx + 1)
                        .map(|n| n.tab_id == active_id)
                        .unwrap_or(false);
                    let has_next_tab = idx + 1 < tabs_snap.len();

                    let (frame_border, card_bg, top_line, fg, font) = if is_active {
                        let bg = if self.is_private {
                            COL_TAB_PRIV_ACTIVE_BG
                        } else {
                            COL_TAB_ACTIVE_BG
                        };
                        let line = if self.is_private {
                            COL_TAB_PRIV_LINE
                        } else {
                            COL_TAB_ACCENT_LINE
                        };
                        (
                            COL_TAB_ACTIVE_BORDER,
                            bg,
                            line,
                            COL_TEXT_BRIGHT,
                            "Sans, Bold 12px",
                        )
                    } else {
                        (
                            COL_TABBAR_BG,
                            COL_TAB_INACTIVE_BG,
                            COL_TABBAR_BG,
                            COL_TEXT_MUTED,
                            "Sans, 12px",
                        )
                    };

                    let div_col = if !is_active && has_next_tab && !next_is_active {
                        COL_TAB_DIVIDER
                    } else {
                        COL_TABBAR_BG
                    };

                    let label = compact_tab_label(&slot.title, &slot.url);
                    island.row_panel.set_color(COL_TABBAR_BG);
                    island.frame_panel.set_color(frame_border);
                    island.card_panel.set_color(card_bg);
                    island.accent_bar.set_color(top_line);
                    island.body_panel.set_color(card_bg);
                    island.divider_bar.set_color(div_col);
                    island.select_fg.store(fg, Ordering::Relaxed);
                    island.select_btn.set_minimum_size(Some(&Size {
                        width: dyn_min_w,
                        height: 24,
                    }));
                    island.select_btn.set_maximum_size(Some(&Size {
                        width: dyn_max_w,
                        height: 24,
                    }));

                    island
                        .select_btn
                        .set_text(Some(&CefString::from(label.as_str())));
                    island
                        .select_btn
                        .set_font_list(Some(&CefString::from(font)));
                    island.select_btn.set_enabled_text_colors(fg);
                    island.select_btn.set_background_color(0x0000_0000);
                    island
                        .select_btn
                        .set_tooltip_text(Some(&CefString::from(slot.url.as_str())));

                    if let Some(mut site_fav) = slot.favicon.clone() {
                        island
                            .select_btn
                            .set_image(ButtonState::NORMAL, Some(&mut site_fav));
                    } else if is_active {
                        if let Some(mut g) = active_globe.clone() {
                            island
                                .select_btn
                                .set_image(ButtonState::NORMAL, Some(&mut g));
                        }
                    } else if let Some(mut g) = inactive_globe.clone() {
                        island
                            .select_btn
                            .set_image(ButtonState::NORMAL, Some(&mut g));
                    }

                    island.close_btn.set_background_color(0x0000_0000);
                    island
                        .close_btn
                        .set_visible(i32::from(is_active || tab_count < 9));
                    island.row_panel.panel.set_visible(1);
                } else {
                    island.row_panel.panel.set_visible(0);
                }
            }

            strip.panel.layout();
        }

        self.sync_toolbar_only(force_omnibox_url);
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

    fn toggle_popup_menu(self: &Arc<Self>, kind: ActivePopupKind) {
        let (flyout_opt, app_card_opt, prof_card_opt, ws_opt, win_opt, closing_same) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if guard.window_closing {
                return;
            }
            let same = guard.widgets.popup_kind == Some(kind);
            if same {
                guard.widgets.popup_kind = None;
            } else {
                guard.widgets.popup_kind = Some(kind);
            }
            (
                guard.widgets.flyout_border_panel.clone(),
                guard.widgets.app_menu_card.clone(),
                guard.widgets.profile_menu_card.clone(),
                guard.widgets.workspace_row_panel.clone(),
                guard.widgets.window.clone(),
                same,
            )
        };

        let Some(flyout) = flyout_opt else {
            return;
        };
        if closing_same {
            flyout.panel.set_visible(0);
        } else {
            flyout.panel.set_visible(1);
            match kind {
                ActivePopupKind::AppMenu => {
                    if let Some(prof_card) = prof_card_opt {
                        prof_card.panel.set_visible(0);
                    }
                    if let Some(app_card) = app_card_opt {
                        app_card.panel.set_visible(1);
                        app_card.panel.layout();
                    }
                }
                ActivePopupKind::ProfileMenu => {
                    if let Some(app_card) = app_card_opt {
                        app_card.panel.set_visible(0);
                    }
                    if let Some(prof_card) = prof_card_opt {
                        prof_card.panel.remove_all_child_views();
                        let rows = build_profile_menu_rows(self);
                        populate_flyout_card_rows(self, &prof_card, &rows);
                        prof_card.panel.set_visible(1);
                        prof_card.panel.layout();
                    }
                }
            }
            flyout.panel.layout();
        }
        if let Some(ws) = ws_opt {
            ws.panel.layout();
        }
        if let Some(win) = win_opt {
            win.layout();
        }
        self.engine.record_event("POPUP_MENU_TOGGLED");
    }

    pub fn execute_shell_command(self: &Arc<Self>, cmd: c_int) {
        if !matches!(cmd, CMD_TOGGLE_APP_MENU | CMD_TOGGLE_PROFILE_MENU) {
            self.dismiss_popup_menu();
        }

        match cmd {
            CMD_TOGGLE_APP_MENU => self.toggle_popup_menu(ActivePopupKind::AppMenu),
            CMD_TOGGLE_PROFILE_MENU => self.toggle_popup_menu(ActivePopupKind::ProfileMenu),
            CMD_DISMISS_POPUP => self.dismiss_popup_menu(),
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
                        let (bv_opt, bid_opt, is_chrome) =
                            self.allocate_tab_view(restored.tab_id, &restored.url);
                        {
                            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                            let mut slot = VirtualTabSlot::new(
                                restored.tab_id,
                                &restored.url,
                                bv_opt,
                                is_chrome,
                            );
                            if slot.browser_id.is_none() {
                                slot.browser_id = bid_opt;
                            }
                            guard.tabs.push(slot);
                            guard.active_tab_id = restored.tab_id;
                        }
                        self.apply_tab_deck_visibility();
                        self.sync_tab_strip_and_toolbar(true);
                    }
                }
            }
            CMD_NEXT_TAB => self.cycle_tab(1),
            CMD_PREV_TAB => self.cycle_tab(-1),
            CMD_FOCUS_OMNIBOX => {
                let (omni_opt, ub_opt) = {
                    let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    (
                        guard.widgets.omnibox.clone(),
                        guard.widgets.url_border_panel.clone(),
                    )
                };
                if let Some(ub) = ub_opt {
                    ub.set_color(COL_CAPSULE_FOCUS);
                }
                if let Some(omni) = omni_opt {
                    omni.request_focus();
                    omni.select_all(0);
                }
            }
            CMD_BACK => {
                if let Some(b) = self.active_browser() {
                    if b.can_go_back() != 0 {
                        b.go_back();
                    }
                }
            }
            CMD_FORWARD => {
                if let Some(b) = self.active_browser() {
                    if b.can_go_forward() != 0 {
                        b.go_forward();
                    }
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
                    self.sync_toolbar_only(false);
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
            CMD_OPEN_GOOGLE_LOGIN => {
                let _ = self.open_new_tab(Some("https://accounts.google.com/"));
            }
            CMD_OPEN_BOOKMARKS => self.open_or_focus_internal_page("banyux://bookmarks"),
            CMD_OPEN_HISTORY => self.open_or_focus_internal_page("banyux://history"),
            CMD_OPEN_DOWNLOADS => self.open_or_focus_internal_page("banyux://downloads"),
            CMD_OPEN_EXTENSIONS_BANYUX => self.open_or_focus_internal_page("banyux://extensions"),
            CMD_OPEN_EXTENSIONS_CHROME => self.open_or_focus_internal_page("chrome://extensions"),
            CMD_OPEN_PRIVACY => self.open_or_focus_internal_page("banyux://privacy"),
            CMD_OPEN_PROFILES => self.open_or_focus_internal_page("banyux://profiles"),
            CMD_OPEN_DIAGNOSTICS => self.open_or_focus_internal_page("banyux://diagnostics"),
            CMD_OPEN_ABOUT => self.open_or_focus_internal_page("banyux://about"),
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
            CMD_TOGGLE_FULLSCREEN => {
                let (win_opt, cur_tracked) = {
                    let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    (guard.widgets.window.clone(), guard.fullscreen_active)
                };
                if let Some(win) = win_opt {
                    let currently_fs = cur_tracked || (win.is_fullscreen() != 0);
                    let next_fs = !currently_fs;
                    win.set_fullscreen(i32::from(next_fs));
                    self.apply_fullscreen_chrome_visibility(next_fs);
                }
            }
            _ => {}
        }
    }
}

fn extract_origin_host(url: &str) -> &str {
    let Some((_, after)) = url.split_once("://") else {
        return "";
    };
    after.split(['/', '?', '#']).next().unwrap_or("")
}

#[derive(Clone)]
enum PopupRowSpec {
    Header {
        glyph: IconGlyph,
        icon_fg: u32,
        title: String,
    },
    Item {
        glyph: IconGlyph,
        icon_fg: u32,
        label: String,
        shortcut: String,
        action: ShellUiAction,
        enabled: bool,
    },
    Separator,
}

fn build_app_menu_rows(can_reopen_tab: bool) -> Vec<PopupRowSpec> {
    let item =
        |glyph: IconGlyph, icon_fg: u32, label: &str, shortcut: &str, cmd: c_int, enabled: bool| {
            PopupRowSpec::Item {
                glyph,
                icon_fg,
                label: label.to_string(),
                shortcut: shortcut.to_string(),
                action: ShellUiAction::ExecuteCommand(cmd),
                enabled,
            }
        };

    vec![
        item(
            IconGlyph::Plus,
            COL_ICON_HOVER_FG,
            "Tab Baru",
            "Ctrl+T",
            CMD_NEW_TAB,
            true,
        ),
        item(
            IconGlyph::NewWindow,
            COL_ICON_NORMAL,
            "Jendela Baru",
            "Ctrl+N",
            CMD_NEW_WINDOW,
            true,
        ),
        item(
            IconGlyph::PrivateMask,
            COL_TAB_PRIV_LINE,
            "Jendela Privat Baru",
            "Ctrl+Shift+N",
            CMD_NEW_PRIVATE_WINDOW,
            true,
        ),
        item(
            IconGlyph::ReopenTab,
            COL_ICON_NORMAL,
            "Buka Kembali Tab",
            "Ctrl+Shift+T",
            CMD_REOPEN_TAB,
            can_reopen_tab,
        ),
        PopupRowSpec::Separator,
        item(
            IconGlyph::StarOutline,
            COL_ICON_HOVER_FG,
            "Bookmark",
            "Ctrl+Shift+O",
            CMD_OPEN_BOOKMARKS,
            true,
        ),
        item(
            IconGlyph::HistoryClock,
            COL_ICON_NORMAL,
            "Riwayat (History)",
            "Ctrl+H",
            CMD_OPEN_HISTORY,
            true,
        ),
        item(
            IconGlyph::DownloadArrow,
            COL_ICON_NORMAL,
            "Unduhan (Downloads)",
            "Ctrl+J",
            CMD_OPEN_DOWNLOADS,
            true,
        ),
        item(
            IconGlyph::ExtensionPuzzle,
            COL_ICON_HOVER_FG,
            "Ekstensi BANYUX",
            "",
            CMD_OPEN_EXTENSIONS_BANYUX,
            true,
        ),
        item(
            IconGlyph::ExtensionPuzzle,
            COL_ICON_MUTED,
            "Ekstensi Chromium",
            "",
            CMD_OPEN_EXTENSIONS_CHROME,
            true,
        ),
        item(
            IconGlyph::Shield,
            COL_ICON_HOVER_FG,
            "Privasi & Perisai Iklan",
            "",
            CMD_OPEN_PRIVACY,
            true,
        ),
        item(
            IconGlyph::UserProfile,
            COL_ICON_HOVER_FG,
            "Profil & Akun Google",
            "",
            CMD_OPEN_PROFILES,
            true,
        ),
        item(
            IconGlyph::DiagnosticsPulse,
            COL_ICON_NORMAL,
            "Diagnostik RAM & Sandbox",
            "",
            CMD_OPEN_DIAGNOSTICS,
            true,
        ),
        item(
            IconGlyph::SettingsSliders,
            COL_ICON_NORMAL,
            "Pengaturan (Settings)",
            "",
            CMD_OPEN_SETTINGS,
            true,
        ),
        PopupRowSpec::Separator,
        item(
            IconGlyph::Fullscreen,
            COL_ICON_NORMAL,
            "Layar Penuh (Fullscreen)",
            "F11",
            CMD_TOGGLE_FULLSCREEN,
            true,
        ),
        item(
            IconGlyph::ZoomIn,
            COL_ICON_NORMAL,
            "Perbesar Tampilan (+)",
            "Ctrl++",
            CMD_ZOOM_IN,
            true,
        ),
        item(
            IconGlyph::ZoomOut,
            COL_ICON_NORMAL,
            "Perkecil Tampilan (-)",
            "Ctrl+-",
            CMD_ZOOM_OUT,
            true,
        ),
        item(
            IconGlyph::Reload,
            COL_ICON_MUTED,
            "Ukuran Normal (100%)",
            "Ctrl+0",
            CMD_ZOOM_RESET,
            true,
        ),
        item(
            IconGlyph::Printer,
            COL_ICON_NORMAL,
            "Cetak Halaman...",
            "Ctrl+P",
            CMD_PRINT,
            true,
        ),
        item(
            IconGlyph::CodeBrackets,
            COL_ICON_NORMAL,
            "Developer Tools (Inspect)",
            "F12",
            CMD_DEVTOOLS,
            true,
        ),
        PopupRowSpec::Separator,
        item(
            IconGlyph::InfoCircle,
            COL_ICON_HOVER_FG,
            "Tentang BANYUX Browser",
            "",
            CMD_OPEN_ABOUT,
            true,
        ),
    ]
}

fn build_profile_menu_rows(shell: &BanyuxShellController) -> Vec<PopupRowSpec> {
    let profiles = shell
        .engine
        .core
        .profiles
        .list_profiles()
        .unwrap_or_default();
    let active_name = profiles
        .iter()
        .find(|p| p.id == shell.profile_id)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "Default".to_string());

    let header_title = if shell.is_private {
        format!("Sesi Privat ({active_name})")
    } else {
        format!("Profil Aktif: {active_name}")
    };

    let mut rows = vec![
        PopupRowSpec::Header {
            glyph: IconGlyph::UserProfile,
            icon_fg: COL_ICON_HOVER_FG,
            title: header_title,
        },
        PopupRowSpec::Item {
            glyph: IconGlyph::LoginKey,
            icon_fg: COL_ICON_HOVER_FG,
            label: "Login Akun Google".to_string(),
            shortcut: "YouTube/Gmail".to_string(),
            action: ShellUiAction::ExecuteCommand(CMD_OPEN_GOOGLE_LOGIN),
            enabled: true,
        },
        PopupRowSpec::Separator,
    ];

    for prof in profiles.into_iter().take(7) {
        let is_cur = prof.id == shell.profile_id && !shell.is_private;
        rows.push(PopupRowSpec::Item {
            glyph: IconGlyph::UserProfile,
            icon_fg: if is_cur {
                COL_ICON_HOVER_FG
            } else {
                COL_ICON_NORMAL
            },
            label: format!("Jendela: {}", prof.name),
            shortcut: if is_cur {
                "Aktif".to_string()
            } else {
                prof.slug
            },
            action: ShellUiAction::LaunchProfileWindow(prof.id),
            enabled: true,
        });
    }

    rows.push(PopupRowSpec::Separator);
    rows.push(PopupRowSpec::Item {
        glyph: IconGlyph::Plus,
        icon_fg: COL_ICON_HOVER_FG,
        label: "Tambah & Kelola Profil...".to_string(),
        shortcut: String::new(),
        action: ShellUiAction::ExecuteCommand(CMD_OPEN_PROFILES),
        enabled: true,
    });
    rows
}

fn populate_flyout_card_rows(
    shell: &Arc<BanyuxShellController>,
    inner_card: &ThemedPanel,
    rows: &[PopupRowSpec],
) {
    for row_spec in rows {
        match row_spec {
            PopupRowSpec::Separator => {
                if let Some(sep_wrap) = ThemedPanel::create(COL_POPUP_BG, 0) {
                    let sep_box = BoxLayoutSettings {
                        horizontal: 0,
                        inside_border_insets: Insets {
                            top: 3,
                            left: 6,
                            bottom: 3,
                            right: 6,
                        },
                        cross_axis_alignment: AxisAlignment::STRETCH,
                        ..Default::default()
                    };
                    let _ = sep_wrap.panel.set_to_box_layout(Some(&sep_box));
                    if let Some(line) = ThemedPanel::create(COL_TOOLBAR_SEP, 1) {
                        let mut lv = View::from(&line.panel);
                        sep_wrap.panel.add_child_view(Some(&mut lv));
                    }
                    let mut sv = View::from(&sep_wrap.panel);
                    inner_card.panel.add_child_view(Some(&mut sv));
                }
            }
            PopupRowSpec::Header {
                glyph,
                icon_fg,
                title,
            } => {
                if let Some(hdr_panel) = ThemedPanel::create(COL_POPUP_HEADER_BG, 0) {
                    let hdr_box = BoxLayoutSettings {
                        horizontal: 1,
                        inside_border_insets: Insets {
                            top: 4,
                            left: 8,
                            bottom: 4,
                            right: 8,
                        },
                        cross_axis_alignment: AxisAlignment::CENTER,
                        minimum_cross_axis_size: 32,
                        ..Default::default()
                    };
                    let _ = hdr_panel.panel.set_to_box_layout(Some(&hdr_box));
                    let text = format!("  {title}");
                    let mut hdr_del = PopupRowButtonDelegate::new(
                        shell.clone(),
                        ShellUiAction::ExecuteCommand(CMD_OPEN_PROFILES),
                        COL_ICON_HOVER_FG,
                    );
                    if let Some(lbl) = label_button_create(
                        Some(&mut hdr_del),
                        Some(&CefString::from(text.as_str())),
                    ) {
                        lbl.set_horizontal_alignment(HorizontalAlignment::LEFT);
                        lbl.set_font_list(Some(&CefString::from("Sans, Bold 12px")));
                        lbl.set_enabled_text_colors(COL_ICON_HOVER_FG);
                        lbl.set_background_color(0x0000_0000);
                        lbl.set_ink_drop_enabled(0);
                        if let Some(mut ic) = render_icon_image(*glyph, 18, *icon_fg, None, 4.0) {
                            lbl.set_image(ButtonState::NORMAL, Some(&mut ic));
                        }
                        let mut v = View::from(&lbl);
                        hdr_panel.panel.add_child_view(Some(&mut v));
                    }
                    let mut hv = View::from(&hdr_panel.panel);
                    inner_card.panel.add_child_view(Some(&mut hv));
                }
            }
            PopupRowSpec::Item {
                glyph,
                icon_fg,
                label,
                shortcut,
                action,
                enabled,
            } => {
                if let Some(row_panel) = ThemedPanel::create(COL_POPUP_BG, 0) {
                    let row_box_settings = BoxLayoutSettings {
                        horizontal: 1,
                        inside_border_insets: Insets {
                            top: 0,
                            left: 4,
                            bottom: 0,
                            right: 6,
                        },
                        between_child_spacing: 4,
                        cross_axis_alignment: AxisAlignment::CENTER,
                        minimum_cross_axis_size: 29,
                        ..Default::default()
                    };
                    let row_box = row_panel.panel.set_to_box_layout(Some(&row_box_settings));

                    let fg = if *enabled {
                        COL_TEXT_BRIGHT
                    } else {
                        COL_ICON_DISABLED
                    };
                    let mut main_del =
                        PopupRowButtonDelegate::new(shell.clone(), action.clone(), fg);
                    let display_text = format!("  {label}");
                    if let Some(btn) = label_button_create(
                        Some(&mut main_del),
                        Some(&CefString::from(display_text.as_str())),
                    ) {
                        btn.set_horizontal_alignment(HorizontalAlignment::LEFT);
                        btn.set_font_list(Some(&CefString::from("Sans, 12px")));
                        btn.set_enabled_text_colors(fg);
                        btn.set_background_color(0x0000_0000);
                        btn.set_ink_drop_enabled(0);
                        btn.set_minimum_size(Some(&Size {
                            width: 170,
                            height: 28,
                        }));
                        let ic_color = if *enabled {
                            *icon_fg
                        } else {
                            COL_ICON_DISABLED
                        };
                        if let Some(mut ic) = render_icon_image(*glyph, 18, ic_color, None, 4.0) {
                            btn.set_image(ButtonState::NORMAL, Some(&mut ic));
                        }
                        if !*enabled {
                            btn.set_state(ButtonState::DISABLED);
                        }
                        let mut bv = View::from(&btn);
                        row_panel.panel.add_child_view(Some(&mut bv));
                        if let Some(rb) = &row_box {
                            rb.set_flex_for_view(Some(&mut bv), 1);
                        }
                    }

                    if !shortcut.is_empty() {
                        let mut sc_del = PopupRowButtonDelegate::new(
                            shell.clone(),
                            action.clone(),
                            COL_TEXT_MUTED,
                        );
                        if let Some(sc_btn) = label_button_create(
                            Some(&mut sc_del),
                            Some(&CefString::from(shortcut.as_str())),
                        ) {
                            sc_btn.set_horizontal_alignment(HorizontalAlignment::RIGHT);
                            sc_btn.set_font_list(Some(&CefString::from("Sans, 11px")));
                            sc_btn.set_enabled_text_colors(COL_TEXT_MUTED);
                            sc_btn.set_background_color(0x0000_0000);
                            sc_btn.set_ink_drop_enabled(0);
                            sc_btn.set_minimum_size(Some(&Size {
                                width: 64,
                                height: 28,
                            }));
                            if !*enabled {
                                sc_btn.set_state(ButtonState::DISABLED);
                            }
                            let mut sv = View::from(&sc_btn);
                            row_panel.panel.add_child_view(Some(&mut sv));
                        }
                    }

                    let mut rv = View::from(&row_panel.panel);
                    inner_card.panel.add_child_view(Some(&mut rv));
                }
            }
        }
    }
}

wrap_button_delegate! {
    struct PopupRowButtonDelegate {
        shell: Arc<BanyuxShellController>,
        action: ShellUiAction,
        fg_argb: u32,
    }

    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(v) = view {
                v.set_background_color(0x0000_0000);
                if let Some(lb) = v.as_button().and_then(|b| b.as_label_button()) {
                    lb.set_enabled_text_colors(self.fg_argb);
                }
            }
        }
    }

    impl ButtonDelegate {
        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            post_shell_action(&self.shell, self.action.clone());
        }
    }
}

wrap_button_delegate! {
    struct CommandButtonDelegate {
        shell: Arc<BanyuxShellController>,
        command_id: c_int,
    }

    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(v) = view {
                v.set_background_color(0x0000_0000);
            }
        }
    }

    impl ButtonDelegate {
        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            post_shell_action(&self.shell, ShellUiAction::ExecuteCommand(self.command_id));
        }
    }
}

wrap_button_delegate! {
    struct TabSlotSelectDelegate {
        shell: Arc<BanyuxShellController>,
        slot_index: usize,
        fg_argb: Arc<AtomicU32>,
    }

    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(v) = view {
                v.set_background_color(0x0000_0000);
                if let Some(lb) = v.as_button().and_then(|b| b.as_label_button()) {
                    lb.set_enabled_text_colors(self.fg_argb.load(Ordering::Relaxed));
                }
            }
        }
    }

    impl ButtonDelegate {
        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            post_shell_action(&self.shell, ShellUiAction::SelectSlot(self.slot_index));
        }
    }
}

wrap_button_delegate! {
    struct TabSlotCloseDelegate {
        shell: Arc<BanyuxShellController>,
        slot_index: usize,
    }

    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(v) = view {
                v.set_background_color(0x0000_0000);
            }
        }
    }

    impl ButtonDelegate {
        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            post_shell_action(&self.shell, ShellUiAction::CloseSlot(self.slot_index));
        }
    }
}

wrap_textfield_delegate! {
    struct BanyuxOmniboxDelegate {
        shell: Arc<BanyuxShellController>,
    }

    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(v) = view {
                v.set_background_color(COL_CAPSULE_BG);
                if let Some(tf) = v.as_textfield() {
                    let empty_range = Range { from: 0, to: 0 };
                    tf.apply_text_color(COL_TEXT_BRIGHT, Some(&empty_range));
                }
            }
        }

        fn on_focus(&self, _view: Option<&mut View>) {
            self.shell.dismiss_popup_menu();
            let ub = {
                let guard = self.shell.inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.widgets.url_border_panel.clone()
            };
            if let Some(panel) = ub {
                panel.set_color(COL_CAPSULE_FOCUS);
            }
        }

        fn on_blur(&self, _view: Option<&mut View>) {
            let ub = {
                let guard = self.shell.inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.widgets.url_border_panel.clone()
            };
            if let Some(panel) = ub {
                panel.set_color(COL_CAPSULE_BORDER);
            }
        }
    }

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
                post_shell_action(&self.shell, ShellUiAction::NavigateOmnibox(raw));
                return 1;
            }
            0
        }
    }
}

wrap_browser_view_delegate! {
    struct BanyuxShellChromeBvDelegate {}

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

wrap_browser_view_delegate! {
    struct BanyuxShellAlloyBvDelegate {}

    impl ViewDelegate {}

    impl BrowserViewDelegate {
        fn chrome_toolbar_type(&self, _browser_view: Option<&mut BrowserView>) -> ChromeToolbarType {
            ChromeToolbarType::NONE
        }

        fn browser_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::ALLOY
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
    win.set_accelerator(CMD_TOGGLE_FULLSCREEN, 122, 0, 0, 0, 1);
    win.set_accelerator(CMD_DEVTOOLS, 123, 0, 0, 0, 1);
    win.set_accelerator(CMD_RELOAD, 116, 0, 0, 0, 1);

    win.set_accelerator(CMD_DISMISS_POPUP, 27, 0, 0, 0, 0);
    win.set_accelerator(CMD_RELOAD, b'R' as c_int, 0, 1, 0, 1);
    win.set_accelerator(CMD_BOOKMARK_PAGE, b'D' as c_int, 0, 1, 0, 1);
    win.set_accelerator(CMD_OPEN_HISTORY, b'H' as c_int, 0, 1, 0, 1);
    win.set_accelerator(CMD_OPEN_DOWNLOADS, b'J' as c_int, 0, 1, 0, 1);
    win.set_accelerator(CMD_OPEN_BOOKMARKS, b'O' as c_int, 1, 1, 0, 1);
    win.set_accelerator(CMD_PRINT, b'P' as c_int, 0, 1, 0, 1);
    win.set_accelerator(CMD_ZOOM_IN, 187, 0, 1, 0, 1);
    win.set_accelerator(CMD_ZOOM_OUT, 189, 0, 1, 0, 1);
    win.set_accelerator(CMD_ZOOM_RESET, b'0' as c_int, 0, 1, 0, 1);
    win.set_accelerator(CMD_BACK, 37, 0, 0, 1, 1);
    win.set_accelerator(CMD_FORWARD, 39, 0, 0, 1, 1);
    win.set_accelerator(CMD_HOME, 36, 0, 0, 1, 1);
    win.set_accelerator(CMD_TOGGLE_APP_MENU, b'M' as c_int, 0, 0, 1, 1);
    win.set_accelerator(CMD_TOGGLE_PROFILE_MENU, b'P' as c_int, 0, 0, 1, 1);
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

        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(v) = view {
                v.set_background_color(COL_TABBAR_BG);
            }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let Some(win) = window.cloned() else {
                return;
            };

            apply_banyux_views_theme(&win);
            win.theme_changed();

            let title = if self.shell.is_private {
                "BANYUX Browser (Private)"
            } else {
                "BANYUX Browser"
            };
            win.set_title(Some(&CefString::from(title)));
            win.set_background_color(COL_TABBAR_BG);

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

            // Row 1 (Top): BANYUX Crest + Firefox Proton floating active-tab bar
            let tab_strip_opt = ThemedPanel::create(COL_TABBAR_BG, 0);
            let mut crest_btn_opt = None;
            let mut add_tab_btn_opt = None;
            if let Some(strip) = &tab_strip_opt {
                let strip_box = BoxLayoutSettings {
                    horizontal: 1,
                    inside_border_insets: Insets {
                        top: 6,
                        left: 10,
                        bottom: 5,
                        right: 10,
                    },
                    between_child_spacing: 6,
                    cross_axis_alignment: AxisAlignment::CENTER,
                    minimum_cross_axis_size: 44,
                    ..Default::default()
                };
                let _ = strip.panel.set_to_box_layout(Some(&strip_box));

                let crest_fg = if self.shell.is_private {
                    COL_TAB_PRIV_LINE
                } else {
                    COL_ICON_HOVER_FG
                };
                if let Some(c_btn) = create_firefox_icon_button(
                    &self.shell,
                    CMD_HOME,
                    IconGlyph::BanyuxCrest,
                    30,
                    crest_fg,
                    "Beranda BANYUX Browser (Alt+Home)",
                ) {
                    let mut v = View::from(&c_btn);
                    strip.panel.add_child_view(Some(&mut v));
                    crest_btn_opt = Some(c_btn);
                }

                if let Some(crest_sep) = ThemedPanel::create_sized(COL_TAB_DIVIDER, 1, 18) {
                    let mut v_sep = View::from(&crest_sep.panel);
                    strip.panel.add_child_view(Some(&mut v_sep));
                }

                if let Some(add_btn) = create_firefox_icon_button(
                    &self.shell,
                    CMD_NEW_TAB,
                    IconGlyph::Plus,
                    30,
                    COL_ICON_NORMAL,
                    "Tab Baru (Ctrl+T)",
                ) {
                    let mut v = View::from(&add_btn);
                    strip.panel.add_child_view(Some(&mut v));
                    add_tab_btn_opt = Some(add_btn);
                }

                let mut strip_view = View::from(&strip.panel);
                win.add_child_view(Some(&mut strip_view));
            }

            // Row 2: Firefox Navigation, Unified URL Capsule, Extensions, Profile, Fullscreen & Menu
            let cmd_panel_opt = ThemedPanel::create(COL_TOOLBAR_BG, 0);
            let mut back_btn_opt = None;
            let mut fwd_btn_opt = None;
            let mut reload_btn_opt = None;
            let mut home_btn_opt = None;
            let mut url_border_opt = None;
            let mut url_inner_opt = None;
            let mut omnibox_opt = None;
            let mut star_btn_opt = None;
            let mut shield_btn_opt = None;
            let mut ext_btn_opt = None;
            let mut profile_btn_opt = None;
            let mut fullscreen_btn_opt = None;
            let mut menu_btn_opt = None;

            if let Some(cmd_panel) = &cmd_panel_opt {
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
                    minimum_cross_axis_size: 46,
                    ..Default::default()
                };
                let cmd_box = cmd_panel.panel.set_to_box_layout(Some(&cmd_box_settings));

                if let Some(btn) = create_firefox_icon_button(
                    &self.shell,
                    CMD_BACK,
                    IconGlyph::Back,
                    32,
                    COL_ICON_NORMAL,
                    "Kembali (Alt+Left)",
                ) {
                    btn.set_state(ButtonState::DISABLED);
                    let mut v = View::from(&btn);
                    cmd_panel.panel.add_child_view(Some(&mut v));
                    back_btn_opt = Some(btn);
                }

                if let Some(btn) = create_firefox_icon_button(
                    &self.shell,
                    CMD_FORWARD,
                    IconGlyph::Forward,
                    32,
                    COL_ICON_NORMAL,
                    "Maju (Alt+Right)",
                ) {
                    btn.set_state(ButtonState::DISABLED);
                    let mut v = View::from(&btn);
                    cmd_panel.panel.add_child_view(Some(&mut v));
                    fwd_btn_opt = Some(btn);
                }

                if let Some(btn) = create_firefox_icon_button(
                    &self.shell,
                    CMD_RELOAD,
                    IconGlyph::Reload,
                    32,
                    COL_ICON_NORMAL,
                    "Muat Ulang (Ctrl+R)",
                ) {
                    let mut v = View::from(&btn);
                    cmd_panel.panel.add_child_view(Some(&mut v));
                    reload_btn_opt = Some(btn);
                }

                if let Some(btn) = create_firefox_icon_button(
                    &self.shell,
                    CMD_HOME,
                    IconGlyph::Home,
                    32,
                    COL_ICON_NORMAL,
                    "Beranda (Alt+Home)",
                ) {
                    let mut v = View::from(&btn);
                    cmd_panel.panel.add_child_view(Some(&mut v));
                    home_btn_opt = Some(btn);
                }

                if let Some(sp_l) = ThemedPanel::create_sized(COL_TOOLBAR_BG, 6, 1) {
                    let mut v_sp = View::from(&sp_l.panel);
                    cmd_panel.panel.add_child_view(Some(&mut v_sp));
                }

                if let Some(ub_panel) = ThemedPanel::create(COL_CAPSULE_BORDER, 0) {
                    let ub_layout = BoxLayoutSettings {
                        horizontal: 1,
                        inside_border_insets: Insets {
                            top: 1,
                            left: 1,
                            bottom: 1,
                            right: 1,
                        },
                        cross_axis_alignment: AxisAlignment::STRETCH,
                        ..Default::default()
                    };
                    let ub_box = ub_panel.panel.set_to_box_layout(Some(&ub_layout));

                    if let Some(ui_panel) = ThemedPanel::create(COL_CAPSULE_BG, 0) {
                        let ui_layout = BoxLayoutSettings {
                            horizontal: 1,
                            inside_border_insets: Insets {
                                top: 1,
                                left: 6,
                                bottom: 1,
                                right: 6,
                            },
                            between_child_spacing: 6,
                            cross_axis_alignment: AxisAlignment::CENTER,
                            minimum_cross_axis_size: 32,
                            ..Default::default()
                        };
                        let ui_box = ui_panel.panel.set_to_box_layout(Some(&ui_layout));

                        if let Some(shield_btn) = create_firefox_icon_button(
                            &self.shell,
                            CMD_OPEN_PRIVACY,
                            IconGlyph::Shield,
                            28,
                            COL_ICON_HOVER_FG,
                            "Perisai Privasi & Pemblokir Iklan BANYUX",
                        ) {
                            let mut v = View::from(&shield_btn);
                            ui_panel.panel.add_child_view(Some(&mut v));
                            shield_btn_opt = Some(shield_btn);
                        }

                        if let Some(cap_div) = ThemedPanel::create_sized(COL_TAB_DIVIDER, 1, 16) {
                            let mut v_cd = View::from(&cap_div.panel);
                            ui_panel.panel.add_child_view(Some(&mut v_cd));
                        }

                        let mut omni_del = BanyuxOmniboxDelegate::new(self.shell.clone());
                        if let Some(tf) = textfield_create(Some(&mut omni_del)) {
                            let engine_name =
                                self.shell.engine.core.config().default_search_engine;
                            let placeholder = format!(
                                "Search with {} or enter address",
                                engine_name.display_name()
                            );
                            tf.set_background_color(COL_CAPSULE_BG);
                            tf.set_font_list(Some(&CefString::from("Sans, 13px")));
                            tf.set_placeholder_text(Some(&CefString::from(placeholder.as_str())));
                            tf.set_accessible_name(Some(&CefString::from(
                                "BANYUX Address and Search Bar",
                            )));
                            let empty_range = Range { from: 0, to: 0 };
                            tf.apply_text_color(COL_TEXT_BRIGHT, Some(&empty_range));
                            let mut v = View::from(&tf);
                            ui_panel.panel.add_child_view(Some(&mut v));
                            if let Some(uib) = &ui_box {
                                uib.set_flex_for_view(Some(&mut v), 1);
                            }
                            omnibox_opt = Some(tf);
                        }

                        if let Some(star_btn) = create_firefox_icon_button(
                            &self.shell,
                            CMD_BOOKMARK_PAGE,
                            IconGlyph::StarOutline,
                            28,
                            COL_ICON_MUTED,
                            "Simpan Bookmark (Ctrl+D)",
                        ) {
                            let mut v = View::from(&star_btn);
                            ui_panel.panel.add_child_view(Some(&mut v));
                            star_btn_opt = Some(star_btn);
                        }

                        let mut ui_view = View::from(&ui_panel.panel);
                        ub_panel.panel.add_child_view(Some(&mut ui_view));
                        if let Some(ubb) = &ub_box {
                            ubb.set_flex_for_view(Some(&mut ui_view), 1);
                        }
                        url_inner_opt = Some(ui_panel);
                    }

                    let mut ub_view = View::from(&ub_panel.panel);
                    cmd_panel.panel.add_child_view(Some(&mut ub_view));
                    if let Some(cb) = &cmd_box {
                        cb.set_flex_for_view(Some(&mut ub_view), 1);
                    }
                    url_border_opt = Some(ub_panel);
                }

                if let Some(sp_r) = ThemedPanel::create_sized(COL_TOOLBAR_BG, 6, 1) {
                    let mut v_sp = View::from(&sp_r.panel);
                    cmd_panel.panel.add_child_view(Some(&mut v_sp));
                }

                if let Some(e_btn) = create_firefox_icon_button(
                    &self.shell,
                    CMD_OPEN_EXTENSIONS_BANYUX,
                    IconGlyph::ExtensionPuzzle,
                    32,
                    COL_ICON_NORMAL,
                    "Ekstensi Browser",
                ) {
                    let mut v = View::from(&e_btn);
                    cmd_panel.panel.add_child_view(Some(&mut v));
                    ext_btn_opt = Some(e_btn);
                }

                let prof_fg = if self.shell.is_private {
                    COL_TAB_PRIV_LINE
                } else {
                    COL_ICON_NORMAL
                };
                if let Some(p_btn) = create_firefox_icon_button(
                    &self.shell,
                    CMD_TOGGLE_PROFILE_MENU,
                    IconGlyph::UserProfile,
                    32,
                    prof_fg,
                    "Profil Browser & Login Google",
                ) {
                    let mut v = View::from(&p_btn);
                    cmd_panel.panel.add_child_view(Some(&mut v));
                    profile_btn_opt = Some(p_btn);
                }

                if let Some(fs_btn) = create_firefox_icon_button(
                    &self.shell,
                    CMD_TOGGLE_FULLSCREEN,
                    IconGlyph::Fullscreen,
                    32,
                    COL_ICON_NORMAL,
                    "Layar Penuh (F11)",
                ) {
                    let mut v = View::from(&fs_btn);
                    cmd_panel.panel.add_child_view(Some(&mut v));
                    fullscreen_btn_opt = Some(fs_btn);
                }

                if let Some(menu_sep) = ThemedPanel::create_sized(COL_TOOLBAR_SEP, 1, 18) {
                    let mut v_ms = View::from(&menu_sep.panel);
                    cmd_panel.panel.add_child_view(Some(&mut v_ms));
                }

                if let Some(m_btn) = create_firefox_icon_button(
                    &self.shell,
                    CMD_TOGGLE_APP_MENU,
                    IconGlyph::AppMenu,
                    32,
                    COL_ICON_NORMAL,
                    "Menu Aplikasi BANYUX",
                ) {
                    let mut v = View::from(&m_btn);
                    cmd_panel.panel.add_child_view(Some(&mut v));
                    menu_btn_opt = Some(m_btn);
                }

                let mut cmd_view = View::from(&cmd_panel.panel);
                win.add_child_view(Some(&mut cmd_view));
            }

            // Row 3: 1px BANYUX Ocean separator hairline above web content
            let sep_panel_opt = ThemedPanel::create(COL_TOOLBAR_SEP, 1);
            if let Some(sep) = &sep_panel_opt {
                let mut sep_view = View::from(&sep.panel);
                win.add_child_view(Some(&mut sep_view));
            }

            // Row 4: Horizontal Workspace [ Multi-Tab BrowserView Deck (flex=1) | Vector-Icon Flyout Menu ]
            let ws_row_opt = ThemedPanel::create(COL_TABBAR_BG, 0);
            let deck_panel_opt = ThemedPanel::create(COL_TABBAR_BG, 0);
            let mut deck_layout_opt = None;
            let flyout_border_opt = ThemedPanel::create_sized(COL_POPUP_BORDER, 276, 0);
            let app_menu_card_opt = ThemedPanel::create_sized(COL_POPUP_BG, 275, 0);
            let profile_menu_card_opt = ThemedPanel::create_sized(COL_POPUP_BG, 275, 0);

            if let Some(ws) = &ws_row_opt {
                let ws_box_settings = BoxLayoutSettings {
                    horizontal: 1,
                    between_child_spacing: 0,
                    cross_axis_alignment: AxisAlignment::STRETCH,
                    ..Default::default()
                };
                let ws_box = ws.panel.set_to_box_layout(Some(&ws_box_settings));

                if let Some(deck) = &deck_panel_opt {
                    let deck_box = BoxLayoutSettings {
                        horizontal: 0,
                        between_child_spacing: 0,
                        cross_axis_alignment: AxisAlignment::STRETCH,
                        ..Default::default()
                    };
                    deck_layout_opt = deck.panel.set_to_box_layout(Some(&deck_box));
                    let mut dv = View::from(&deck.panel);
                    ws.panel.add_child_view(Some(&mut dv));
                    if let Some(wb) = &ws_box {
                        wb.set_flex_for_view(Some(&mut dv), 1);
                    }
                }

                if let Some(flyout) = &flyout_border_opt {
                    let flyout_box_settings = BoxLayoutSettings {
                        horizontal: 0,
                        inside_border_insets: Insets {
                            top: 0,
                            left: 1,
                            bottom: 0,
                            right: 0,
                        },
                        cross_axis_alignment: AxisAlignment::STRETCH,
                        ..Default::default()
                    };
                    let flyout_box = flyout.panel.set_to_box_layout(Some(&flyout_box_settings));

                    let card_box = BoxLayoutSettings {
                        horizontal: 0,
                        inside_border_insets: Insets {
                            top: 6,
                            left: 6,
                            bottom: 6,
                            right: 6,
                        },
                        between_child_spacing: 1,
                        cross_axis_alignment: AxisAlignment::STRETCH,
                        ..Default::default()
                    };

                    if let Some(app_card) = &app_menu_card_opt {
                        let _ = app_card.panel.set_to_box_layout(Some(&card_box));
                        let app_rows = build_app_menu_rows(!self.shell.is_private);
                        populate_flyout_card_rows(&self.shell, app_card, &app_rows);
                        app_card.panel.set_visible(0);
                        let mut av = View::from(&app_card.panel);
                        flyout.panel.add_child_view(Some(&mut av));
                        if let Some(fb) = &flyout_box {
                            fb.set_flex_for_view(Some(&mut av), 1);
                        }
                    }

                    if let Some(prof_card) = &profile_menu_card_opt {
                        let _ = prof_card.panel.set_to_box_layout(Some(&card_box));
                        let prof_rows = build_profile_menu_rows(&self.shell);
                        populate_flyout_card_rows(&self.shell, prof_card, &prof_rows);
                        prof_card.panel.set_visible(0);
                        let mut pv = View::from(&prof_card.panel);
                        flyout.panel.add_child_view(Some(&mut pv));
                        if let Some(fb) = &flyout_box {
                            fb.set_flex_for_view(Some(&mut pv), 1);
                        }
                    }

                    flyout.panel.set_visible(0);
                    let mut fv = View::from(&flyout.panel);
                    ws.panel.add_child_view(Some(&mut fv));
                }

                let mut wsv = View::from(&ws.panel);
                win.add_child_view(Some(&mut wsv));
                if let Some(rb) = &root_box {
                    rb.set_flex_for_view(Some(&mut wsv), 1);
                }
            }

            {
                let mut guard = self.shell.inner.lock().unwrap_or_else(|e| e.into_inner());
                guard.widgets = ShellUiWidgets {
                    window: Some(win.clone()),
                    workspace_row_panel: ws_row_opt,
                    content_deck_panel: deck_panel_opt,
                    content_deck_layout: deck_layout_opt,
                    flyout_border_panel: flyout_border_opt,
                    app_menu_card: app_menu_card_opt,
                    profile_menu_card: profile_menu_card_opt,
                    parked_chrome_bv: None,
                    popup_kind: None,
                    tab_strip_panel: tab_strip_opt,
                    cmd_panel: cmd_panel_opt,
                    separator_panel: sep_panel_opt,
                    url_border_panel: url_border_opt,
                    url_inner_panel: url_inner_opt,
                    tab_islands: Vec::new(),
                    crest_btn: crest_btn_opt,
                    add_tab_btn: add_tab_btn_opt,
                    back_btn: back_btn_opt,
                    fwd_btn: fwd_btn_opt,
                    reload_btn: reload_btn_opt,
                    home_btn: home_btn_opt,
                    omnibox: omnibox_opt,
                    star_btn: star_btn_opt,
                    shield_btn: shield_btn_opt,
                    ext_btn: ext_btn_opt,
                    profile_btn: profile_btn_opt,
                    fullscreen_btn: fullscreen_btn_opt,
                    menu_btn: menu_btn_opt,
                };
            }

            let init_bv_opt = self.shell.spawn_and_attach_tab_browser_view(
                self.shell.initial_tab_id,
                &self.shell.initial_url,
                true,
                true,
            );
            let init_bid = init_bv_opt
                .as_ref()
                .and_then(|bv| bv.browser().map(|b| b.identifier()));
            {
                let mut guard = self.shell.inner.lock().unwrap_or_else(|e| e.into_inner());
                let mut slot = VirtualTabSlot::new(
                    self.shell.initial_tab_id,
                    &self.shell.initial_url,
                    init_bv_opt,
                    true,
                );
                if slot.browser_id.is_none() {
                    slot.browser_id = init_bid;
                }
                guard.tabs.push(slot);
                guard.active_tab_id = self.shell.initial_tab_id;
            }

            apply_banyux_views_theme(&win);
            self.shell.reapply_chrome_surfaces();
            register_window_accelerators(&win);
            self.shell.sync_tab_strip_and_toolbar(true);

            let r_cap = self.can_resize(None);
            let max_cap = self.can_maximize(None);
            let min_cap = self.can_minimize(None);
            self.shell.engine.record_event(&format!(
                "CUSTOM_SHELL_WINDOW_CAPS:resize={r_cap}:maximize={max_cap}:minimize={min_cap}"
            ));
            self.shell.engine.record_event(&format!(
                "CUSTOM_SHELL_READY:wm_class=org.banyux.Browser:icon={icon_ok}:menu_items={CUSTOM_MENU_TOTAL_ITEMS}"
            ));

            win.show();
        }

        fn on_theme_colors_changed(&self, window: Option<&mut Window>, _chrome_theme: c_int) {
            if let Some(win) = window {
                apply_banyux_views_theme(win);
            }
            self.shell.reapply_chrome_surfaces();
        }

        fn on_window_fullscreen_transition(
            &self,
            window: Option<&mut Window>,
            is_completed: c_int,
        ) {
            if is_completed == 0 {
                return;
            }
            if let Some(w) = window {
                let is_fs = w.is_fullscreen() != 0;
                self.shell.apply_fullscreen_chrome_visibility(is_fs);
            }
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

        fn with_standard_window_buttons(&self, _window: Option<&mut Window>) -> c_int {
            1
        }

        fn can_resize(&self, _window: Option<&mut Window>) -> c_int {
            1
        }

        fn can_maximize(&self, _window: Option<&mut Window>) -> c_int {
            1
        }

        fn can_minimize(&self, _window: Option<&mut Window>) -> c_int {
            1
        }

        fn can_close(&self, _window: Option<&mut Window>) -> c_int {
            let bvs: Vec<BrowserView> = {
                let guard = self.shell.inner.lock().unwrap_or_else(|e| e.into_inner());
                let mut list: Vec<BrowserView> = guard
                    .tabs
                    .iter()
                    .filter(|t| t.browser_id.is_some())
                    .filter_map(|t| t.browser_view.clone())
                    .collect();
                if let Some((parked, Some(_))) = &guard.widgets.parked_chrome_bv {
                    list.push(parked.clone());
                }
                list
            };
            let mut all_ready = true;
            for bv in bvs {
                if let Some(host) = bv.browser().and_then(|b| b.host()) {
                    if host.is_ready_to_be_closed() == 0 && host.try_close_browser() == 0 {
                        all_ready = false;
                    }
                }
            }
            i32::from(all_ready)
        }

        fn on_accelerator(&self, _window: Option<&mut Window>, command_id: c_int) -> c_int {
            post_shell_action(&self.shell, ShellUiAction::ExecuteCommand(command_id));
            1
        }

        fn initial_show_state(&self, _window: Option<&mut Window>) -> ShowState {
            ShowState::MAXIMIZED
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
