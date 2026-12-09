// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist
//
// Minimal zero-SQLite CEF3 subprocess helper for BANYUX Browser.
// Executes sandboxed Renderer, GPU, Network, Utility, and Zygote processes.

use cef::*;
use std::os::raw::{c_char, c_int};
use std::process::ExitCode;
use std::sync::atomic::{AtomicI32, AtomicPtr, Ordering};

static RAW_ARGC: AtomicI32 = AtomicI32::new(0);
static RAW_ARGV: AtomicPtr<*mut c_char> = AtomicPtr::new(std::ptr::null_mut());

// Pass the real kernel stack `argv` to `CefExecuteProcess` so Chromium's
// `SetProcessTitleFromCommandLine` updates `/proc/<pid>/cmdline` (`--type=renderer`)
// when forking sandboxed children from the Linux zygote.
#[cfg(target_os = "linux")]
#[used]
#[link_section = ".init_array"]
static CAPTURE_KERNEL_ARGV: extern "C" fn(c_int, *mut *mut c_char, *mut *mut c_char) = {
    extern "C" fn init(argc: c_int, argv: *mut *mut c_char, _envp: *mut *mut c_char) {
        RAW_ARGC.store(argc, Ordering::Relaxed);
        RAW_ARGV.store(argv, Ordering::Relaxed);
    }
    init
};

const BANYUX_SCHEME_OPTIONS: i32 = (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_STANDARD as i32)
    | (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_SECURE as i32)
    | (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_DISPLAY_ISOLATED as i32)
    | (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_CORS_ENABLED as i32)
    | (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_FETCH_ENABLED as i32);

wrap_app! {
    struct HelperCefApp {}

    impl App {
        fn on_register_custom_schemes(&self, registrar: Option<&mut SchemeRegistrar>) {
            if let Some(reg) = registrar {
                let scheme = CefString::from("banyux");
                let _ = reg.add_custom_scheme(Some(&scheme), BANYUX_SCHEME_OPTIONS);
            }
        }
    }
}

fn main() -> ExitCode {
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let mut app = HelperCefApp::new();
    let raw_argc = RAW_ARGC.load(Ordering::Relaxed);
    let raw_argv = RAW_ARGV.load(Ordering::Relaxed);

    let code = if raw_argc > 0 && !raw_argv.is_null() {
        let main_args = MainArgs {
            argc: raw_argc,
            argv: raw_argv,
        };
        execute_process(Some(&main_args), Some(&mut app), std::ptr::null_mut())
    } else {
        let fallback_args = args::Args::new();
        execute_process(
            Some(fallback_args.as_main_args()),
            Some(&mut app),
            std::ptr::null_mut(),
        )
    };

    if code >= 0 {
        ExitCode::from(u8::try_from(code).unwrap_or(1))
    } else {
        ExitCode::from(1)
    }
}
