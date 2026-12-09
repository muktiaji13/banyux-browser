// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use browser_common::logging::{LogLevel, RotatingLogger};
use browser_common::paths::BrowserPaths;
use browser_core::permissions::{PermissionDecision, PermissionKind};
use browser_core::BrowserCore;
use browser_engine::client_handlers::BanyuxClient;
use browser_engine::runtime::{build_cef_argv_cstrings, locate_cef_runtime_dir};
use browser_engine::scheme_handler::{resolve_effective_frame_origin, BANYUX_SCHEME_OPTIONS};
use browser_engine::window_manager::{
    handle_relaunch_command_line, spawn_chrome_window, EngineContext,
};
use browser_ui::csrf::CapabilityToken;
use browser_ui::router::WebUiRouter;
use cef::*;
use std::cell::RefCell;
use std::ffi::CString;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::raw::c_char;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

fn locate_helper_binary() -> PathBuf {
    let exe = std::env::current_exe().expect("current test exe");
    exe.parent()
        .and_then(|deps| deps.parent())
        .expect("target profile dir")
        .join("banyux-browser-helper")
}

wrap_window_delegate! {
    struct SecondTabWindowDelegate {
        browser_view: RefCell<Option<BrowserView>>,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 800, height: 600 }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn on_window_created(&self, window: Option<&mut Window>) {
            let bv_opt = self.browser_view.borrow().clone();
            if let (Some(win), Some(bv)) = (window, bv_opt) {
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

        fn window_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::CHROME
        }
    }
}

wrap_browser_view_delegate! {
    struct SecondTabBvDelegate {}
    impl ViewDelegate {}
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::CHROME
        }
    }
}

#[derive(Default)]
struct S9State {
    phase: u8,
    second_priv_browser_id: Option<i32>,
    priv_downloads_after_single_tab_close: usize,
    relaunch_isolated_work_window: bool,
    geo_auto_accepted: bool,
    chrome_accent_color: u32,
    can_go_back_from_history: bool,
    initial_default_window_id: u64,
    type_normal_multitab_opened: bool,
    fallback_newtab_requested: bool,
    fetch_probe_sent: bool,
    fetch_wait_ticks: u8,
}

wrap_task! {
    struct S9CloseAllTask {
        engine: Arc<EngineContext>,
    }

    impl Task {
        fn execute(&self) {
            let (browsers, shells) = {
                let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                let b: Vec<Browser> = guard.browsers.values().map(|b| b.browser.clone()).collect();
                let s: Vec<_> = guard.shell_windows.values().cloned().collect();
                (b, s)
            };
            if browsers.is_empty() && shells.is_empty() {
                quit_message_loop();
                return;
            }
            for b in browsers {
                if let Some(host) = b.host() {
                    host.close_browser(1);
                }
            }
            for sh in shells {
                sh.close_shell_window();
            }
            let mut retry = S9CloseAllTask::new(self.engine.clone());
            let _ = post_delayed_task(ThreadId::UI, Some(&mut retry), 80);
        }
    }
}

