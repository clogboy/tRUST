// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT
//
// tRUST: modified. Added content blocking and redirect stand-ins (load_web_resource), toolbar state
// (title, load status, history, security, blocked count) and popup refusal.
// Frame handling is unchanged from Slint's example.

use slint::ComponentHandle;
use std::rc::Rc;

use crate::{MyApp, WebviewLogic, privacy::PagePrivacy, webview::SlintServoAdapter};
use servo::{
    CreateNewWebViewRequest, LoadStatus, WebResourceLoad, WebResourceResponse, WebView,
    WebViewDelegate,
};
use trust_privacy::Verdict;

/// Servo delegate for handling browser engine callbacks.
///
/// `AppDelegate` implements Servo's `WebViewDelegate` trait to receive notifications
/// about rendering events. It acts as a bridge, forwarding Servo's frame updates to
/// the Slint UI for display.
///
/// # Lifecycle
///
/// The delegate holds a weak reference to the Slint app to avoid circular references.
/// If the app is dropped, frame updates are silently ignored.
pub struct AppDelegate {
    /// Weak reference to the Slint application
    app: slint::Weak<MyApp>,
    /// Reference to the Slint-Servo adapter for state access
    adapter: Rc<SlintServoAdapter>,
    /// tRUST: filter engine and blocked count.
    privacy: Rc<PagePrivacy>,
}

impl AppDelegate {
    /// Creates a new delegate instance.
    pub fn new(app: &MyApp, adapter: Rc<SlintServoAdapter>, privacy: Rc<PagePrivacy>) -> Self {
        Self { app: app.as_weak(), adapter, privacy }
    }

    /// tRUST: copy the page state into the toolbar.
    fn update_toolbar(&self, webview: &WebView) {
        let Some(app) = self.app.upgrade() else { return };
        let url = webview.url();
        app.set_security(match url.as_ref().map(|u| u.scheme()) {
            Some("https") => 1,
            Some("http") => 2,
            _ => 0,
        });
        app.set_can_go_back(webview.can_go_back());
        app.set_can_go_forward(webview.can_go_forward());
        app.set_blocked(self.privacy.blocked() as i32);
        app.set_shields_enabled(url.map(|u| self.privacy.is_enabled_for(&u)).unwrap_or(true));
    }
}

impl WebViewDelegate for AppDelegate {
    /// Called by Servo when a new frame is ready to be displayed.
    /// Triggers painting and updates the Slint UI with the new frame.
    fn notify_new_frame_ready(&self, webview: WebView) {
        webview.paint();
        if let Some(app) = self.app.upgrade() {
            self.adapter.update_web_content_with_latest_frame(&app);
        }
    }

    fn notify_url_changed(&self, webview: WebView, url: url::Url) {
        if let Some(app) = self.app.upgrade() {
            app.global::<WebviewLogic>().set_current_url(url.to_string().into());
        }
        self.update_toolbar(&webview);
    }

    fn notify_page_title_changed(&self, _webview: WebView, title: Option<String>) {
        if let Some(app) = self.app.upgrade() {
            app.set_page_title(title.unwrap_or_default().into());
        }
    }

    fn notify_load_status_changed(&self, webview: WebView, status: LoadStatus) {
        if status == LoadStatus::Started {
            self.privacy.reset_count();
        }
        if let Some(app) = self.app.upgrade() {
            app.set_loading(status != LoadStatus::Complete);
        }
        self.update_toolbar(&webview);
    }

    /// tRUST: popups are refused (no window.open() spam, no tab-under tricks).
    /// Not building a WebView from the request is how Servo 0.7 refuses it.
    fn request_create_new(&self, _parent: WebView, _request: CreateNewWebViewRequest) {
        log::info!("blocked a popup");
    }

    /// tRUST: every request of the page passes here first.
    /// THREAD: UI thread (temporary, see crate::privacy).
    fn load_web_resource(&self, webview: WebView, load: WebResourceLoad) {
        // Top-level navigations are not blocked yet (roadmap: strict blocking page).
        if load.request().is_for_main_frame {
            return;
        }
        let url = load.request().url.clone();
        let method = load.request().method.to_string();
        match self.privacy.check(&url, webview.url().as_ref(), &method) {
            Verdict::Allow => return,
            Verdict::Block => {
                log::debug!("blocked {url}");
                load.intercept(WebResourceResponse::new(url)).cancel();
            }
            Verdict::Redirect { mime, body } => {
                // Answer with the neutral stand-in, so pages that wait for this
                // resource keep working; nothing reaches the original server.
                log::debug!("replaced {url} with a {mime} stand-in");
                let mut headers = http::HeaderMap::new();
                if let Ok(value) = http::HeaderValue::from_str(&mime) {
                    headers.insert(http::header::CONTENT_TYPE, value);
                }
                let mut response = load.intercept(WebResourceResponse::new(url).headers(headers));
                response.send_body_data(body);
                response.finish();
            }
        }
        self.update_toolbar(&webview);
    }
}
