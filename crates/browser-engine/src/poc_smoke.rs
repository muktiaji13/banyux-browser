// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::sandbox_audit::{
    inspect_process_tree_sandboxes, read_pid_rss_and_pss_kib, RendererSandboxReport,
};
use cef::*;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const BANYUX_SCHEME_OPTIONS: i32 = (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_STANDARD as i32)
    | (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_SECURE as i32)
    | (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_DISPLAY_ISOLATED as i32)
    | (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_CORS_ENABLED as i32)
    | (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_FETCH_ENABLED as i32);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stage0Report {
    pub chrome_runtime_active: bool,
    pub page_rendered: bool,
    pub js_eval_result: String,
    pub renderer_count: usize,
    pub all_renderers_seccomp_sandboxed: bool,
    pub mv3_content_script_active: bool,
    pub mv3_service_worker_active: bool,
    pub mv3_api_probe_json: String,
    pub total_process_tree_pss_kib: u64,
    pub total_process_tree_rss_kib: u64,
    pub subprocesses: Vec<RendererSandboxReport>,
    pub clean_shutdown: bool,
}

#[derive(Default)]
struct SharedPocState {
    browsers: Vec<Browser>,
    chrome_runtime_active: bool,
    page_rendered: bool,
    probe_sent: bool,
    finished: bool,
    js_eval_result: String,
    mv3_content_script_active: bool,
    mv3_service_worker_active: bool,
    mv3_api_probe_json: String,
    subprocesses: Vec<RendererSandboxReport>,
    main_rss_kib: u64,
    main_pss_kib: u64,
}

#[derive(Deserialize)]
struct JsPocPayload {
    eval: String,
    content: String,
    sw: String,
    apis: String,
}

fn resolve_cef_resources_dir(helper_bin: &Path) -> Option<PathBuf> {
    if let Some(dir) = helper_bin.parent() {
        if dir.join("resources.pak").is_file() && dir.join("locales").is_dir() {
            return Some(dir.to_path_buf());
        }
    }
    if let Ok(cef_env) = std::env::var("CEF_PATH") {
        let base = PathBuf::from(cef_env);
        let versioned = base.join("158.0.7/cef_linux_x86_64");
        if versioned.join("resources.pak").is_file() {
            return Some(versioned);
        }
        if base.join("resources.pak").is_file() {
            return Some(base);
        }
    }
    None
}

fn spawn_local_test_http_server(
) -> Result<(String, Arc<AtomicBool>, thread::JoinHandle<()>), String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed binding Stage 0 loopback HTTP server: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("Failed reading loopback server addr: {e}"))?;
    let _ = listener.set_nonblocking(true);

    let stop = Arc::new(AtomicBool::new(false));
    let stop_worker = stop.clone();
    let handle = thread::spawn(move || {
        let html = concat!(
            "<!doctype html><html><head><meta charset=\"utf-8\">",
            "<title>BANYUX Stage 0 Test Page</title></head>",
            "<body><h1 id=\"hdr\">BANYUX Browser Stage 0 Ready</h1></body></html>"
        );
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html.len(),
            html
        );
        while !stop_worker.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                    let mut req_buf = [0u8; 2048];
                    let _ = stream.read(&mut req_buf);
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(15));
                }
                Err(_) => break,
            }
        }
    });

    Ok((
        format!("http://127.0.0.1:{}/stage0", addr.port()),
        stop,
        handle,
    ))
}

wrap_task! {
    struct RequestCloseAllTask {
        state: Arc<Mutex<SharedPocState>>,
    }

    impl Task {
        fn execute(&self) {
            let browsers = {
                let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.browsers.clone()
            };
            if browsers.is_empty() {
                quit_message_loop();
                return;
            }
            for b in browsers {
                if let Some(host) = b.host() {
                    host.close_browser(1);
                }
            }
        }
    }
}

wrap_window_delegate! {
    struct PocWindowDelegate {
        browser_view: RefCell<Option<BrowserView>>,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size {
                width: 1120,
                height: 720,
            }
        }

        fn on_window_changed(&self, _view: Option<&mut View>, _added: i32) {}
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

        fn initial_show_state(&self, _window: Option<&mut Window>) -> ShowState {
            ShowState::NORMAL
        }

        fn window_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::CHROME
        }
    }
}

wrap_browser_view_delegate! {
    struct PocBrowserViewDelegate {}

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

wrap_display_handler! {
    struct PocDisplayHandler {
        state: Arc<Mutex<SharedPocState>>,
    }

    impl DisplayHandler {
        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let Some(msg_cef) = message else {
                return 0;
            };
            let msg = msg_cef.to_string();
            let Some(json_str) = msg.strip_prefix("BANYUX_POC_PAYLOAD:") else {
                return 0;
            };

            let should_close = {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if guard.finished {
                    false
                } else {
                    guard.finished = true;
                    if let Ok(parsed) = serde_json::from_str::<JsPocPayload>(json_str) {
                        guard.js_eval_result = parsed.eval;
                        guard.mv3_content_script_active = parsed.content == "active";
                        guard.mv3_service_worker_active = parsed.sw == "active";
                        guard.mv3_api_probe_json = parsed.apis;
                    }
                    let main_pid = std::process::id();
                    let (m_rss, m_pss) = read_pid_rss_and_pss_kib(main_pid);
                    guard.main_rss_kib = m_rss;
                    guard.main_pss_kib = m_pss;
                    guard.subprocesses = inspect_process_tree_sandboxes(main_pid);
                    true
                }
            };

            if should_close {
                let mut close_task = RequestCloseAllTask::new(self.state.clone());
                let _ = post_delayed_task(ThreadId::UI, Some(&mut close_task), 60);
            }
            0
        }
    }
}

