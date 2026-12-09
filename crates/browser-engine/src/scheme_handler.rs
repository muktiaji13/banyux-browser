// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Mukutist

use crate::window_manager::EngineContext;
use browser_ui::router::{UiRequest, UiResponse};
use cef::*;
use std::os::raw::c_int;
use std::sync::{Arc, Mutex};

pub const BANYUX_SCHEME_OPTIONS: i32 = (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_STANDARD
    as i32)
    | (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_SECURE as i32)
    | (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_DISPLAY_ISOLATED as i32)
    | (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_CORS_ENABLED as i32)
    | (sys::cef_scheme_options_t::CEF_SCHEME_OPTION_FETCH_ENABLED as i32);

struct ResponseBuffer {
    response: Option<UiResponse>,
    cursor: usize,
}

pub fn resolve_effective_frame_origin(
    is_main_frame: bool,
    is_main_frame_navigation: bool,
    origin_header: Option<&str>,
    current_frame_url: Option<&str>,
    parent_frame_url: Option<&str>,
) -> Option<String> {
    if let Some(orig) = origin_header {
        let trimmed = orig.trim();
        if !trimmed.is_empty() && trimmed != "null" {
            return Some(trimmed.to_string());
        }
    }

    if !is_main_frame {
        return parent_frame_url
            .or(current_frame_url)
            .map(str::to_string)
            .or_else(|| Some("subframe://untrusted".to_string()));
    }

    if is_main_frame_navigation {
        return None;
    }

    current_frame_url.map(str::to_string)
}

fn read_post_data_bytes(req: &Request) -> Vec<u8> {
    let Some(post_data) = req.post_data() else {
        return Vec::new();
    };
    let count = post_data.element_count();
    if count == 0 || count > 16 {
        return Vec::new();
    }
    let mut elements: Vec<Option<PostDataElement>> = vec![None; count];
    post_data.elements(Some(&mut elements));

    let mut total = Vec::new();
    for elem in elements.into_iter().flatten() {
        if elem.get_type() != PostdataelementType::BYTES {
            continue;
        }
        let len = elem.bytes_count();
        if len == 0 || total.len().saturating_add(len) > 512 * 1024 {
            continue;
        }
        let mut buf = vec![0u8; len];
        let copied = elem.bytes(len, buf.as_mut_ptr());
        buf.truncate(copied);
        total.extend_from_slice(&buf);
    }
    total
}

