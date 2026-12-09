// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::client_handlers::BanyuxClient;
use crate::sandbox_audit::inspect_process_tree_sandboxes;
use crate::scheme_handler::BANYUX_SCHEME_OPTIONS;
use crate::window_manager::{handle_relaunch_command_line, spawn_chrome_window, EngineContext};
use browser_common::error::BrowserError;
use browser_common::logging::{LogLevel, RotatingLogger};
use browser_common::omnibox::{classify_omnibox_input, OmniboxResolution};
use browser_common::paths::{validate_profile_slug, BrowserPaths};
use browser_common::preflight::{
    current_effective_uid, verify_not_root_and_linux_sandbox, SandboxPreflightInputs,
};
use browser_core::resource::sample_browser_process_tree;
use browser_core::BrowserCore;
use browser_ui::csrf::CapabilityToken;
use browser_ui::router::WebUiRouter;
use cef::*;
use serde::{Deserialize, Serialize};
use std::ffi::CString;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::raw::{c_char, c_int};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchOptions {
    pub profile_slug: Option<String>,
    pub is_private: bool,
    pub open_page: Option<String>,
    pub extra_extension_dirs: Vec<PathBuf>,
    pub initial_url_or_query: Option<String>,
    pub helper_bin_override: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stage6E2eReport {
    pub webui_newtab_rendered: bool,
    pub normal_page_rendered: bool,
    pub adblock_blocked_subresources: u64,
    pub normal_history_persisted: bool,
    pub private_window_rendered: bool,
    pub private_history_zero_rows: bool,
    pub renderer_count: usize,
    pub all_renderers_seccomp_sandboxed: bool,
    pub mv3_extension_verified: bool,
    pub events: Vec<String>,
}

pub fn locate_installed_helper_binary() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("banyux-browser-helper");
            if sibling.is_file() {
                return Some(sibling);
            }
            if let Some(parent) = dir.parent() {
                let target_sibling = parent.join("banyux-browser-helper");
                if target_sibling.is_file() {
                    return Some(target_sibling);
                }
                let lib_helper = parent.join("lib/banyux-browser/banyux-browser-helper");
                if lib_helper.is_file() {
                    return Some(lib_helper);
                }
            }
        }
    }
    let usr_helper = PathBuf::from("/usr/lib/banyux-browser/banyux-browser-helper");
    if usr_helper.is_file() {
        return Some(usr_helper);
    }
    None
}

pub fn locate_cef_runtime_dir(helper_bin: Option<&Path>) -> Option<PathBuf> {
    if let Some(helper) = helper_bin {
        if let Some(dir) = helper.parent() {
            if dir.join("libcef.so").is_file() && dir.join("resources.pak").is_file() {
                return Some(dir.to_path_buf());
            }
        }
    }
    if let Ok(cef_env) = std::env::var("CEF_PATH") {
        let base = PathBuf::from(cef_env);
        if base.join("libcef.so").is_file() && base.join("resources.pak").is_file() {
            return Some(base);
        }
        let nested = base.join("158.0.7/cef_linux_x86_64");
        if nested.join("libcef.so").is_file() && nested.join("resources.pak").is_file() {
            return Some(nested);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let user_cache = PathBuf::from(home).join(".local/share/cef/158.0.7/cef_linux_x86_64");
        if user_cache.join("libcef.so").is_file() && user_cache.join("resources.pak").is_file() {
            return Some(user_cache);
        }
    }
    let sys_dir = PathBuf::from("/usr/lib/banyux-browser");
    if sys_dir.join("libcef.so").is_file() && sys_dir.join("resources.pak").is_file() {
        return Some(sys_dir);
    }
    None
}

type StartupUiHook = Arc<dyn Fn() + Send + Sync + 'static>;

wrap_browser_process_handler! {
    struct BanyuxBrowserProcessHandler {
        engine: Arc<EngineContext>,
        launch_profile_id: i64,
        launch_private: bool,
        launch_url: String,
        startup_hook: Option<StartupUiHook>,
    }

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            self.engine.register_global_scheme();
            spawn_chrome_window(
                &self.engine,
                self.launch_profile_id,
                self.launch_private,
                &self.launch_url,
            );
            if let Some(hook) = &self.startup_hook {
                hook();
            }
        }

        fn on_already_running_app_relaunch(
            &self,
            command_line: Option<&mut CommandLine>,
            _current_directory: Option<&CefString>,
        ) -> c_int {
            if let Some(cmd) = command_line {
                handle_relaunch_command_line(&self.engine, cmd);
                return 1;
            }
            0
        }

        fn default_client(&self) -> Option<Client> {
            let profile_id = self.engine.resolve_configured_default_profile_id();
            let hp = self.engine.core.config().homepage;
            let win_session = self.engine.core.tabs.open_window(profile_id, false, &hp);
            let tab_id = win_session.tabs.first().map(|t| t.tab_id).unwrap_or(1);
            Some(BanyuxClient::new(
                self.engine.clone(),
                win_session.window_id,
                tab_id,
                profile_id,
                false,
            ))
        }
    }
}

