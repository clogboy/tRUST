//! Two webviews in one window, drawn by Servo on the GPU:
//!
//! ```text
//! +--------------------------------------------+
//! | chrome: ui/index.html (CHROME_HEIGHT px)   |  <- the HTML UI
//! +--------------------------------------------+
//! | content: the web page                      |  <- blocked by Shields
//! +--------------------------------------------+
//! ```
//!
//! The UI talks to us through `https://trust.ipc/?msg=...` requests, which we
//! intercept here (see `trust-protocol`). Web pages can never reach it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use http::header::{HeaderValue, ACCESS_CONTROL_ALLOW_ORIGIN, CONTENT_TYPE};
use http::HeaderMap;
use servo::{
    // SERVO-API: names as of the Servo revision pinned in Cargo.lock.
    LoadStatus, RenderingContext, Servo, WebResourceLoad, WebResourceResponse, WebView,
    WebViewBuilder, WebViewDelegate, WindowRenderingContext,
};
use servo::webrender_api::units::{DevicePoint, DeviceRect};
use trust_privacy::Shields;
use trust_protocol::{Command, Event, TabState, CHROME_HEIGHT, IPC_HOST};
use url::Url;
use winit::window::Window;

use crate::Config;

/// Which webview an input event belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pane {
    Chrome,
    Content,
}

pub struct Browser {
    pub window: Window,
    pub servo: Servo,
    pub rendering_context: Rc<WindowRenderingContext>,
    chrome: RefCell<Option<WebView>>,
    content: RefCell<Option<WebView>>,
    shields: RefCell<Shields>,
    blocked_on_page: Cell<u32>,
    loading: Cell<bool>,
    /// Commands from the UI, run after Servo returns control (no re-entrancy).
    pending: RefCell<Vec<Command>>,
    pub focused: Cell<Pane>,
}

impl Browser {
    pub fn new(
        window: Window,
        servo: Servo,
        rendering_context: Rc<WindowRenderingContext>,
        shields: Shields,
    ) -> Rc<Self> {
        Rc::new(Self {
            window,
            servo,
            rendering_context,
            chrome: RefCell::new(None),
            content: RefCell::new(None),
            shields: RefCell::new(shields),
            blocked_on_page: Cell::new(0),
            loading: Cell::new(false),
            pending: RefCell::new(Vec::new()),
            focused: Cell::new(Pane::Content),
        })
    }

    /// Create both webviews. Separate from `new` because the delegate is `self`.
    pub fn open(self: &Rc<Self>, config: &Config) {
        let mut ui_url = Url::from_file_path(config.ui_dir.join("index.html"))
            .expect("ui dir is absolute");
        // Tells ui/js/bridge.js to talk to the real engine instead of the mock.
        ui_url.set_query(Some("host=trust"));
        let scale = euclid::Scale::new(self.window.scale_factor() as f32);

        // SERVO-API: WebViewBuilder / show.
        let chrome = WebViewBuilder::new(&self.servo, self.rendering_context.clone())
            .url(ui_url)
            .hidpi_scale_factor(scale)
            .delegate(self.clone())
            .build();
        let content = WebViewBuilder::new(&self.servo, self.rendering_context.clone())
            .url(config.start_url.clone())
            .hidpi_scale_factor(scale)
            .delegate(self.clone())
            .build();
        chrome.show(false);
        content.show(false);
        content.focus();

        *self.chrome.borrow_mut() = Some(chrome);
        *self.content.borrow_mut() = Some(content);
        self.layout();
    }

    pub fn chrome(&self) -> Option<WebView> {
        self.chrome.borrow().clone()
    }

    pub fn content(&self) -> Option<WebView> {
        self.content.borrow().clone()
    }

    pub fn webview(&self, pane: Pane) -> Option<WebView> {
        match pane {
            Pane::Chrome => self.chrome(),
            Pane::Content => self.content(),
        }
    }