wrap_life_span_handler! {
    struct PocLifeSpanHandler {
        state: Arc<Mutex<SharedPocState>>,
    }

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(b) = browser.cloned() else {
                return;
            };
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(host) = b.host() {
                if host.runtime_style() == RuntimeStyle::CHROME {
                    guard.chrome_runtime_active = true;
                }
            }
            guard.browsers.push(b);
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            let Some(mut closing) = browser.cloned() else {
                return;
            };
            let is_empty = {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(idx) = guard
                    .browsers
                    .iter()
                    .position(|b| b.is_same(Some(&mut closing)) != 0)
                {
                    guard.browsers.remove(idx);
                }
                guard.browsers.is_empty()
            };
            if is_empty {
                quit_message_loop();
            }
        }
    }
}

wrap_load_handler! {
    struct PocLoadHandler {
        state: Arc<Mutex<SharedPocState>>,
    }

    impl LoadHandler {
        fn on_load_end(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            http_status_code: ::std::os::raw::c_int,
        ) {
            let Some(f) = frame else {
                return;
            };
            if f.is_main() == 0 || http_status_code != 200 {
                return;
            }
            let should_inject = {
                let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.page_rendered = true;
                if guard.probe_sent {
                    false
                } else {
                    guard.probe_sent = true;
                    true
                }
            };
            if !should_inject {
                return;
            }

            let probe_js = CefString::from(concat!(
                "(function(){\n",
                "  let ticks = 0;\n",
                "  const timer = setInterval(function(){\n",
                "    ticks += 1;\n",
                "    const root = document.documentElement;\n",
                "    const content = root.getAttribute('data-banyux-mv3-content') || '';\n",
                "    const sw = root.getAttribute('data-banyux-mv3-sw') || '';\n",
                "    const apis = root.getAttribute('data-banyux-mv3-apis') || '{}';\n",
                "    if (sw === 'active' || ticks >= 75) {\n",
                "      clearInterval(timer);\n",
                "      console.log('BANYUX_POC_PAYLOAD:' + JSON.stringify({\n",
                "        eval: 'BANYUX_STAGE0_OK',\n",
                "        content: content,\n",
                "        sw: sw,\n",
                "        apis: apis\n",
                "      }));\n",
                "    }\n",
                "  }, 40);\n",
                "})();"
            ));
            let script_url = CefString::from("banyux://stage0-probe.js");
            f.execute_java_script(Some(&probe_js), Some(&script_url), 1);
        }
    }
}

wrap_client! {
    struct PocClient {
        state: Arc<Mutex<SharedPocState>>,
    }

    impl Client {
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(PocDisplayHandler::new(self.state.clone()))
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(PocLifeSpanHandler::new(self.state.clone()))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(PocLoadHandler::new(self.state.clone()))
        }
    }
}

wrap_browser_process_handler! {
    struct PocBrowserProcessHandler {
        state: Arc<Mutex<SharedPocState>>,
        target_url: String,
    }

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            let mut client = PocClient::new(self.state.clone());
            let mut bv_delegate = PocBrowserViewDelegate::new();
            let browser_settings = BrowserSettings::default();
            let url = CefString::from(self.target_url.as_str());

            let browser_view = browser_view_create(
                Some(&mut client),
                Some(&url),
                Some(&browser_settings),
                None,
                None,
                Some(&mut bv_delegate),
            );
            let mut win_delegate = PocWindowDelegate::new(RefCell::new(browser_view));
            window_create_top_level(Some(&mut win_delegate));

            // 12-second watchdog so headless CI can never stall indefinitely
            let mut watchdog = RequestCloseAllTask::new(self.state.clone());
            let _ = post_delayed_task(ThreadId::UI, Some(&mut watchdog), 12_000);
        }
    }
}