wrap_app! {
    struct BanyuxCefApp {
        engine: Arc<EngineContext>,
        launch_profile_id: i64,
        launch_private: bool,
        launch_url: String,
        load_extension_arg: Option<String>,
        startup_hook: Option<StartupUiHook>,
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
                if let Some(ext_csv) = &self.load_extension_arg {
                    if !ext_csv.is_empty() {
                        cmd.append_switch_with_value(
                            Some(&CefString::from("load-extension")),
                            Some(&CefString::from(ext_csv.as_str())),
                        );
                    }
                }
                cmd.append_switch(Some(&CefString::from("no-first-run")));
                cmd.append_switch(Some(&CefString::from("no-default-browser-check")));
                cmd.append_switch(Some(&CefString::from("disable-background-networking")));
                cmd.append_switch(Some(&CefString::from("disable-sync")));
                cmd.append_switch(Some(&CefString::from("disable-component-update")));
                cmd.append_switch(Some(&CefString::from("disable-domain-reliability")));
                cmd.append_switch(Some(&CefString::from(
                    "disable-client-side-phishing-detection",
                )));
                cmd.append_switch_with_value(
                    Some(&CefString::from("class")),
                    Some(&CefString::from("org.banyux.Browser")),
                );
                cmd.append_switch_with_value(
                    Some(&CefString::from("renderer-process-limit")),
                    Some(&CefString::from("4")),
                );
                // Safe memory-footprint reduction: eliminates idle SpareRenderer (~100 MB),
                // Chromecast MediaRouter, ML OptimizationGuide, Translate, and speculative
                // Prerender/BackForwardCache renderer pools while keeping 100% Seccomp-BPF
                // sandboxing (`no_sandbox = 0`), full Site Isolation, AND preserving all
                // features CEF 158 itself pre-populated in `--disable-features`.
                let disable_feat_key = CefString::from("disable-features");
                let existing_disabled = if cmd.has_switch(Some(&disable_feat_key)) != 0 {
                    CefString::from(&cmd.switch_value(Some(&disable_feat_key))).to_string()
                } else {
                    String::new()
                };
                let extra_disabled = "SpareRendererForSitePerProcess,BackForwardCache,Prerender2,OptimizationGuideModelDownloading,OptimizationHintsFetching,OptimizationTargetPrediction,Translate,MediaRouter,DialMediaRouteProvider,AutofillServerCommunication,InterestFeedContentSuggestions,CertificateTransparencyComponentUpdater";
                let merged_disabled = if existing_disabled.trim().is_empty() {
                    extra_disabled.to_string()
                } else {
                    format!("{},{extra_disabled}", existing_disabled.trim())
                };
                cmd.append_switch_with_value(
                    Some(&disable_feat_key),
                    Some(&CefString::from(merged_disabled.as_str())),
                );
                cmd.append_switch_with_value(
                    Some(&CefString::from("password-store")),
                    Some(&CefString::from("basic")),
                );
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(BanyuxBrowserProcessHandler::new(
                self.engine.clone(),
                self.launch_profile_id,
                self.launch_private,
                self.launch_url.clone(),
                self.startup_hook.clone(),
            ))
        }
    }
}

pub fn build_cef_argv_cstrings<I, S>(args: I) -> Vec<CString>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw_vec: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    let mut normalized: Vec<String> = Vec::with_capacity(raw_vec.len());
    let mut idx = 0usize;
    while idx < raw_vec.len() {
        let cur = &raw_vec[idx];
        if idx > 0
            && matches!(
                cur.as_str(),
                "--profile" | "--open-page" | "--load-extension"
            )
            && idx + 1 < raw_vec.len()
        {
            normalized.push(format!("{cur}={}", raw_vec[idx + 1]));
            idx += 2;
            continue;
        }
        normalized.push(cur.clone());
        idx += 1;
    }

    let mut out: Vec<CString> = normalized
        .into_iter()
        .map(|s| {
            let clean: Vec<u8> = s.as_bytes().iter().copied().filter(|&b| b != 0).collect();
            let mut with_nul = clean;
            with_nul.push(0);
            CString::from_vec_with_nul(with_nul).unwrap_or_default()
        })
        .collect();
    if out.is_empty() {
        out.push(CString::default());
    }
    out
}

