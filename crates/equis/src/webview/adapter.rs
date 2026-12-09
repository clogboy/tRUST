// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: MIT
//
// Equis: modified. Adds `shutdown` so Servo stops cleanly on exit, and tabs:
// several webviews on one rendering context, `webview()` being the active one
// (bookkeeping here, switching in crate::tabs); user activation for pop-ups.

use std::cell::{Ref, RefCell, RefMut};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use servo::{RenderingContext, Servo, WebView};

use super::AppDelegate;
use smol::channel::{Receiver, Sender};

use slint::ComponentHandle;

use slint::wgpu_30::wgpu;

use crate::{MyApp, WebviewLogic, webview::rendering_context::ServoRenderingAdapter};

/// Upgrades a weak reference to `SlintServoAdapter` to a strong reference.
///
/// # Arguments
///
/// * `weak_ref` - Weak reference to upgrade
///
/// # Panics
///
/// Panics if the adapter has been dropped (weak reference cannot be upgraded).
pub fn upgrade_adapter(weak_ref: &Weak<SlintServoAdapter>) -> Rc<SlintServoAdapter> {
    weak_ref.upgrade().expect("Failed to upgrade SlintServoAdapter")
}

/// Bridge between Slint UI and Servo browser engine.
///
/// `SlintServoAdapter` manages the lifecycle and communication between the Slint UI
/// framework and the Servo browser engine. It holds references to both systems and
/// facilitates bidirectional data flow.
///
/// # Responsibilities
///
/// - **State Management**: Holds Servo and WebView instances
/// - **Event Communication**: Manages async channels for event loop waking
/// - **Rendering Coordination**: Bridges Servo's framebuffer to Slint's display
/// - **Resource Management**: Manages WGPU device and queue (non-Android)
///
/// # Thread Safety
///
/// This type uses `RefCell` for interior mutability and is designed to be used
/// within a single-threaded context (Slint's main thread). Access is coordinated
/// via `Rc` reference counting.
pub struct SlintServoAdapter {
    /// Channel sender to wake the event loop
    waker_sender: Sender<()>,
    /// Channel receiver for event loop wake signals
    waker_receiver: Receiver<()>,
    inner: RefCell<SlintServoAdapterInner>,
}

/// Internal state for `SlintServoAdapter`.
///
/// Holds the WebView instance, rendering adapter, and platform-specific
/// GPU resources. Wrapped in `RefCell` for interior mutability.
pub struct SlintServoAdapterInner {
    servo: Option<Servo>,
    // Equis: one webview per tab, all on the same rendering context; only the
    // active one is shown and painted. `webview()` returns the active one.
    webviews: Vec<WebView>,
    active: usize,
    delegate: Option<Rc<AppDelegate>>,
    /// Last click or key press in the page: pop-ups are allowed only right after one.
    last_activation: Option<Instant>,
    rendering_adapter: Option<Rc<Box<dyn ServoRenderingAdapter>>>,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl SlintServoAdapter {
    pub fn new(
        waker_sender: Sender<()>,
        waker_receiver: Receiver<()>,
        device: wgpu::Device,
        queue: wgpu::Queue,
    ) -> Self {
        Self {
            waker_sender,
            waker_receiver,
            inner: RefCell::new(SlintServoAdapterInner {
                servo: None,
                webviews: Vec::new(),
                active: 0,
                delegate: None,
                last_activation: None,
                rendering_adapter: None,
                device: device,
                queue: queue,
            }),
        }
    }

    pub fn inner(&self) -> Ref<'_, SlintServoAdapterInner> {
        self.inner.borrow()
    }