wrap_task! {
    struct S9TickTask {
        engine: Arc<EngineContext>,
        st: Arc<Mutex<S9State>>,
        base_url: String,
        default_prof_id: i64,
        work_prof_id: i64,
    }

    impl Task {
        fn execute(&self) {
            let events = {
                let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.e2e_events.clone()
            };
            let mut s = self.st.lock().unwrap_or_else(|e| e.into_inner());

            match s.phase {
                0 => {
                    let app_loaded = events.iter().any(|e| {
                        e.starts_with("LOAD_END:priv=false:status=200:") && e.ends_with("/app")
                    });
                    if app_loaded {
                        s.phase = 1;
                        if let Some(ctx) = self
                            .engine
                            .get_or_create_request_context(self.default_prof_id, false)
                        {
                            s.chrome_accent_color = ctx.chrome_color_scheme_color();
                        }
                        // 1) Inject iframe external protocol (Critical #6), geolocation request while
                        // only Notifications=Allow (Critical #5), and symlinked download trigger (Critical #4)
                        let normal_binding = {
                            let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                            guard
                                .browsers
                                .values()
                                .find(|b| !b.is_private && b.profile_id == self.default_prof_id)
                                .cloned()
                        };
                        if let Some(nb) = &normal_binding {
                            s.initial_default_window_id = nb.window_id;
                        }
                        let normal_b = normal_binding.map(|b| b.browser);
                        if let Some(mf) = normal_b.and_then(|b| b.main_frame()) {
                            let js_code = concat!(
                                "(function(){",
                                "  const f=document.createElement('iframe');",
                                "  f.src='mailto:-oProxyCommand=id';",
                                "  document.body.appendChild(f);",
                                "  if(navigator.geolocation){",
                                "    navigator.geolocation.getCurrentPosition(",
                                "      function(){console.log('BANYUX_E2E_EVENT:GEO_GRANTED');},",
                                "      function(){console.log('BANYUX_E2E_EVENT:GEO_NOT_GRANTED');},",
                                "      {timeout:400}",
                                "    );",
                                "  }",
                                "})();"
                            );
                            let js = CefString::from(js_code);
                            mf.execute_java_script(
                                Some(&js),
                                Some(&CefString::from("banyux://s9-step1.js")),
                                1,
                            );
                        }

                        // 2) Test Critical #2: relaunch with `--profile work` (POSIX init_from_argv!)
                        // must spawn a separate `work_prof_id` window instead of hijacking `default_prof_id`!
                        if let Some(cmd) = command_line_create() {
                            let c_args = build_cef_argv_cstrings([
                                "banyux-browser",
                                "--profile",
                                "work",
                                "about:blank",
                            ]);
                            let ptrs: Vec<*const c_char> =
                                c_args.iter().map(|c| c.as_ptr()).collect();
                            cmd.init_from_argv(ptrs.len() as i32, ptrs.as_ptr());
                            handle_relaunch_command_line(&self.engine, &cmd);
                        }
                        s.relaunch_isolated_work_window = self
                            .engine
                            .core
                            .tabs
                            .list_windows()
                            .iter()
                            .any(|w| w.profile_id == self.work_prof_id && !w.is_private);

                        // 3) Test Critical #3: Private Window with 2 tabs belonging to the SAME `window_id`
                        spawn_chrome_window(
                            &self.engine,
                            self.default_prof_id,
                            true,
                            "about:blank",
                        );
                    }
                }
                1 => {
                    // Wait until private window exists, then add an ephemeral download & a 2nd browser tab sharing its `window_id`
                    let priv_binding = {
                        let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                        guard
                            .browsers
                            .values()
                            .find(|b| b.is_private && b.profile_id == self.default_prof_id)
                            .cloned()
                    };
                    if let Some(pb) = priv_binding {
                        s.phase = 2;
                        let real_dl_dir = self.engine.core.paths.default_downloads_dir.clone();
                        let _ = fs::create_dir_all(&real_dl_dir);
                        let _ = self.engine.core.downloads.start_download(
                            self.default_prof_id,
                            true,
                            "https://ephemeral.example/file.txt",
                            "file.txt",
                            &real_dl_dir,
                            42,
                        );

                        // Spawn 2nd tab (`CefBrowser`) bound to the SAME `pb.window_id`
                        let mut req_ctx = self
                            .engine
                            .get_or_create_request_context(self.default_prof_id, true);
                        let mut client = BanyuxClient::new(
                            self.engine.clone(),
                            pb.window_id,
                            pb.tab_id,
                            self.default_prof_id,
                            true,
                        );
                        let mut bvd = SecondTabBvDelegate::new();
                        let bs = BrowserSettings::default();
                        let u = CefString::from("about:blank");
                        let bv = browser_view_create(
                            Some(&mut client),
                            Some(&u),
                            Some(&bs),
                            None,
                            req_ctx.as_mut(),
                            Some(&mut bvd),
                        );
                        let mut wd = SecondTabWindowDelegate::new(RefCell::new(bv));
                        window_create_top_level(Some(&mut wd));
                    }
                }
                2 => {
                    // Find the 2nd private CefBrowser and close ONLY that one tab!
                    let priv_ids: Vec<i32> = {
                        let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                        guard
                            .browsers
                            .iter()
                            .filter(|(_, b)| b.is_private && b.profile_id == self.default_prof_id)
                            .map(|(id, _)| *id)
                            .collect()
                    };
                    if priv_ids.len() >= 2 {
                        let second_id = *priv_ids.iter().max().expect("max id");
                        s.second_priv_browser_id = Some(second_id);
                        s.phase = 3;
                        let b_opt = {
                            let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                            guard.browsers.get(&second_id).map(|b| b.browser.clone())
                        };
                        if let Some(b) = b_opt {
                            if let Some(h) = b.host() {
                                h.close_browser(1);
                            }
                        }
                    }
                }
                3 => {
                    // Once the 2nd private tab has closed, verify 1 private tab remains AND ephemeral download was NOT wiped!
                    let priv_count = {
                        let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                        guard
                            .browsers
                            .values()
                            .filter(|b| b.is_private && b.profile_id == self.default_prof_id)
                            .count()
                    };
                    if priv_count == 1 {
                        s.priv_downloads_after_single_tab_close = self
                            .engine
                            .core
                            .downloads
                            .list_downloads(self.default_prof_id, true)
                            .map(|v| v.len())
                            .unwrap_or(0);
                        s.phase = 4;

                        // 4) Test Critical #1: navigate the main frame that ALREADY loaded `http://127.0.0.1/app`
                        // directly to `banyux://history`!
                        let normal_b = {
                            let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                            guard
                                .browsers
                                .values()
                                .find(|b| !b.is_private && b.profile_id == self.default_prof_id)
                                .map(|b| b.browser.clone())
                        };
                        if let Some(mf) = normal_b.and_then(|b| b.main_frame()) {
                            mf.load_url(Some(&CefString::from("banyux://history")));
                        }
                    }
                }
                4 => {
                    let history_loaded = events.iter().any(|e| {
                        e.starts_with("LOAD_END:priv=false:") && e.contains(":banyux://history")
                    });
                    if history_loaded {
                        s.phase = 5;
                        let init_win_id = s.initial_default_window_id;
                        let normal_b = {
                            let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                            guard
                                .browsers
                                .values()
                                .find(|b| !b.is_private && b.window_id == init_win_id)
                                .map(|b| b.browser.clone())
                        };
                        if let Some(b) = normal_b {
                            let shell_can_back = self
                                .engine
                                .lookup_shell(init_win_id)
                                .map(|sh| sh.can_active_tab_go_back())
                                .unwrap_or(false);
                            s.can_go_back_from_history = (b.can_go_back() != 0) && shell_can_back;
                            if let Some(mf) = b.main_frame() {
                                mf.load_url(Some(&CefString::from(
                                    "banyux://crash?reason=renderer_process_terminated",
                                )));
                            }
                        }
                    }
                }
                5 => {
                    let crash_loaded = events.iter().any(|e| {
                        e.starts_with("LOAD_END:priv=false:") && e.contains(":banyux://crash")
                    });
                    let init_win_id = s.initial_default_window_id;
                    if crash_loaded && !s.fallback_newtab_requested {
                        s.fallback_newtab_requested = true;
                        // Trigger Custom BANYUX Shell New Tab (`CMD_NEW_TAB`, wired to `+ Tab`, `Ctrl+T`, and `⋮ -> Tab Baru`)!
                        if let Some(shell) = self.engine.lookup_shell(init_win_id) {
                            shell.execute_shell_command(browser_engine::custom_shell::CMD_NEW_TAB);
                        }
                    }

                    let tabs_in_init_win = self
                        .engine
                        .lookup_shell(init_win_id)
                        .map(|sh| sh.tab_count())
                        .unwrap_or(0);
                    if tabs_in_init_win >= 2 {
                        s.type_normal_multitab_opened = true;
                    }

                    let newtab_loaded = events.iter().any(|e| {
                        e.starts_with("LOAD_END:priv=false:") && e.contains(":banyux://newtab")
                    });

                    if crash_loaded && newtab_loaded && !s.fetch_probe_sent {
                        s.fetch_probe_sent = true;
                        let candidates: Vec<Browser> = {
                            let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                            guard
                                .browsers
                                .values()
                                .filter(|b| !b.is_private && b.window_id == init_win_id)
                                .map(|b| b.browser.clone())
                                .collect()
                        };
                        let mut newtab_browser = None;
                        for cand in candidates {
                            let u = cand
                                .main_frame()
                                .map(|f| CefString::from(&f.url()).to_string())
                                .unwrap_or_default();
                            if u.starts_with("banyux://newtab") {
                                newtab_browser = Some(cand);
                                break;
                            }
                        }
                        if let Some(mf) = newtab_browser.and_then(|b| b.main_frame()) {
                            let js_fetch = CefString::from(concat!(
                                "(function(){",
                                "  if (typeof window.__banyuxPost !== 'function') {",
                                "    console.log('BANYUX_E2E_EVENT:NEWTAB_FETCH_ERR:missing_banyuxPost');",
                                "    return;",
                                "  }",
                                "  window.__banyuxPost('omnibox/resolve', { input: 'youtube.com' })",
                                "    .then(function(r){ console.log('BANYUX_E2E_EVENT:NEWTAB_FETCH_OK:' + (r && r.target_url ? r.target_url : '')); })",
                                "    .catch(function(e){ console.log('BANYUX_E2E_EVENT:NEWTAB_FETCH_ERR:' + (e && e.message ? e.message : String(e))); });",
                                "})();"
                            ));
                            mf.execute_java_script(
                                Some(&js_fetch),
                                Some(&CefString::from("banyux://s9-fetch-probe.js")),
                                1,
                            );
                        }
                    }

                    let saw_fetch_result = events.iter().any(|e| {
                        e.starts_with("BANYUX_E2E_EVENT:NEWTAB_FETCH_OK:")
                            || e.starts_with("BANYUX_E2E_EVENT:NEWTAB_FETCH_ERR:")
                    });
                    if s.fetch_probe_sent {
                        s.fetch_wait_ticks = s.fetch_wait_ticks.saturating_add(1);
                    }

                    if crash_loaded && (saw_fetch_result || s.fetch_wait_ticks >= 12) {
                        s.geo_auto_accepted = events
                            .iter()
                            .any(|e| e == "BANYUX_E2E_EVENT:GEO_GRANTED");
                        s.phase = 6;
                        // Trigger symlinked download as final check (Critical #4)
                        let normal_b = {
                            let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                            guard
                                .browsers
                                .values()
                                .find(|b| !b.is_private && b.window_id == init_win_id)
                                .map(|b| b.browser.clone())
                        };
                        if let Some(mf) = normal_b.and_then(|b| b.main_frame()) {
                            let dl_url = format!("{}/evil.bin", self.base_url);
                            mf.load_url(Some(&CefString::from(dl_url.as_str())));
                        }
                    }
                }
                6 => {
                    let dl_handled = events.iter().any(|e| e == "DOWNLOAD_BLOCKED_SAFE");
                    if dl_handled {
                        let init_win_id = s.initial_default_window_id;
                        // Open `banyux://diagnostics` (command 27027 = CMD_OPEN_DIAGNOSTICS) and click Tab 1 pill via real mouse event!
                        if let Some(shell) = self.engine.lookup_shell(init_win_id) {
                            shell.execute_shell_command(27027);
                        }
                        s.phase = 7;
                    }
                }
                7 => {
                    let diag_loaded = events.iter().any(|e| {
                        e.starts_with("LOAD_END:priv=false:status=200:banyux://diagnostics")
                    });
                    if diag_loaded {
                        let init_win_id = s.initial_default_window_id;
                        if let Some(shell) = self.engine.lookup_shell(init_win_id) {
                            // Open dedicated `banyux://about` page and toggle both vector-icon flyout menus!
                            shell.execute_shell_command(
                                browser_engine::custom_shell::CMD_OPEN_ABOUT,
                            );
                            shell.execute_shell_command(
                                browser_engine::custom_shell::CMD_TOGGLE_APP_MENU,
                            );
                            shell.execute_shell_command(
                                browser_engine::custom_shell::CMD_TOGGLE_PROFILE_MENU,
                            );
                            shell.execute_shell_command(
                                browser_engine::custom_shell::CMD_TOGGLE_PROFILE_MENU,
                            );
                        }
                        s.phase = 8;
                    }
                }
                8 => {
                    let about_loaded = events.iter().any(|e| {
                        e.starts_with("LOAD_END:priv=false:status=200:banyux://about")
                    });
                    if about_loaded {
                        let init_win_id = s.initial_default_window_id;
                        if let Some(shell) = self.engine.lookup_shell(init_win_id) {
                            // Real X11/Views mouse click on first tab pill button (`child_idx = 0`)
                            // switches back to Tab 0 without killing or reloading other tabs!
                            let _ = shell.simulate_tab_strip_child_click(0);
                            // Also trigger fullscreen toggle (`CMD_TOGGLE_FULLSCREEN = 27045`) on and off!
                            shell.execute_shell_command(27045);
                            shell.execute_shell_command(27045);
                        }
                        s.phase = 9;
                        let mut close_all = S9CloseAllTask::new(self.engine.clone());
                        let _ = post_delayed_task(ThreadId::UI, Some(&mut close_all), 120);
                        return;
                    }
                }
                _ => return,
            }

            drop(s);
            let mut next = S9TickTask::new(
                self.engine.clone(),
                self.st.clone(),
                self.base_url.clone(),
                self.default_prof_id,
                self.work_prof_id,
            );
            let _ = post_delayed_task(ThreadId::UI, Some(&mut next), 75);
        }
    }
}