fn is_singleton_lock_held_by_live_peer(profiles_root_dir: &Path) -> bool {
    let lock_link = profiles_root_dir.join("SingletonLock");
    let Ok(target) = std::fs::read_link(&lock_link) else {
        return false;
    };
    let target_str = target.to_string_lossy();
    let Some((_, pid_str)) = target_str.rsplit_once('-') else {
        return false;
    };
    let Ok(pid) = pid_str.parse::<u32>() else {
        return false;
    };
    pid != std::process::id() && Path::new(&format!("/proc/{pid}")).is_dir()
}

pub fn run_browser_app(paths: BrowserPaths, opts: LaunchOptions) -> Result<(), BrowserError> {
    verify_not_root_and_linux_sandbox(
        current_effective_uid(),
        &SandboxPreflightInputs::probe_host(),
    )?;

    let helper_bin = opts
        .helper_bin_override
        .clone()
        .or_else(locate_installed_helper_binary)
        .ok_or_else(|| {
            BrowserError::Engine(
                "Cannot locate banyux-browser-helper subprocess executable".to_string(),
            )
        })?;
    let cef_dir = locate_cef_runtime_dir(Some(&helper_bin)).ok_or_else(|| {
        BrowserError::Engine(
            "Cannot locate pinned CEF 158.0.7 runtime (libcef.so / resources.pak)".to_string(),
        )
    })?;

    let (core, configured_default_profile) = BrowserCore::initialize(paths)?;
    let cfg = core.config();

    let launch_profile = if let Some(slug) = &opts.profile_slug {
        validate_profile_slug(slug)?;
        match core.profiles.get_by_slug(slug)? {
            Some(existing) => existing,
            None => core.profiles.create_profile(slug, slug)?,
        }
    } else {
        configured_default_profile.clone()
    };

    let launch_url = if let Some(page) = &opts.open_page {
        format!("banyux://{}", page.trim_matches('/'))
    } else if let Some(raw_input) = &opts.initial_url_or_query {
        match classify_omnibox_input(raw_input, &cfg) {
            OmniboxResolution::NavigateUrl(u) => u,
            OmniboxResolution::SearchQuery { target_url, .. } => target_url,
            OmniboxResolution::BlockedScheme(s) => return Err(BrowserError::ForbiddenProtocol(s)),
        }
    } else if opts.is_private {
        "banyux://newtab?mode=private".to_string()
    } else {
        cfg.homepage.clone()
    };

    let mut ext_dirs = core
        .extensions
        .enabled_extension_dirs_for_launch(launch_profile.id, opts.is_private)?;
    for (idx, extra) in opts.extra_extension_dirs.iter().enumerate() {
        let slug = format!("cli-ext-{idx}");
        let installed = core
            .extensions
            .install_unpacked(launch_profile.id, extra, &slug)?;
        if !opts.is_private {
            let dir = PathBuf::from(installed.install_dir);
            if !ext_dirs.contains(&dir) {
                ext_dirs.push(dir);
            }
        }
    }
    let load_extension_arg = if ext_dirs.is_empty() {
        None
    } else {
        let joined: Vec<String> = ext_dirs
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        Some(joined.join(","))
    };

    let token = CapabilityToken::generate()?;
    let router = WebUiRouter::new(core.clone(), token);
    let app_logger = RotatingLogger::new(
        core.paths.logs_dir.clone(),
        "browser.log",
        LogLevel::parse_lossy(&cfg.log_level),
    )?;
    let crash_logger =
        RotatingLogger::new(core.paths.logs_dir.clone(), "crash.log", LogLevel::Info)?;

    let engine = EngineContext::with_global_profile(
        core.clone(),
        router,
        configured_default_profile.id,
        launch_profile.id,
        app_logger,
        crash_logger,
    );

    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let argv_cstrings = build_cef_argv_cstrings(std::env::args());
    let mut argv_ptrs: Vec<*mut c_char> = argv_cstrings
        .iter()
        .map(|cs| cs.as_ptr() as *mut c_char)
        .collect();
    let main_args = MainArgs {
        argc: argv_ptrs.len() as c_int,
        argv: argv_ptrs.as_mut_ptr(),
    };

    let locales_dir = cef_dir.join("locales");
    let settings = Settings {
        no_sandbox: 0,
        browser_subprocess_path: CefString::from(helper_bin.to_string_lossy().as_ref()),
        root_cache_path: CefString::from(core.paths.profiles_root_dir.to_string_lossy().as_ref()),
        cache_path: CefString::from(launch_profile.directory.as_str()),
        resources_dir_path: CefString::from(cef_dir.to_string_lossy().as_ref()),
        locales_dir_path: CefString::from(locales_dir.to_string_lossy().as_ref()),
        log_severity: LogSeverity::WARNING,
        ..Default::default()
    };

    let mut cef_app = BanyuxCefApp::new(
        engine.clone(),
        launch_profile.id,
        opts.is_private,
        launch_url,
        load_extension_arg,
        None,
    );

    let rc = initialize(
        Some(&main_args),
        Some(&settings),
        Some(&mut cef_app),
        std::ptr::null_mut(),
    );
    if rc != 1 {
        let forwarded_to_running_peer =
            rc == 0 && is_singleton_lock_held_by_live_peer(&core.paths.profiles_root_dir);
        engine.release_all_cef_refs();
        drop(cef_app);
        core.shutdown();
        if forwarded_to_running_peer {
            return Ok(());
        }
        return Err(BrowserError::Engine(format!(
            "CefInitialize failed (rc={rc})"
        )));
    }

    run_message_loop();
    engine.release_all_cef_refs();
    drop(cef_app);
    shutdown();
    core.shutdown();
    Ok(())
}

