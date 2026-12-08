//! Window, event loop and input routing. Cross-platform through winit:
//! the same code runs on Windows (ANGLE/D3D under Servo's GL) and Linux
//! (EGL on X11 or Wayland).

use std::rc::Rc;

use anyhow::Result;
use servo::{
    // SERVO-API
    EventLoopWaker, InputEvent, MouseButton, MouseButtonAction, MouseButtonEvent, MouseMoveEvent,
    RenderingContext, ServoBuilder, WheelDelta, WheelEvent, WheelMode, WindowRenderingContext,
};
use trust_privacy::Shields;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{Window, WindowId};

use crate::browser::{Browser, Pane};
use crate::{keys, Config};

pub fn run(config: Config) -> Result<()> {
    let event_loop = EventLoop::<Wake>::with_user_event().build()?;
    let waker = Waker(event_loop.create_proxy());
    let mut app = App { config, waker, browser: None, cursor: (0.0, 0.0), modifiers: ModifiersState::empty() };
    event_loop.run_app(&mut app)?;
    Ok(())
}

/// Servo calls `wake` from its threads when it has work for the main thread.
#[derive(Debug)]
struct Wake;

#[derive(Clone)]
struct Waker(EventLoopProxy<Wake>);

// SERVO-API
impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }
    fn wake(&self) {
        let _ = self.0.send_event(Wake);
    }
}

struct App {
    config: Config,
    waker: Waker,
    browser: Option<Rc<Browser>>,
    cursor: (f64, f64),
    modifiers: ModifiersState,
}

impl App {
    fn start(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let window = event_loop.create_window(
            Window::default_attributes()
                .with_title("tRUST")
                .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 800.0)),
        )?;

        // SERVO-API: a GL context on the window; WebRender draws into it.
        let rendering_context = Rc::new(WindowRenderingContext::new(
            event_loop.display_handle()?,
            window.window_handle()?,
            window.inner_size(),
        )?);
        rendering_context.make_current()?;

        // SERVO-API
        let servo = ServoBuilder::default().event_loop_waker(Box::new(self.waker.clone())).build();
        servo.setup_logging();

        let shields = Shields::from_dir(&self.config.filters_dir);
        let browser = Browser::new(window, servo, rendering_context, shields);
        browser.open(&self.config);
        self.browser = Some(browser);
        Ok(())
    }

    fn send(&self, browser: &Browser, pane: Pane, event: InputEvent) {
        if let Some(webview) = browser.webview(pane) {
            webview.notify_input_event(event); // SERVO-API
        }
    }

    /// Browser shortcuts handled before the page sees the key.
    fn shortcut(&self, browser: &Browser, key: &Key) -> bool {
        let ctrl = self.modifiers.control_key() || self.modifiers.super_key();
        let alt = self.modifiers.alt_key();
        let content = browser.content();
        match key {
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("l") => browser.focus_address_bar(),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("r") => content.map(|w| w.reload()).unwrap_or(()),
            Key::Named(NamedKey::F5) => content.map(|w| w.reload()).unwrap_or(()),
            Key::Named(NamedKey::ArrowLeft) if alt => {
                content.map(|w| w.go_back(1));
            }
            Key::Named(NamedKey::ArrowRight) if alt => {
                content.map(|w| w.go_forward(1));
            }
            _ => return false,
        }
        true
    }
}

impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.browser.is_none() {
            if let Err(e) = self.start(event_loop) {
                log::error!("could not start: {e:#}");
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, _event: Wake) {
        if let Some(browser) = &self.browser {
            browser.servo.spin_event_loop(); // SERVO-API
            browser.run_pending_commands();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(browser) = self.browser.clone() else { return };
        browser.servo.spin_event_loop(); // SERVO-API

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                browser.run_pending_commands();
                browser.paint();
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => browser.layout(),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
                let (pane, point) = browser.hit_test(position.x, position.y);
                self.send(&browser, pane, InputEvent::MouseMove(MouseMoveEvent::new(point)));
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (pane, point) = browser.hit_test(self.cursor.0, self.cursor.1);
                let button = match button {
                    winit::event::MouseButton::Left => MouseButton::Left,
                    winit::event::MouseButton::Right => MouseButton::Right,
                    winit::event::MouseButton::Middle => MouseButton::Middle,
                    winit::event::MouseButton::Back => MouseButton::Back,
                    winit::event::MouseButton::Forward => MouseButton::Forward,
                    winit::event::MouseButton::Other(n) => MouseButton::Other(n),
                };
                let action = match state {
                    ElementState::Pressed => {
                        browser.focus(pane); // click decides where keys go
                        MouseButtonAction::Down
                    }
                    ElementState::Released => MouseButtonAction::Up,
                };
                self.send(&browser, pane, InputEvent::MouseButton(MouseButtonEvent::new(action, button, point)));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (pane, point) = browser.hit_test(self.cursor.0, self.cursor.1);
                let (x, y, mode) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x as f64, y as f64, WheelMode::DeltaLine),
                    MouseScrollDelta::PixelDelta(p) => (p.x, p.y, WheelMode::DeltaPixel),
                };
                // DOM wheel deltas point the other way from winit's.
                let delta = WheelDelta { x: -x, y: -y, z: 0.0, mode };
                self.send(&browser, pane, InputEvent::Wheel(WheelEvent::new(delta, point)));
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed && self.shortcut(&browser, &event.logical_key) {
                    return;
                }
                let key_event = keys::to_servo(&event, self.modifiers);
                self.send(&browser, browser.focused.get(), InputEvent::Keyboard(key_event));
            }
            _ => {}
        }
    }
}