wrap_browser_process_handler! {
    struct S9Bph {
        engine: Arc<EngineContext>,
        st: Arc<Mutex<S9State>>,
        base_url: String,
        default_prof_id: i64,
        work_prof_id: i64,
    }

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            self.engine.register_global_scheme();
            let app_url = format!("{}/app", self.base_url);
            spawn_chrome_window(&self.engine, self.default_prof_id, false, &app_url);

            let mut tick = S9TickTask::new(
                self.engine.clone(),
                self.st.clone(),
                self.base_url.clone(),
                self.default_prof_id,
                self.work_prof_id,
            );
            let _ = post_delayed_task(ThreadId::UI, Some(&mut tick), 100);

            let mut watchdog = S9CloseAllTask::new(self.engine.clone());
            let _ = post_delayed_task(ThreadId::UI, Some(&mut watchdog), 14_000);
        }

        fn default_client(&self) -> Option<Client> {
            let win_session = self.engine.core.tabs.open_window(
                self.default_prof_id,
                false,
                "banyux://newtab",
            );
            let tab_id = win_session.tabs.first().map(|t| t.tab_id).unwrap_or(1);
            Some(BanyuxClient::new(
                self.engine.clone(),
                win_session.window_id,
                tab_id,
                self.default_prof_id,
                false,
            ))
        }
    }
}