// --- Headless Stage 6 End-to-End Verification Harness ---

#[derive(Default)]
struct E2eStepFlags {
    navigated_to_app: bool,
    spawned_private_win: bool,
    closing_triggered: bool,
    mv3_verified: bool,
    renderer_count: usize,
    all_renderers_seccomp_sandboxed: bool,
}

wrap_task! {
    struct E2eCloseAllTask {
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
            let mut retry = E2eCloseAllTask::new(self.engine.clone());
            let _ = post_delayed_task(ThreadId::UI, Some(&mut retry), 60);
        }
    }
}

wrap_task! {
    struct E2eOrchestratorTickTask {
        engine: Arc<EngineContext>,
        flags: Arc<Mutex<E2eStepFlags>>,
        app_url: String,
        private_url: String,
        profile_id: i64,
    }

    impl Task {
        fn execute(&self) {
            let events = {
                let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.e2e_events.clone()
            };

            let saw_newtab = events.iter().any(|e| {
                e.starts_with("SCHEME_SERVED:priv=false:status=200:banyux://newtab")
                    || (e.starts_with("LOAD_END:priv=false:") && e.contains("banyux://newtab"))
            });
            let saw_app = events
                .iter()
                .any(|e| e.contains("LOAD_END:priv=false:status=200:") && e.ends_with("/app"));
            let saw_private = events
                .iter()
                .any(|e| e.contains("LOAD_END:priv=true:status=200:") && e.ends_with("/private-secret"));
            let saw_mv3 = events
                .iter()
                .any(|e| e == "BANYUX_E2E_EVENT:MV3_SW_ACTIVE");

            let mut step = self.flags.lock().unwrap_or_else(|e| e.into_inner());
            if step.closing_triggered {
                return;
            }

            if saw_newtab && !step.navigated_to_app {
                step.navigated_to_app = true;
                let normal_browser = {
                    let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                    guard
                        .browsers
                        .values()
                        .find(|b| !b.is_private)
                        .map(|b| b.browser.clone())
                };
                if let Some(b) = normal_browser {
                    if let Some(mf) = b.main_frame() {
                        mf.load_url(Some(&CefString::from(self.app_url.as_str())));
                    }
                }
            }

            if saw_app && !step.spawned_private_win {
                step.spawned_private_win = true;
                // Inject JS probe on normal page to verify MV3 content script + background service worker
                let normal_browser = {
                    let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                    guard
                        .browsers
                        .values()
                        .find(|b| !b.is_private)
                        .map(|b| b.browser.clone())
                };
                if let Some(b) = normal_browser {
                    if let Some(mf) = b.main_frame() {
                        let js = CefString::from(concat!(
                            "(function(){",
                            "  let n=0;",
                            "  const t=setInterval(function(){",
                            "    n+=1;",
                            "    const sw=document.documentElement.getAttribute('data-banyux-mv3-sw')||'';",
                            "    if(sw==='active'){clearInterval(t);console.log('BANYUX_E2E_EVENT:MV3_SW_ACTIVE');}",
                            "    else if(n>=60){clearInterval(t);}",
                            "  },40);",
                            "})();"
                        ));
                        let src = CefString::from("banyux://e2e-probe.js");
                        mf.execute_java_script(Some(&js), Some(&src), 1);
                    }
                }
                spawn_chrome_window(&self.engine, self.profile_id, true, &self.private_url);
            }

            if saw_newtab && saw_app && saw_private && saw_mv3 {
                step.closing_triggered = true;
                step.mv3_verified = true;
                let subs = inspect_process_tree_sandboxes(std::process::id());
                let renderers: Vec<_> = subs
                    .iter()
                    .filter(|s| s.process_type == "renderer")
                    .collect();
                step.renderer_count = renderers.len();
                step.all_renderers_seccomp_sandboxed = !renderers.is_empty()
                    && renderers.iter().all(|r| r.seccomp_mode == 2 && r.real_uid != 0);

                let mut close_task = E2eCloseAllTask::new(self.engine.clone());
                let _ = post_delayed_task(ThreadId::UI, Some(&mut close_task), 50);
                return;
            }

            drop(step);
            let mut next_tick = E2eOrchestratorTickTask::new(
                self.engine.clone(),
                self.flags.clone(),
                self.app_url.clone(),
                self.private_url.clone(),
                self.profile_id,
            );
            let _ = post_delayed_task(ThreadId::UI, Some(&mut next_tick), 80);
        }
    }
}