    /// Toolbar height in physical pixels.
    pub fn chrome_height(&self) -> f32 {
        CHROME_HEIGHT * self.window.scale_factor() as f32
    }

    /// Which pane a window point is over, and the point relative to that pane.
    pub fn hit_test(&self, x: f64, y: f64) -> (Pane, DevicePoint) {
        let h = self.chrome_height() as f64;
        if y < h {
            (Pane::Chrome, DevicePoint::new(x as f32, y as f32))
        } else {
            (Pane::Content, DevicePoint::new(x as f32, (y - h) as f32))
        }
    }

    /// Size both webviews to the window.
    pub fn layout(&self) {
        let size = self.window.inner_size();
        let (w, h) = (size.width as f32, size.height as f32);
        let ch = self.chrome_height().min(h);
        // SERVO-API: resize + move_resize.
        self.rendering_context.resize(size);
        if let Some(chrome) = self.chrome() {
            chrome.move_resize(DeviceRect::new(DevicePoint::new(0., 0.), DevicePoint::new(w, ch)));
        }
        if let Some(content) = self.content() {
            content.move_resize(DeviceRect::new(DevicePoint::new(0., ch), DevicePoint::new(w, h)));
        }
        self.window.request_redraw();
    }

    pub fn paint(&self) {
        // SERVO-API: painting one webview composites every visible webview of
        // this rendering context; then swap buffers.
        if let Some(content) = self.content() {
            content.paint();
        }
        self.rendering_context.present();
    }

    /// Run UI commands queued by `load_web_resource`. Called from the event
    /// loop after `servo.spin_event_loop()`.
    pub fn run_pending_commands(&self) {
        let commands: Vec<Command> = self.pending.borrow_mut().drain(..).collect();
        for command in commands {
            self.execute(command);
        }
    }

    fn execute(&self, command: Command) {
        let Some(content) = self.content() else { return };
        // SERVO-API: navigation methods on WebView.
        match command {
            Command::Ready => {}
            Command::Navigate { input } => {
                content.load(trust_privacy::resolve_input(&input));
                self.focus(Pane::Content);
            }
            Command::Back => {
                content.go_back(1);
            }
            Command::Forward => {
                content.go_forward(1);
            }
            Command::Reload => content.reload(),
            Command::Stop => {} // TODO: Servo has no stop() yet at time of writing.
            Command::SetShieldsForSite { enabled } => {
                if let Some(url) = content.url() {
                    self.shields.borrow_mut().set_enabled_for(&url, enabled);
                    content.reload();
                }
            }
        }
        self.push_state();
    }

    pub fn focus(&self, pane: Pane) {
        self.focused.set(pane);
        if let Some(webview) = self.webview(pane) {
            webview.focus(); // SERVO-API
        }
    }

    /// Ask the UI to put the cursor in the address bar (Ctrl+L).
    pub fn focus_address_bar(&self) {
        self.focus(Pane::Chrome);
        self.run_in_ui("window.trust && window.trust.focusAddressBar()");
    }

    fn state(&self) -> TabState {
        let Some(content) = self.content() else { return TabState::default() };
        let url = content.url();
        TabState {
            url: url.as_ref().map(Url::to_string).unwrap_or_default(),
            title: content.page_title().unwrap_or_default(),
            loading: self.loading.get(),
            can_go_back: content.can_go_back(),
            can_go_forward: content.can_go_forward(),
            blocked: self.blocked_on_page.get(),
            shields_enabled: url.map(|u| self.shields.borrow().is_enabled_for(&u)).unwrap_or(true),
        }
    }

    /// Send the current state to the UI.
    pub fn push_state(&self) {
        let json = Event::State(self.state()).to_json();
        self.run_in_ui(&format!("window.trust && window.trust.receive({json})"));
    }

    fn run_in_ui(&self, script: &str) {
        if let Some(chrome) = self.chrome() {
            // SERVO-API: evaluate_javascript(script, callback).
            chrome.evaluate_javascript(script.to_owned(), |result| {
                if let Err(e) = result {
                    log::debug!("UI script failed: {e:?}");
                }
            });
        }
    }