    pub fn inner_mut(&self) -> RefMut<'_, SlintServoAdapterInner> {
        self.inner.borrow_mut()
    }

    pub fn waker_sender(&self) -> Sender<()> {
        self.waker_sender.clone()
    }

    pub fn waker_receiver(&self) -> Receiver<()> {
        self.waker_receiver.clone()
    }

    pub fn wgpu_device(&self) -> wgpu::Device {
        self.inner().device.clone()
    }

    pub fn wgpu_queue(&self) -> wgpu::Queue {
        self.inner().queue.clone()
    }

    pub fn servo(&self) -> Ref<'_, Servo> {
        Ref::map(self.inner(), |inner| inner.servo.as_ref().expect("Servo not initialized yet"))
    }

    /// The active tab's webview.
    pub fn webview(&self) -> WebView {
        self.try_webview().expect("Webview not initialized yet")
    }

    pub fn set_inner(
        &self,
        servo: Servo,
        webview: WebView,
        rendering_adapter: Rc<Box<dyn ServoRenderingAdapter>>,
        delegate: Rc<AppDelegate>,
    ) {
        let mut inner = self.inner_mut();
        inner.servo = Some(servo);
        inner.webviews = vec![webview];
        inner.active = 0;
        inner.delegate = Some(delegate);
        inner.rendering_adapter = Some(rendering_adapter);
    }

    /// Equis: the active webview, or `None` before start-up or after `shutdown`
    /// (for toolbar actions, which can come at any time).
    pub fn try_webview(&self) -> Option<WebView> {
        let inner = self.inner();
        inner.webviews.get(inner.active).cloned()
    }

    /// Equis: all tabs' webviews, in tab order.
    pub fn webviews(&self) -> Vec<WebView> {
        self.inner().webviews.clone()
    }

    pub fn active_index(&self) -> usize {
        self.inner().active
    }

    pub fn is_active(&self, webview: &WebView) -> bool {
        self.try_webview().as_ref() == Some(webview)
    }

    pub fn index_of(&self, webview: &WebView) -> Option<usize> {
        self.inner().webviews.iter().position(|w| w == webview)
    }

    /// Add a tab after the active one; returns its index. Does not switch to it.
    pub fn insert_webview(&self, webview: WebView) -> usize {
        let mut inner = self.inner_mut();
        let index = (inner.active + 1).min(inner.webviews.len());
        inner.webviews.insert(index, webview);
        index
    }

    /// Make tab `index` the active one (bookkeeping only; see crate::tabs).
    pub fn set_active(&self, index: usize) {
        let mut inner = self.inner_mut();
        if index < inner.webviews.len() {
            inner.active = index;
        }
    }

    /// Remove tab `index`; the active index keeps pointing at the same tab, or
    /// at its neighbour if the active tab itself was removed.
    pub fn remove_webview(&self, index: usize) -> Option<WebView> {
        let mut inner = self.inner_mut();
        if index >= inner.webviews.len() {
            return None;
        }
        let removed = inner.webviews.remove(index);
        if index < inner.active || inner.active >= inner.webviews.len() {
            inner.active = inner.active.saturating_sub(1);
        }
        Some(removed)
    }

    pub fn delegate(&self) -> Option<Rc<AppDelegate>> {
        self.inner().delegate.clone()
    }

    pub fn rendering_context(&self) -> Option<Rc<dyn RenderingContext>> {
        self.inner().rendering_adapter.as_ref().map(|r| r.get_rendering_context())
    }

    /// A click or key press in the page (user activation).
    pub fn note_user_activation(&self) {
        self.inner_mut().last_activation = Some(Instant::now());
    }

    /// Was there a click or key press in the page within `window`?
    pub fn recently_activated(&self, window: Duration) -> bool {
        self.inner().last_activation.is_some_and(|t| t.elapsed() <= window)
    }

    /// Equis: false once `shutdown` has run.
    pub fn is_running(&self) -> bool {
        self.inner().servo.is_some()
    }

    /// Equis: stop Servo. The adapter, webview and delegate keep each other
    /// alive, so Servo would otherwise never be dropped and its JS threads
    /// would still run when the process exits (SpiderMonkey then aborts in a
    /// static destructor). Dropping the last `Servo` handle tells the
    /// constellation to exit and waits until it has. Call after the Slint
    /// event loop has ended.
    pub fn shutdown(&self) {
        let (webviews, delegate, servo) = {
            let mut inner = self.inner_mut();
            inner.rendering_adapter = None;
            (std::mem::take(&mut inner.webviews), inner.delegate.take(), inner.servo.take())
        };
        drop(webviews);
        drop(delegate);
        drop(servo);
    }

    /// Captures the current Servo framebuffer and updates the Slint UI with the rendered content.
    /// This bridges the rendering output from Servo to the Slint display surface.
    pub fn update_web_content_with_latest_frame(&self, app: &MyApp) {
        let inner = self.inner();
        let rendering_adapter = inner.rendering_adapter.as_ref().unwrap();

        // Convert framebuffer to Slint image format
        let slint_image = rendering_adapter.current_framebuffer_as_image();

        app.global::<WebviewLogic>().set_web_content(slint_image);
        app.window().request_redraw();
    }
}