fn spawn_stage6_test_http_server(
) -> Result<(String, String, Arc<AtomicBool>, thread::JoinHandle<()>), String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed binding Stage 6 HTTP server: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed reading addr: {e}"))?
        .port();
    let _ = listener.set_nonblocking(true);

    let stop = Arc::new(AtomicBool::new(false));
    let stop_worker = stop.clone();
    let handle = thread::spawn(move || {
        let app_html = concat!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>BANYUX App</title>",
            "<script src=\"https://stats.g.doubleclick.net/pagead/js/adsbygoogle.js\"></script>",
            "</head><body><h1>Normal App Page</h1></body></html>"
        );
        let priv_html = concat!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>Private Page</title></head>",
            "<body><h1>Ephemeral Private Page</h1></body></html>"
        );

        while !stop_worker.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                    let mut buf = [0u8; 2048];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req_txt = String::from_utf8_lossy(&buf[..n]);
                    let body = if req_txt.contains("GET /private-secret") {
                        priv_html
                    } else {
                        app_html
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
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
        format!("http://127.0.0.1:{port}/app"),
        format!("http://127.0.0.1:{port}/private-secret"),
        stop,
        handle,
    ))
}

pub fn run_stage6_headless_e2e_verification(
    helper_bin: &Path,
    paths: BrowserPaths,
) -> Result<Stage6E2eReport, String> {
    verify_not_root_and_linux_sandbox(
        current_effective_uid(),
        &SandboxPreflightInputs::probe_host(),
    )
    .map_err(|e| e.to_string())?;

    let cef_dir = locate_cef_runtime_dir(Some(helper_bin))
        .ok_or_else(|| "CEF runtime directory not found".to_string())?;

    let (core, default_profile) =
        BrowserCore::initialize(paths).map_err(|e| format!("Core init failed: {e}"))?;

    let ext_dirs = core
        .extensions
        .enabled_extension_dirs_for_launch(default_profile.id, false)
        .map_err(|e| e.to_string())?;
    let load_extension_arg = if ext_dirs.is_empty() {
        None
    } else {
        let joined: Vec<String> = ext_dirs
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        Some(joined.join(","))
    };

    let token = CapabilityToken::generate().map_err(|e| e.to_string())?;
    let router = WebUiRouter::new(core.clone(), token);
    let app_logger =
        RotatingLogger::new(core.paths.logs_dir.clone(), "browser.log", LogLevel::Info)
            .map_err(|e| e.to_string())?;
    let crash_logger =
        RotatingLogger::new(core.paths.logs_dir.clone(), "crash.log", LogLevel::Info)
            .map_err(|e| e.to_string())?;

    let engine = EngineContext::new(
        core.clone(),
        router,
        default_profile.id,
        app_logger,
        crash_logger,
    );

    let (app_url, private_url, stop_srv, srv_handle) = spawn_stage6_test_http_server()?;
    let flags = Arc::new(Mutex::new(E2eStepFlags::default()));

    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let argv0 = CString::new("banyux-browser-e2e").map_err(|e| e.to_string())?;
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
        cache_path: CefString::from(default_profile.directory.as_str()),
        resources_dir_path: CefString::from(cef_dir.to_string_lossy().as_ref()),
        locales_dir_path: CefString::from(locales_dir.to_string_lossy().as_ref()),
        log_severity: LogSeverity::WARNING,
        ..Default::default()
    };

    let hook_engine = engine.clone();
    let hook_flags = flags.clone();
    let hook_app_url = app_url.clone();
    let hook_priv_url = private_url.clone();
    let hook_prof_id = default_profile.id;
    let startup_hook: StartupUiHook = Arc::new(move || {
        let mut first_tick = E2eOrchestratorTickTask::new(
            hook_engine.clone(),
            hook_flags.clone(),
            hook_app_url.clone(),
            hook_priv_url.clone(),
            hook_prof_id,
        );
        let _ = post_delayed_task(ThreadId::UI, Some(&mut first_tick), 120);

        let mut watchdog = E2eCloseAllTask::new(hook_engine.clone());
        let _ = post_delayed_task(ThreadId::UI, Some(&mut watchdog), 15_000);
    });

    let mut cef_app = BanyuxCefApp::new(
        engine.clone(),
        default_profile.id,
        false,
        "banyux://newtab".to_string(),
        load_extension_arg,
        Some(startup_hook),
    );

    let init_rc = initialize(
        Some(&main_args),
        Some(&settings),
        Some(&mut cef_app),
        std::ptr::null_mut(),
    );
    if init_rc != 1 {
        stop_srv.store(true, Ordering::Relaxed);
        let _ = srv_handle.join();
        core.shutdown();
        return Err(format!("CefInitialize failed (rc={init_rc})"));
    }

    run_message_loop();
    engine.release_all_cef_refs();
    drop(cef_app);
    shutdown();

    stop_srv.store(true, Ordering::Relaxed);
    let _ = srv_handle.join();

    let events = {
        let guard = engine.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.e2e_events.clone()
    };
    let step_snapshot = flags.lock().unwrap_or_else(|e| e.into_inner());

    let webui_newtab_rendered = events.iter().any(|e| {
        e.starts_with("SCHEME_SERVED:priv=false:status=200:banyux://newtab")
            || (e.starts_with("LOAD_END:priv=false:") && e.contains("banyux://newtab"))
    });
    let normal_page_rendered = events
        .iter()
        .any(|e| e == &format!("LOAD_END:priv=false:status=200:{app_url}"));
    let private_window_rendered = events
        .iter()
        .any(|e| e == &format!("LOAD_END:priv=true:status=200:{private_url}"));

    let adblock_blocked_subresources = core.adblock.blocked_requests_count();
    let hist = core
        .history
        .list_recent(default_profile.id, 50)
        .unwrap_or_default();
    let normal_history_persisted = hist.iter().any(|h| h.url == app_url);
    let private_history_zero_rows = !hist.iter().any(|h| h.url.contains("private-secret"));

    let report = Stage6E2eReport {
        webui_newtab_rendered,
        normal_page_rendered,
        adblock_blocked_subresources,
        normal_history_persisted,
        private_window_rendered,
        private_history_zero_rows,
        renderer_count: step_snapshot.renderer_count,
        all_renderers_seccomp_sandboxed: step_snapshot.all_renderers_seccomp_sandboxed,
        mv3_extension_verified: step_snapshot.mv3_verified,
        events,
    };

    drop(step_snapshot);
    core.shutdown();
    Ok(report)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Stage7BenchmarkReport {
    pub startup_to_newtab_ms: u64,
    pub newtab_processes: usize,
    pub newtab_pss_kib: u64,
    pub newtab_rss_kib: u64,
    pub one_tab_processes: usize,
    pub one_tab_pss_kib: u64,
    pub one_tab_rss_kib: u64,
    pub five_tabs_processes: usize,
    pub five_tabs_pss_kib: u64,
    pub five_tabs_rss_kib: u64,
    pub post_close_idle_processes: usize,
    pub post_close_idle_pss_kib: u64,
    pub post_close_idle_rss_kib: u64,
    pub all_renderers_seccomp_sandboxed: bool,
}