wrap_app! {
    struct S9App {
        engine: Arc<EngineContext>,
        st: Arc<Mutex<S9State>>,
        base_url: String,
        default_prof_id: i64,
        work_prof_id: i64,
    }

    impl App {
        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            if let Some(reg) = registrar {
                let _ = reg.add_custom_scheme(
                    Some(&CefString::from("banyux")),
                    BANYUX_SCHEME_OPTIONS,
                );
            }
        }

        fn on_before_command_line_processing(
            &self,
            process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            let is_browser = process_type.map(|p| p.to_string().is_empty()).unwrap_or(true);
            if is_browser {
                if let Some(cmd) = command_line {
                    cmd.append_switch(Some(&CefString::from("no-first-run")));
                    cmd.append_switch(Some(&CefString::from("no-default-browser-check")));
                    cmd.append_switch_with_value(
                        Some(&CefString::from("password-store")),
                        Some(&CefString::from("basic")),
                    );
                }
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(S9Bph::new(
                self.engine.clone(),
                self.st.clone(),
                self.base_url.clone(),
                self.default_prof_id,
                self.work_prof_id,
            ))
        }
    }
}

fn spawn_s9_http_server() -> (String, Arc<AtomicBool>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind s9 http");
    let port = listener.local_addr().expect("addr").port();
    let _ = listener.set_nonblocking(true);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_w = stop.clone();

    let handle = thread::spawn(move || {
        let app_body = "<!doctype html><html><head><title>S9 App</title></head><body><h1>S9</h1></body></html>";
        let bin_body = b"UNWANTED_SYMLINK_DOWNLOAD_PAYLOAD";
        while !stop_w.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        continue;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.contains("GET /evil.bin") {
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"evil.bin\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            bin_body.len()
                        );
                        let _ = stream.write_all(hdr.as_bytes());
                        let _ = stream.write_all(bin_body);
                    } else {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            app_body.len(),
                            app_body
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    let _ = stream.flush();
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(12));
                }
                Err(_) => break,
            }
        }
    });

    (format!("http://127.0.0.1:{port}"), stop, handle)
}