wrap_resource_handler! {
    pub struct BanyuxResourceHandler {
        engine: Arc<EngineContext>,
        profile_id: i64,
        is_private: bool,
        is_main_frame: bool,
        current_frame_url: Option<String>,
        parent_frame_url: Option<String>,
        buf: Arc<Mutex<ResponseBuffer>>,
    }

    impl ResourceHandler {
        fn open(
            &self,
            request: Option<&mut Request>,
            handle_request: Option<&mut c_int>,
            _callback: Option<&mut Callback>,
        ) -> c_int {
            if let Some(hr) = handle_request {
                *hr = 1;
            }
            let Some(req) = request else {
                return 0;
            };

            let method = CefString::from(&req.method()).to_string();
            let url = CefString::from(&req.url()).to_string();
            let referrer_raw = CefString::from(&req.referrer_url()).to_string();
            let referrer = if referrer_raw.is_empty() {
                None
            } else {
                Some(referrer_raw)
            };

            let tok_hdr = CefString::from("X-Banyux-Token");
            let tok_val = CefString::from(&req.header_by_name(Some(&tok_hdr))).to_string();
            let x_banyux_token = if tok_val.is_empty() {
                None
            } else {
                Some(tok_val)
            };

            let origin_hdr = CefString::from("Origin");
            let origin_val = CefString::from(&req.header_by_name(Some(&origin_hdr))).to_string();
            let origin_opt = if origin_val.is_empty() {
                None
            } else {
                Some(origin_val.as_str())
            };

            let rt = *req.resource_type().as_ref();
            let is_main_frame_nav = self.is_main_frame
                && (rt == sys::cef_resource_type_t::RT_MAIN_FRAME
                    || rt == sys::cef_resource_type_t::RT_NAVIGATION_PRELOAD_MAIN_FRAME);

            let effective_frame_origin = resolve_effective_frame_origin(
                self.is_main_frame,
                is_main_frame_nav,
                origin_opt,
                self.current_frame_url.as_deref(),
                self.parent_frame_url.as_deref(),
            );

            let body = read_post_data_bytes(req);

            let ui_resp = self.engine.router.handle(UiRequest {
                method,
                url: url.clone(),
                profile_id: self.profile_id,
                is_private: self.is_private,
                frame_origin: effective_frame_origin,
                referrer,
                x_banyux_token,
                body,
            });
            self.engine.record_event(&format!(
                "SCHEME_SERVED:priv={}:status={}:{url}",
                self.is_private, ui_resp.status_code
            ));

            let mut guard = self.buf.lock().unwrap_or_else(|e| e.into_inner());
            guard.response = Some(ui_resp);
            guard.cursor = 0;
            1
        }

        fn response_headers(
            &self,
            response: Option<&mut Response>,
            response_length: Option<&mut i64>,
            _redirect_url: Option<&mut CefString>,
        ) {
            let guard = self.buf.lock().unwrap_or_else(|e| e.into_inner());
            let Some(ui_resp) = &guard.response else {
                if let Some(len) = response_length {
                    *len = 0;
                }
                return;
            };

            if let Some(resp) = response {
                resp.set_status(i32::from(ui_resp.status_code));
                resp.set_status_text(Some(&CefString::from(ui_resp.status_text)));
                resp.set_mime_type(Some(&CefString::from(ui_resp.mime_type)));
                resp.set_charset(Some(&CefString::from("utf-8")));
                for (k, v) in &ui_resp.headers {
                    resp.set_header_by_name(
                        Some(&CefString::from(k.as_str())),
                        Some(&CefString::from(v.as_str())),
                        1,
                    );
                }
            }
            if let Some(len) = response_length {
                *len = ui_resp.body.len() as i64;
            }
        }

        #[allow(clippy::not_unsafe_ptr_arg_deref)]
        fn read(
            &self,
            data_out: *mut u8,
            bytes_to_read: c_int,
            bytes_read: Option<&mut c_int>,
            _callback: Option<&mut ResourceReadCallback>,
        ) -> c_int {
            if data_out.is_null() || bytes_to_read <= 0 {
                if let Some(br) = bytes_read {
                    *br = 0;
                }
                return 0;
            }

            let mut guard = self.buf.lock().unwrap_or_else(|e| e.into_inner());
            let Some(ui_resp) = &guard.response else {
                if let Some(br) = bytes_read {
                    *br = 0;
                }
                return 0;
            };

            if guard.cursor >= ui_resp.body.len() {
                if let Some(br) = bytes_read {
                    *br = 0;
                }
                return 0;
            }

            let remaining = ui_resp.body.len() - guard.cursor;
            let to_copy = remaining.min(bytes_to_read as usize);
            let src_slice = &ui_resp.body[guard.cursor..guard.cursor + to_copy];

            // SAFETY: CEF guarantees `data_out` points to a writable buffer of at least `bytes_to_read` bytes.
            unsafe {
                std::ptr::copy_nonoverlapping(src_slice.as_ptr(), data_out, to_copy);
            }
            guard.cursor += to_copy;

            if let Some(br) = bytes_read {
                *br = to_copy as c_int;
            }
            1
        }
    }
}

wrap_scheme_handler_factory! {
    pub struct BanyuxSchemeHandlerFactory {
        engine: Arc<EngineContext>,
        fallback_profile_id: i64,
        fallback_is_private: bool,
    }

    impl SchemeHandlerFactory {
        fn create(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _scheme_name: Option<&CefString>,
            _request: Option<&mut Request>,
        ) -> Option<ResourceHandler> {
            let (profile_id, is_private) = browser
                .and_then(|b| self.engine.lookup_browser_scope(b.identifier()))
                .unwrap_or((self.fallback_profile_id, self.fallback_is_private));

            let (is_main_frame, current_frame_url, parent_frame_url) = match frame {
                Some(f) => {
                    let is_main = f.is_main() != 0;
                    let cur = Some(CefString::from(&f.url()).to_string()).filter(|u| !u.is_empty());
                    let par = if !is_main {
                        f.parent()
                            .map(|pf| CefString::from(&pf.url()).to_string())
                            .filter(|u| !u.is_empty())
                    } else {
                        None
                    };
                    (is_main, cur, par)
                }
                None => (true, None, None),
            };

            Some(BanyuxResourceHandler::new(
                self.engine.clone(),
                profile_id,
                is_private,
                is_main_frame,
                current_frame_url,
                parent_frame_url,
                Arc::new(Mutex::new(ResponseBuffer {
                    response: None,
                    cursor: 0,
                })),
            ))
        }
    }
}

pub fn register_banyux_scheme_on_context(
    context: &RequestContext,
    engine: Arc<EngineContext>,
    profile_id: i64,
    is_private: bool,
) {
    let scheme = CefString::from("banyux");
    let mut factory = BanyuxSchemeHandlerFactory::new(engine, profile_id, is_private);
    let _ = context.register_scheme_handler_factory(Some(&scheme), None, Some(&mut factory));
}
