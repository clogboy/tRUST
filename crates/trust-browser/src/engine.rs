//! Servo, rendered offscreen and shown as the `page` image of the Slint window.
//!
//! Frames must reach Slint zero-copy: Servo's GL texture shared with Slint's
//! wgpu renderer on the GPU (Linux: Vulkan external memory; Windows: D3D11
//! shared handle -> D3D12), ported from slint-ui/slint examples/servo. See
//! CLAUDE.md, "Frames". NOT YET PORTED.
//!
//! What `present_frame` does now is the FALLBACK, kept for machines without a
//! usable GPU (Codespaces): read the pixels back and hand them to Slint as an
//! image, a GPU->CPU->GPU copy per frame.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use anyhow::Result;
use dpi::PhysicalSize;
use euclid::Scale;
use servo::webrender_api::units::{DeviceIntRect, DevicePoint};
use servo::{
    // SERVO-API: names as of the Servo revision pinned in Cargo.lock.
    EventLoopWaker, InputEvent, LoadStatus, RenderingContext, Servo, ServoBuilder,
    SoftwareRenderingContext, WebResourceLoad, WebResourceResponse, WebView, WebViewBuilder,
    WebViewDelegate,
};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use trust_privacy::Shields;
use url::Url;

use crate::BrowserWindow;

thread_local! {
    /// The engine, for Servo's waker (see `Waker::wake`). UI thread only.
    pub static ENGINE: RefCell<Option<Rc<Engine>>> = const { RefCell::new(None) };
}

/// Servo calls `wake` from its own threads when it has work for the UI
/// thread; we post a closure to Slint's event loop that spins Servo.
struct Waker;

// SERVO-API
impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(Waker)
    }
    fn wake(&self) {
        let _ = slint::invoke_from_event_loop(|| crate::app::with_engine(|engine| engine.spin()));
    }
}

pub struct Engine {
    servo: Servo,
    rendering_context: Rc<SoftwareRenderingContext>,
    webview: RefCell<Option<WebView>>,
    ui: slint::Weak<BrowserWindow>,
    shields: RefCell<Shields>,
    blocked: Cell<u32>,
    loading: Cell<bool>,
    frame_ready: Cell<bool>,
    size: Cell<PhysicalSize<u32>>,
}

impl Engine {
    pub fn new(ui: &BrowserWindow, shields: Shields) -> Result<Rc<Self>> {
        let scale = ui.window().scale_factor();
        let mut size = physical(ui.get_page_width(), ui.get_page_height(), scale);
        if size.width == 0 || size.height == 0 {
            size = PhysicalSize::new(1280, 752);
        }

        // SERVO-API: an offscreen GL context (Mesa/ANGLE software or GPU).
        let rendering_context = Rc::new(
            SoftwareRenderingContext::new(size)
                .map_err(|e| anyhow::anyhow!("cannot create rendering context: {e:?}"))?,
        );
        // SERVO-API
        let servo = ServoBuilder::default().event_loop_waker(Box::new(Waker)).build();
        servo.setup_logging();

        let engine = Rc::new(Self {
            servo,
            rendering_context,
            webview: RefCell::new(None),
            ui: ui.as_weak(),
            shields: RefCell::new(shields),
            blocked: Cell::new(0),
            loading: Cell::new(false),
            frame_ready: Cell::new(false),
            size: Cell::new(size),
        });
        ENGINE.with(|slot| *slot.borrow_mut() = Some(engine.clone()));
        Ok(engine)
    }

    /// Create the page webview. Separate from `new` because the delegate is `self`.
    pub fn open(self: &Rc<Self>, url: Url) {
        // SERVO-API
        let webview = WebViewBuilder::new(&self.servo, self.rendering_context.clone())
            .url(url)
            .hidpi_scale_factor(Scale::new(self.scale()))
            .delegate(self.clone())
            .build();
        webview.focus();
        *self.webview.borrow_mut() = Some(webview);
    }

    fn webview(&self) -> Option<WebView> {
        self.webview.borrow().clone()
    }

    pub fn scale(&self) -> f32 {
        self.ui.upgrade().map(|ui| ui.window().scale_factor()).unwrap_or(1.0)
    }

    pub fn to_device(&self, x: f32, y: f32) -> DevicePoint {
        let s = self.scale();
        DevicePoint::new(x * s, y * s)
    }

    /// Let Servo do its work, then show a new frame if there is one.
    pub fn spin(&self) {
        self.servo.spin_event_loop(); // SERVO-API
        if self.frame_ready.take() {
            self.present_frame();
        }
    }

