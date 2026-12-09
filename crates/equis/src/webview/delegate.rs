// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT
//
// Equis: modified. Added content blocking and redirect stand-ins (load_web_resource), toolbar state
// (title, load status, history, security, blocked count, zoom), tabs (only the active tab paints
// and drives the toolbar; pop-ups open as tabs right after user activation, else are refused).
// Frame handling is otherwise unchanged from Slint's example.

use slint::ComponentHandle;
use std::rc::Rc;
use std::time::Duration;

use crate::{MyApp, WebviewLogic, privacy::PagePrivacy, tabs, webview::SlintServoAdapter};
use equis_privacy::Verdict;
use servo::{
    CreateNewWebViewRequest, LoadStatus, WebResourceLoad, WebResourceResponse, WebView,
    WebViewDelegate,
};

/// Equis: a pop-up is allowed only this soon after a click or key press in the page.
const POPUP_ACTIVATION_WINDOW: Duration = Duration::from_secs(1);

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
    /// Equis: filter engine and blocked count.
    privacy: Rc<PagePrivacy>,
}

impl AppDelegate {
    /// Creates a new delegate instance.
    pub fn new(app: &MyApp, adapter: Rc<SlintServoAdapter>, privacy: Rc<PagePrivacy>) -> Self {
        Self { app: app.as_weak(), adapter, privacy }
    }

    pub fn privacy(&self) -> &Rc<PagePrivacy> {
        &self.privacy
    }

    /// Equis: copy the page state into the toolbar.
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
        app.set_blocked(self.privacy.blocked(webview.id()) as i32);
        app.set_shields_enabled(url.map(|u| self.privacy.is_enabled_for(&u)).unwrap_or(true));
    }

    /// Equis: show everything of `webview` (a tab just became active).
    pub fn show_state(&self, webview: &WebView) {
        let Some(app) = self.app.upgrade() else { return };
        let url = webview.url().map(|u| u.to_string()).unwrap_or_default();
        app.global::<WebviewLogic>().set_current_url(url.into());
        app.set_page_title(webview.page_title().unwrap_or_default().into());
        app.set_loading(webview.load_status() != LoadStatus::Complete);
        app.set_zoom_percent((webview.page_zoom() * 100.0).round() as i32);
        self.update_toolbar(webview);
    }
}

impl WebViewDelegate for AppDelegate {
    /// Called by Servo when a new frame is ready to be displayed.
    /// Triggers painting and updates the Slint UI with the new frame.
    fn notify_new_frame_ready(&self, webview: WebView) {
        // Equis: all tabs share one rendering context: only the active one paints.
        if !self.adapter.is_active(&webview) {
            return;
        }
        webview.paint();
        if let Some(app) = self.app.upgrade() {
            self.adapter.update_web_content_with_latest_frame(&app);
        }
    }

    fn notify_url_changed(&self, webview: WebView, url: url::Url) {
        if self.adapter.is_active(&webview) {
            if let Some(app) = self.app.upgrade() {
                app.global::<WebviewLogic>().set_current_url(url.to_string().into());
            }
            self.update_toolbar(&webview);
        }
        tabs::refresh(&self.app, &self.adapter);
    }

    fn notify_page_title_changed(&self, webview: WebView, title: Option<String>) {
        if self.adapter.is_active(&webview) {
            if let Some(app) = self.app.upgrade() {
                app.set_page_title(title.unwrap_or_default().into());
            }
        }
        tabs::refresh(&self.app, &self.adapter);
    }

    fn notify_load_status_changed(&self, webview: WebView, status: LoadStatus) {
        if status == LoadStatus::Started {
            self.privacy.reset_count(webview.id());
        }
        if self.adapter.is_active(&webview) {
            if let Some(app) = self.app.upgrade() {
                app.set_loading(status != LoadStatus::Complete);
            }
            self.update_toolbar(&webview);
        }
        tabs::refresh(&self.app, &self.adapter);
    }

    /// Equis: `window.open()` and `target=_blank` open as a new tab, but only
    /// right after a click or key press in the page (user activation, as other
    /// browsers require); pop-ups without one are refused. Not building a
    /// WebView from the request is how Servo 0.7 refuses it.
    fn request_create_new(&self, _parent: WebView, request: CreateNewWebViewRequest) {
        if !self.adapter.recently_activated(POPUP_ACTIVATION_WINDOW) {
            log::info!("blocked a pop-up (no user activation)");
            return;
        }
        let (Some(context), Some(delegate)) =
            (self.adapter.rendering_context(), self.adapter.delegate())
        else {
            return;
        };
        let webview = request.builder(context).delegate(delegate).build();
        tabs::adopt(&self.app, &self.adapter, webview);
    }

    /// Equis: the page closed itself (`window.close()`): close its tab.
    fn notify_closed(&self, webview: WebView) {
        if let Some(index) = self.adapter.index_of(&webview) {
            tabs::close(&self.app, &self.adapter, index);
        }
    }

    /// Equis: every request of the page passes here first.
    /// THREAD: UI thread (temporary, see crate::privacy).
    fn load_web_resource(&self, webview: WebView, load: WebResourceLoad) {
        // Top-level navigations are not blocked yet (roadmap: strict blocking page).
        if load.request().is_for_main_frame {
            return;
        }
        let url = load.request().url.clone();
        let method = load.request().method.to_string();
        match self.privacy.check(webview.id(), &url, webview.url().as_ref(), &method) {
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
        if self.adapter.is_active(&webview) {
            self.update_toolbar(&webview);
        }
    }
}