#[derive(Default)]
struct BenchStepState {
    phase: u8,
    extra_close_ticks: u8,
    report: Stage7BenchmarkReport,
}

wrap_task! {
    struct BenchOrchestratorTask {
        engine: Arc<EngineContext>,
        bench_state: Arc<Mutex<BenchStepState>>,
        launch_instant: std::time::Instant,
        base_url: String,
        profile_id: i64,
    }

    impl Task {
        fn execute(&self) {
            let events = {
                let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.e2e_events.clone()
            };
            let main_pid = std::process::id();
            let mut st = self.bench_state.lock().unwrap_or_else(|e| e.into_inner());

            match st.phase {
                0 => {
                    let saw_newtab = events.iter().any(|e| {
                        e.starts_with("LOAD_END:priv=false:") && e.contains("banyux://newtab")
                    });
                    if saw_newtab {
                        st.report.startup_to_newtab_ms =
                            self.launch_instant.elapsed().as_millis() as u64;
                        let snap = sample_browser_process_tree(main_pid);
                        st.report.newtab_processes = snap.total_processes;
                        st.report.newtab_pss_kib = snap.total_pss_kib;
                        st.report.newtab_rss_kib = snap.total_rss_kib;
                        st.phase = 1;

                        let first_browser = {
                            let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                            guard.browsers.values().next().map(|b| b.browser.clone())
                        };
                        if let Some(mf) = first_browser.and_then(|b| b.main_frame()) {
                            let u = format!("{}/tab1", self.base_url);
                            mf.load_url(Some(&CefString::from(u.as_str())));
                        }
                    }
                }
                1 => {
                    let saw_tab1 = events
                        .iter()
                        .any(|e| e.starts_with("LOAD_END:priv=false:status=200:") && e.ends_with("/tab1"));
                    if saw_tab1 {
                        let snap = sample_browser_process_tree(main_pid);
                        st.report.one_tab_processes = snap.total_processes;
                        st.report.one_tab_pss_kib = snap.total_pss_kib;
                        st.report.one_tab_rss_kib = snap.total_rss_kib;
                        st.phase = 2;

                        for idx in 2..=5 {
                            let u = format!("{}/tab{idx}", self.base_url);
                            spawn_chrome_window(&self.engine, self.profile_id, false, &u);
                        }
                    }
                }
                2 => {
                    let all_five = (1..=5).all(|idx| {
                        let suffix = format!("/tab{idx}");
                        events
                            .iter()
                            .any(|e| e.starts_with("LOAD_END:priv=false:status=200:") && e.ends_with(&suffix))
                    });
                    if all_five {
                        let snap = sample_browser_process_tree(main_pid);
                        st.report.five_tabs_processes = snap.total_processes;
                        st.report.five_tabs_pss_kib = snap.total_pss_kib;
                        st.report.five_tabs_rss_kib = snap.total_rss_kib;
                        st.report.all_renderers_seccomp_sandboxed =
                            snap.all_renderers_seccomp_sandboxed;
                        st.phase = 3;

                        // Close 4 of the 5 windows to measure post-close settled memory
                        let to_close: Vec<Browser> = {
                            let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                            guard
                                .browsers
                                .values()
                                .skip(1)
                                .map(|b| b.browser.clone())
                                .collect()
                        };
                        for b in to_close {
                            if let Some(host) = b.host() {
                                host.close_browser(1);
                            }
                        }
                    }
                }
                3 => {
                    let remaining = {
                        let guard = self.engine.state.lock().unwrap_or_else(|e| e.into_inner());
                        guard.browsers.len()
                    };
                    if remaining <= 1 {
                        st.extra_close_ticks = st.extra_close_ticks.saturating_add(1);
                        if st.extra_close_ticks >= 4 {
                            let snap = sample_browser_process_tree(main_pid);
                            st.report.post_close_idle_processes = snap.total_processes;
                            st.report.post_close_idle_pss_kib = snap.total_pss_kib;
                            st.report.post_close_idle_rss_kib = snap.total_rss_kib;
                            st.phase = 4;

                            let mut close_all = E2eCloseAllTask::new(self.engine.clone());
                            let _ = post_delayed_task(ThreadId::UI, Some(&mut close_all), 40);
                            return;
                        }
                    }
                }
                _ => return,
            }

            drop(st);
            let mut next = BenchOrchestratorTask::new(
                self.engine.clone(),
                self.bench_state.clone(),
                self.launch_instant,
                self.base_url.clone(),
                self.profile_id,
            );
            let _ = post_delayed_task(ThreadId::UI, Some(&mut next), 90);
        }
    }
}