wrap_app! {
    struct PocApp {
        state: Arc<Mutex<SharedPocState>>,
        target_url: String,
        mv3_ext_path: String,
    }

    impl App {
        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            if let Some(reg) = registrar {
                let scheme = CefString::from("banyux");
                let _ = reg.add_custom_scheme(Some(&scheme), BANYUX_SCHEME_OPTIONS);
            }
        }

        fn on_before_command_line_processing(
            &self,
            process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            let is_browser = process_type.map(|p| p.to_string().is_empty()).unwrap_or(true);
            if !is_browser {
                return;
            }
            if let Some(cmd) = command_line {
                cmd.append_switch_with_value(
                    Some(&CefString::from("load-extension")),
                    Some(&CefString::from(self.mv3_ext_path.as_str())),
                );
                cmd.append_switch(Some(&CefString::from("no-first-run")));
                cmd.append_switch(Some(&CefString::from("no-default-browser-check")));
                cmd.append_switch(Some(&CefString::from("disable-background-networking")));
                cmd.append_switch_with_value(
                    Some(&CefString::from("password-store")),
                    Some(&CefString::from("basic")),
                );
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(PocBrowserProcessHandler::new(
                self.state.clone(),
                self.target_url.clone(),
            ))
        }
    }
}

pub fn run_stage0_headless_verification(
    helper_bin: &Path,
    mv3_ext_dir: &Path,
    root_cache_dir: &Path,
) -> Result<Stage0Report, String> {
    // SAFETY: `geteuid` is an async-signal-safe POSIX syscall taking no arguments.
    let euid = unsafe { libc::geteuid() };
    if euid == 0 {
        return Err("Refusing to run BANYUX Browser Stage 0 as root.".to_string());
    }
    if !helper_bin.is_file() {
        return Err(format!(
            "Helper binary not found at '{}'",
            helper_bin.display()
        ));
    }
    if !mv3_ext_dir.join("manifest.json").is_file() {
        return Err(format!(
            "MV3 test extension manifest missing at '{}'",
            mv3_ext_dir.display()
        ));
    }

    let profile_dir = root_cache_dir.join("default");
    fs::create_dir_all(&profile_dir)
        .map_err(|e| format!("Failed creating default profile cache dir: {e}"))?;

    let (target_url, stop_srv, srv_handle) = spawn_local_test_http_server()?;
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);

    let argv_cstr = std::ffi::CString::new("banyux-browser-stage0")
        .map_err(|e| format!("CString failure: {e}"))?;
    let mut argv_ptrs = [argv_cstr.as_ptr() as *mut std::os::raw::c_char];
    let main_args = MainArgs {
        argc: 1,
        argv: argv_ptrs.as_mut_ptr(),
    };
    let state = Arc::new(Mutex::new(SharedPocState::default()));

    let mut app = PocApp::new(
        state.clone(),
        target_url,
        mv3_ext_dir.to_string_lossy().into_owned(),
    );

    let mut settings = Settings {
        no_sandbox: 0,
        browser_subprocess_path: CefString::from(helper_bin.to_string_lossy().as_ref()),
        root_cache_path: CefString::from(root_cache_dir.to_string_lossy().as_ref()),
        cache_path: CefString::from(profile_dir.to_string_lossy().as_ref()),
        log_severity: LogSeverity::WARNING,
        ..Default::default()
    };
    if let Some(res_dir) = resolve_cef_resources_dir(helper_bin) {
        let locales_dir = res_dir.join("locales");
        settings.resources_dir_path = CefString::from(res_dir.to_string_lossy().as_ref());
        settings.locales_dir_path = CefString::from(locales_dir.to_string_lossy().as_ref());
    }

    let init_rc = initialize(
        Some(&main_args),
        Some(&settings),
        Some(&mut app),
        std::ptr::null_mut(),
    );
    if init_rc != 1 {
        stop_srv.store(true, Ordering::Relaxed);
        let _ = srv_handle.join();
        return Err(format!(
            "CefInitialize failed (rc={init_rc}) with no_sandbox=0"
        ));
    }

    run_message_loop();
    shutdown();

    stop_srv.store(true, Ordering::Relaxed);
    let _ = srv_handle.join();

    let guard = state.lock().unwrap_or_else(|e| e.into_inner());
    let renderers: Vec<&RendererSandboxReport> = guard
        .subprocesses
        .iter()
        .filter(|p| p.process_type == "renderer")
        .collect();
    let renderer_count = renderers.len();
    let all_renderers_seccomp_sandboxed = !renderers.is_empty()
        && renderers
            .iter()
            .all(|r| r.seccomp_mode == 2 && r.real_uid != 0);

    let sub_pss: u64 = guard.subprocesses.iter().map(|s| s.pss_kib).sum();
    let sub_rss: u64 = guard.subprocesses.iter().map(|s| s.rss_kib).sum();

    Ok(Stage0Report {
        chrome_runtime_active: guard.chrome_runtime_active,
        page_rendered: guard.page_rendered,
        js_eval_result: guard.js_eval_result.clone(),
        renderer_count,
        all_renderers_seccomp_sandboxed,
        mv3_content_script_active: guard.mv3_content_script_active,
        mv3_service_worker_active: guard.mv3_service_worker_active,
        mv3_api_probe_json: guard.mv3_api_probe_json.clone(),
        total_process_tree_pss_kib: guard.main_pss_kib.saturating_add(sub_pss),
        total_process_tree_rss_kib: guard.main_rss_kib.saturating_add(sub_rss),
        subprocesses: guard.subprocesses.clone(),
        clean_shutdown: true,
    })
}