fn main() {
    // Direct unit checks on `build_cef_argv_cstrings` (normalizing `--profile work` -> `--profile=work`) & `resolve_effective_frame_origin`
    let argv_vec = build_cef_argv_cstrings([
        "banyux-browser",
        "--profile",
        "work",
        "https://mukutist.my.id",
    ]);
    assert_eq!(argv_vec.len(), 3);
    assert_eq!(argv_vec[1].to_str().unwrap_or(""), "--profile=work");
    assert_eq!(argv_vec[2].to_str().unwrap_or(""), "https://mukutist.my.id");

    assert_eq!(
        resolve_effective_frame_origin(true, true, None, Some("http://127.0.0.1/app"), None),
        None
    );
    assert_eq!(
        resolve_effective_frame_origin(
            false,
            false,
            None,
            Some("about:blank"),
            Some("https://evil.example")
        ),
        Some("https://evil.example".to_string())
    );
    assert_eq!(
        resolve_effective_frame_origin(true, false, None, Some("banyux://settings"), None),
        Some("banyux://settings".to_string())
    );

    let helper_bin = locate_helper_binary();
    let cef_dir = locate_cef_runtime_dir(Some(&helper_bin)).expect("cef runtime dir");

    let tmp_root = std::env::temp_dir().join(format!("banyux_s9_live_cef_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp_root);
    fs::create_dir_all(&tmp_root).expect("mkdir tmp");

    let symlink_target_dir = tmp_root.join("real_secret_dir");
    fs::create_dir_all(&symlink_target_dir).expect("mkdir real_secret_dir");
    let symlink_dl_dir = tmp_root.join("symlink_downloads");
    symlink(&symlink_target_dir, &symlink_dl_dir).expect("create symlink downloads dir");

    let paths = BrowserPaths::from_roots(
        &tmp_root.join("cfg"),
        &tmp_root.join("data"),
        &tmp_root.join("cache"),
        &tmp_root.join("SafeDownloads"),
    );

    let (core, default_prof) = BrowserCore::initialize(paths).expect("init core");
    let work_prof = core
        .profiles
        .create_profile("work", "Work")
        .expect("create work profile");

    // Point `downloads_dir` at a symlinked directory to test Critical #4 (`OnBeforeDownload` rejection)
    let mut cfg = core.config();
    cfg.downloads_dir = Some(symlink_dl_dir.to_string_lossy().into_owned());
    core.update_config(cfg).expect("save symlink downloads_dir");

    let (base_url, stop_srv, srv_handle) = spawn_s9_http_server();

    // Grant ONLY `Notifications = Allow` on `base_url` to test Critical #5 (must NOT auto-grant Geolocation!)
    core.permissions
        .set_decision(
            default_prof.id,
            false,
            &base_url,
            &PermissionKind::Notifications,
            PermissionDecision::Allow,
        )
        .expect("grant notifications");

    let tok = CapabilityToken::generate().expect("token");
    let router = WebUiRouter::new(core.clone(), tok);
    let app_logger =
        RotatingLogger::new(core.paths.logs_dir.clone(), "browser.log", LogLevel::Debug)
            .expect("app logger");
    let crash_logger =
        RotatingLogger::new(core.paths.logs_dir.clone(), "crash.log", LogLevel::Info)
            .expect("crash logger");

    let engine = EngineContext::new(
        core.clone(),
        router,
        default_prof.id,
        app_logger,
        crash_logger,
    );
    let st = Arc::new(Mutex::new(S9State::default()));

    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let argv0 = CString::new("banyux-browser-s9").expect("argv0");
    let mut argv_ptrs = [argv0.as_ptr() as *mut c_char];
    let main_args = MainArgs {
        argc: 1,
        argv: argv_ptrs.as_mut_ptr(),
    };
    let locales_dir = cef_dir.join("locales");
    let settings = Settings {
        no_sandbox: 0,
        browser_subprocess_path: CefString::from(helper_bin.to_string_lossy().as_ref()),
        root_cache_path: CefString::from(core.paths.profiles_root_dir.to_string_lossy().as_ref()),
        cache_path: CefString::from(default_prof.directory.as_str()),
        resources_dir_path: CefString::from(cef_dir.to_string_lossy().as_ref()),
        locales_dir_path: CefString::from(locales_dir.to_string_lossy().as_ref()),
        log_severity: LogSeverity::WARNING,
        ..Default::default()
    };

    let mut app = S9App::new(
        engine.clone(),
        st.clone(),
        base_url.clone(),
        default_prof.id,
        work_prof.id,
    );
    let rc = initialize(
        Some(&main_args),
        Some(&settings),
        Some(&mut app),
        std::ptr::null_mut(),
    );
    assert_eq!(rc, 1, "CefInitialize failed");

    let watchdog_engine = engine.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(25));
        let evs = {
            let g = watchdog_engine
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            g.e2e_events.clone()
        };
        eprintln!("S9 HARD WATCHDOG EXPIRED! Events so far: {evs:?}");
        std::process::exit(101);
    });

    run_message_loop();
    engine.release_all_cef_refs();
    drop(app);
    shutdown();

    stop_srv.store(true, Ordering::Relaxed);
    let _ = srv_handle.join();

    let events = {
        let guard = engine.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.e2e_events.clone()
    };
    let final_st = st.lock().unwrap_or_else(|e| e.into_inner());
    let log_txt = fs::read_to_string(core.paths.logs_dir.join("browser.log")).unwrap_or_default();

    println!("S9 EVENTS: {events:?}");
    println!("S9 LOG:\n{log_txt}");

    // Critical #1: Navigating from HTTP page -> `banyux://history` & `banyux://crash` MUST return 200 OK (not 403!)
    assert!(
        events
            .iter()
            .any(|e| e.starts_with("SCHEME_SERVED:priv=false:status=200:banyux://history")),
        "Critical #1 failed: navigating from HTTP page to banyux://history did not serve 200 OK! Events: {events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| e.starts_with("SCHEME_SERVED:priv=false:status=200:banyux://crash")),
        "Critical #1 failed: navigating from HTTP page to banyux://crash did not serve 200 OK! Events: {events:?}"
    );

    // Critical #2: `--profile=work` relaunch isolated into its own work profile window
    assert!(
        final_st.relaunch_isolated_work_window,
        "Critical #2 failed: --profile=work relaunch routed into default profile window instead of opening isolated work window!"
    );

    // Critical #3: Closing 1 tab of a 2-tab Private Window preserved ephemeral downloads until last tab closed
    assert_eq!(
        final_st.priv_downloads_after_single_tab_close, 1,
        "Critical #3 failed: closing 1 tab in a 2-tab Private Window prematurely purged private session!"
    );

    // Critical #4: Symlinked download directory blocked without Chrome fallback
    assert!(
        events.iter().any(|e| e == "DOWNLOAD_BLOCKED_SAFE"),
        "Critical #4 failed: rejected OnBeforeDownload did not cancel safely! Events: {events:?}"
    );
    assert!(
        fs::read_dir(&symlink_target_dir)
            .map(|mut it| it.next().is_none())
            .unwrap_or(true),
        "Critical #4 failed: file was written into symlinked download target!"
    );

    // Critical #5: Notifications=Allow must NOT auto-grant Geolocation
    assert!(
        !final_st.geo_auto_accepted,
        "Critical #5 failed: Notifications=Allow escalated and auto-accepted Geolocation!"
    );

    // Critical #6: Sub-frame `<iframe src="mailto:-oProxyCommand=id">` intercepted & blocked by `on_before_browse`
    assert!(
        log_txt.contains("mailto") || events.iter().any(|e| e.contains("SUBFRAME_NAV_BLOCKED")),
        "Critical #6 failed: sub-frame mailto:-oProxyCommand=id bypassed on_before_browse! Log: {log_txt}"
    );

    // Live UX Fix #1: Real Chromium Blink/V8 `fetch()` from `banyux://newtab` via `window.__banyuxPost('omnibox/resolve', {input:'youtube.com'})`
    // MUST succeed with `https://youtube.com` instead of `TypeError: Failed to fetch`!
    assert!(
        events
            .iter()
            .any(|e| e == "BANYUX_E2E_EVENT:NEWTAB_FETCH_OK:https://youtube.com"),
        "Live UX Fix #1 failed: window.__banyuxPost('omnibox/resolve', {{input:'youtube.com'}}) on banyux://newtab threw Failed to fetch! Events: {events:?}"
    );

    // Live UX Fix #2: Full Chrome `TYPE_NORMAL` window supports Back history (`can_go_back()`) AND native multi-tab `IDC_NEW_TAB` (34014) inside the same window!
    assert!(
        final_st.can_go_back_from_history,
        "Live UX Fix #2a failed: browser.can_go_back() was false after navigating /app -> banyux://history!"
    );
    assert!(
        final_st.type_normal_multitab_opened,
        "Live UX Fix #2b failed: IDC_NEW_TAB (34014) did not open a second managed tab inside the TYPE_NORMAL Chrome window (window was stuck in TYPE_POPUP without tab strip/back button/toolbar)!"
    );

    // Live UX Fix #3: Native Chrome window color scheme uses BANYUX Executive Cobalt Blue (`0xFF2563EB`)
    assert_eq!(
        final_st.chrome_accent_color, 0xFF25_63EB,
        "Live UX Fix #3 failed: native Chrome RequestContext color scheme is 0x{:08X}, expected BANYUX Executive Blue 0xFF2563EB",
        final_st.chrome_accent_color
    );

    // Live UX Fix #4: Custom BANYUX CEF Views Shell (`CefWindow` + Command/Omnibox Deck + Custom 3-Dot `⋮` Menu + Pill Tab Rail + BANYUX Blue Window/App Icons + `org.banyux.Browser` WM_CLASS)
    assert!(
        events.iter().any(|e| {
            e.starts_with("CUSTOM_SHELL_READY:wm_class=org.banyux.Browser:icon=true:menu_items=")
        }),
        "Live UX Fix #4 failed: window did not initialize Custom BANYUX Shell with org.banyux.Browser WM_CLASS, BANYUX PNG icons, and custom 3-dot menu! Events: {events:?}"
    );

    // Live UX Fix #5: Opening Diagnostics tab and clicking live tab strip buttons with real Views mouse events never crashes,
    // and CefWindow explicitly enables resize, maximize, minimize, and F11 fullscreen transitions.
    assert!(
        events
            .iter()
            .any(|e| e.starts_with("LOAD_END:priv=false:status=200:banyux://diagnostics")),
        "Live UX Fix #5a failed: banyux://diagnostics tab did not load cleanly! Events: {events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| e == "CUSTOM_SHELL_WINDOW_CAPS:resize=1:maximize=1:minimize=1"),
        "Live UX Fix #5b failed: CefWindowDelegate did not enable resize=1, maximize=1, minimize=1! Events: {events:?}"
    );
    assert!(
        events.iter().any(|e| e == "FULLSCREEN_TRANSITION:fullscreen=1")
            && events.iter().any(|e| e == "FULLSCREEN_TRANSITION:fullscreen=0"),
        "Live UX Fix #5c failed: F11 fullscreen toggle did not enter and exit fullscreen cleanly! Events: {events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| e.starts_with("LOAD_END:priv=false:status=200:banyux://about")),
        "Live UX Fix #6a failed: banyux://about page did not load cleanly! Events: {events:?}"
    );
    assert!(
        events.iter().any(|e| e == "POPUP_MENU_TOGGLED"),
        "Live UX Fix #6b failed: vector-icon flyout menu did not toggle cleanly! Events: {events:?}"
    );

    core.shutdown();
    let _ = fs::remove_dir_all(&tmp_root);
    println!("stage9_live_cef_regression_tests: ALL PASSED");
}