pub fn run_stage7_headless_benchmarks(
    helper_bin: &Path,
    paths: BrowserPaths,
) -> Result<Stage7BenchmarkReport, String> {
    verify_not_root_and_linux_sandbox(
        current_effective_uid(),
        &SandboxPreflightInputs::probe_host(),
    )
    .map_err(|e| e.to_string())?;

    let cef_dir = locate_cef_runtime_dir(Some(helper_bin))
        .ok_or_else(|| "CEF runtime directory not found".to_string())?;
    let (core, default_profile) =
        BrowserCore::initialize(paths).map_err(|e| format!("Core init failed: {e}"))?;

    let token = CapabilityToken::generate().map_err(|e| e.to_string())?;
    let router = WebUiRouter::new(core.clone(), token);
    let app_logger =
        RotatingLogger::new(core.paths.logs_dir.clone(), "browser.log", LogLevel::Info)
            .map_err(|e| e.to_string())?;
    let crash_logger =
        RotatingLogger::new(core.paths.logs_dir.clone(), "crash.log", LogLevel::Info)
            .map_err(|e| e.to_string())?;
    let engine = EngineContext::new(
        core.clone(),
        router,
        default_profile.id,
        app_logger,
        crash_logger,
    );

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed binding Stage 7 HTTP server: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed reading addr: {e}"))?
        .port();
    let _ = listener.set_nonblocking(true);
    let stop_srv = Arc::new(AtomicBool::new(false));
    let stop_worker = stop_srv.clone();
    let srv_handle = thread::spawn(move || {
        let html = concat!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>BANYUX Bench</title></head>",
            "<body><h1>Benchmark Workload</h1><p>Measured on Intel Celeron N4020.</p></body></html>"
        );
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html.len(),
            html
        );
        while !stop_worker.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                    let mut buf = [0u8; 1024];
                    let _ = stream.read(&mut buf);
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(12));
                }
                Err(_) => break,
            }
        }
    });

    let base_url = format!("http://127.0.0.1:{port}");
    let bench_state = Arc::new(Mutex::new(BenchStepState::default()));
    let launch_instant = std::time::Instant::now();

    let hook_engine = engine.clone();
    let hook_bench = bench_state.clone();
    let hook_base = base_url;
    let hook_prof = default_profile.id;
    let startup_hook: StartupUiHook = Arc::new(move || {
        let mut tick = BenchOrchestratorTask::new(
            hook_engine.clone(),
            hook_bench.clone(),
            launch_instant,
            hook_base.clone(),
            hook_prof,
        );
        let _ = post_delayed_task(ThreadId::UI, Some(&mut tick), 80);

        let mut watchdog = E2eCloseAllTask::new(hook_engine.clone());
        let _ = post_delayed_task(ThreadId::UI, Some(&mut watchdog), 20_000);
    });

    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let argv0 = CString::new("banyux-browser-bench").map_err(|e| e.to_string())?;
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
        cache_path: CefString::from(default_profile.directory.as_str()),
        resources_dir_path: CefString::from(cef_dir.to_string_lossy().as_ref()),
        locales_dir_path: CefString::from(locales_dir.to_string_lossy().as_ref()),
        log_severity: LogSeverity::WARNING,
        ..Default::default()
    };

    let mut cef_app = BanyuxCefApp::new(
        engine.clone(),
        default_profile.id,
        false,
        "banyux://newtab".to_string(),
        None,
        Some(startup_hook),
    );

    let init_rc = initialize(
        Some(&main_args),
        Some(&settings),
        Some(&mut cef_app),
        std::ptr::null_mut(),
    );
    if init_rc != 1 {
        stop_srv.store(true, Ordering::Relaxed);
        let _ = srv_handle.join();
        core.shutdown();
        return Err(format!("CefInitialize failed (rc={init_rc})"));
    }

    run_message_loop();
    engine.release_all_cef_refs();
    drop(cef_app);
    shutdown();

    stop_srv.store(true, Ordering::Relaxed);
    let _ = srv_handle.join();

    let report = bench_state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .report
        .clone();
    core.shutdown();
    Ok(report)
}