    fn is(&self, pane: Pane, webview: &WebView) -> bool {
        self.webview(pane).is_some_and(|w| w.id() == webview.id())
    }

    fn answer_ipc(&self, load: WebResourceLoad, status: u16, body: &str) {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        // The UI runs from file://, so the reply must allow any origin. Safe
        // because only the UI webview is ever answered with 200.
        headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
        let url = load.request().url.clone();
        // SERVO-API: intercepting a load with our own response.
        let response = WebResourceResponse::new(url).headers(headers).status_code(status);
        let mut intercepted = load.intercept(response);
        intercepted.send_body_data(body.as_bytes().to_vec());
        intercepted.finish();
    }
}

// SERVO-API: every method here is a WebViewDelegate callback; check names and
// signatures against `components/servo/webview_delegate.rs` of the pinned rev.
impl WebViewDelegate for Browser {
    fn notify_new_frame_ready(&self, _webview: WebView) {
        self.window.request_redraw();
    }

    fn notify_url_changed(&self, webview: WebView, _url: Url) {
        if self.is(Pane::Content, &webview) {
            self.blocked_on_page.set(0);
            self.push_state();
        }
    }

    fn notify_page_title_changed(&self, webview: WebView, title: Option<String>) {
        if self.is(Pane::Content, &webview) {
            self.window.set_title(&match title {
                Some(t) if !t.is_empty() => format!("{t} - tRUST"),
                _ => "tRUST".to_owned(),
            });
            self.push_state();
        }
    }

    fn notify_load_status_changed(&self, webview: WebView, status: LoadStatus) {
        if self.is(Pane::Chrome, &webview) {
            if status == LoadStatus::Complete {
                self.push_state(); // UI is ready to receive state.
            }
            return;
        }
        if status == LoadStatus::Started {
            self.blocked_on_page.set(0);
        }
        self.loading.set(status != LoadStatus::Complete);
        self.push_state();
    }

    /// Popups are refused: no window.open() spam, no tab-under tricks.
    fn request_open_auxiliary_webview(&self, _parent: WebView) -> Option<WebView> {
        log::info!("blocked a popup");
        None
    }

    /// Every network request of both webviews passes here first.
    fn load_web_resource(&self, webview: WebView, load: WebResourceLoad) {
        let url = load.request().url.clone();

        // 1. IPC from the UI.
        if url.host_str() == Some(IPC_HOST) {
            if !self.is(Pane::Chrome, &webview) {
                log::warn!("page tried to reach the browser IPC: refused");
                self.answer_ipc(load, 403, r#"{"ok":false,"error":"forbidden"}"#);
                return;
            }
            let msg = url
                .query_pairs()
                .find(|(k, _)| k == "msg")
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default();
            match Command::from_json(&msg) {
                Ok(command) => {
                    self.pending.borrow_mut().push(command);
                    self.servo_wake();
                    self.answer_ipc(load, 200, r#"{"ok":true}"#);
                }
                Err(e) => self.answer_ipc(load, 400, &format!(r#"{{"ok":false,"error":{:?}}}"#, e.to_string())),
            }
            return;
        }

        // 2. The UI's own files load untouched.
        if self.is(Pane::Chrome, &webview) {
            return;
        }

        // 3. Content blocking for the page. Top-level navigations are not
        // blocked yet (see README roadmap: strict blocking page).
        if load.request().is_for_main_frame {
            return;
        }
        let page = webview.url();
        if self.shields.borrow().should_block(&url, page.as_ref(), false) {
            log::debug!("blocked {url}");
            self.blocked_on_page.set(self.blocked_on_page.get() + 1);
            load.intercept(WebResourceResponse::new(url)).cancel();
            self.push_state();
        }
    }
}

impl Browser {
    /// Make sure queued commands run soon even if Servo is idle.
    fn servo_wake(&self) {
        self.window.request_redraw();
    }
}