    /// Step 1 frame path: read pixels back, give them to Slint.
    fn present_frame(&self) {
        let Some(webview) = self.webview() else { return };
        webview.paint(); // SERVO-API
        let size = self.size.get();
        let rect = DeviceIntRect::from_size(euclid::size2(size.width as i32, size.height as i32));
        // SERVO-API: returns an image::RgbaImage, top row first.
        if let Some(pixels) = self.rendering_context.read_to_image(rect) {
            let (w, h) = pixels.dimensions();
            let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(pixels.as_raw(), w, h);
            if let Some(ui) = self.ui.upgrade() {
                ui.set_page(Image::from_rgba8(buffer));
            }
        }
    }

    /// The page area changed size (logical px).
    pub fn resize(&self, width: f32, height: f32) {
        let size = physical(width, height, self.scale());
        if size == self.size.get() || size.width == 0 || size.height == 0 {
            return;
        }
        self.size.set(size);
        self.rendering_context.resize(size); // SERVO-API
        if let Some(webview) = self.webview() {
            webview.resize(size); // SERVO-API
        }
    }

    pub fn send_input(&self, event: InputEvent) {
        if let Some(webview) = self.webview() {
            webview.notify_input_event(event); // SERVO-API
        }
    }

    // ---- toolbar actions (SERVO-API: navigation methods on WebView) ----

    pub fn navigate(&self, input: &str) {
        if let Some(webview) = self.webview() {
            webview.load(trust_privacy::resolve_input(input));
            webview.focus();
        }
    }

    pub fn go_back(&self) {
        if let Some(webview) = self.webview() {
            webview.go_back(1);
        }
    }

    pub fn go_forward(&self) {
        if let Some(webview) = self.webview() {
            webview.go_forward(1);
        }
    }

    pub fn reload(&self) {
        if let Some(webview) = self.webview() {
            webview.reload();
        }
    }

    pub fn stop(&self) {
        // TODO: no stop() in Servo's API at time of writing.
    }

    pub fn toggle_shields(&self) {
        let Some(webview) = self.webview() else { return };
        let Some(url) = webview.url() else { return };
        {
            let mut shields = self.shields.borrow_mut();
            let enabled = shields.is_enabled_for(&url);
            shields.set_enabled_for(&url, !enabled);
        }
        webview.reload();
        self.update_ui();
    }

    /// Copy the page state into the window's properties.
    fn update_ui(&self) {
        let (Some(ui), Some(webview)) = (self.ui.upgrade(), self.webview()) else { return };
        let url = webview.url();
        ui.set_url(url.as_ref().map(Url::as_str).unwrap_or("").into());
        ui.set_security(match url.as_ref().map(Url::scheme) {
            Some("https") => 1,
            Some("http") => 2,
            _ => 0,
        });
        ui.set_page_title(webview.page_title().unwrap_or_default().into());
        ui.set_loading(self.loading.get());
        ui.set_can_go_back(webview.can_go_back());
        ui.set_can_go_forward(webview.can_go_forward());
        ui.set_blocked(self.blocked.get() as i32);
        ui.set_shields_enabled(url.map(|u| self.shields.borrow().is_enabled_for(&u)).unwrap_or(true));
    }
}

fn physical(width: f32, height: f32, scale: f32) -> PhysicalSize<u32> {
    PhysicalSize::new((width * scale).round().max(0.0) as u32, (height * scale).round().max(0.0) as u32)
}

// SERVO-API: every method here is a WebViewDelegate callback; check names and
// signatures against `components/servo/webview_delegate.rs` of the pinned rev.
impl WebViewDelegate for Engine {
    fn notify_new_frame_ready(&self, _webview: WebView) {
        // Painted after spin_event_loop returns, in `spin`.
        self.frame_ready.set(true);
    }

    fn notify_url_changed(&self, _webview: WebView, _url: Url) {
        self.blocked.set(0);
        self.update_ui();
    }

    fn notify_page_title_changed(&self, _webview: WebView, _title: Option<String>) {
        self.update_ui();
    }

    fn notify_load_status_changed(&self, _webview: WebView, status: LoadStatus) {
        if status == LoadStatus::Started {
            self.blocked.set(0);
        }
        self.loading.set(status != LoadStatus::Complete);
        self.update_ui();
    }

    /// Popups are refused: no window.open() spam, no tab-under tricks.
    fn request_open_auxiliary_webview(&self, _parent: WebView) -> Option<WebView> {
        log::info!("blocked a popup");
        None
    }

    /// Every network request of the page passes here first.
    fn load_web_resource(&self, webview: WebView, load: WebResourceLoad) {
        // Top-level navigations are not blocked yet (roadmap: strict blocking page).
        if load.request().is_for_main_frame {
            return;
        }
        let url = load.request().url.clone();
        let page = webview.url();
        if self.shields.borrow().should_block(&url, page.as_ref(), false) {
            log::debug!("blocked {url}");
            self.blocked.set(self.blocked.get() + 1);
            load.intercept(WebResourceResponse::new(url)).cancel();
            self.update_ui();
        }
    }
}
