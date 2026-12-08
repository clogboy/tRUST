//! Slint owns the window and the event loop (on Windows and Linux alike);
//! this file wires the window's callbacks to the engine.

use std::rc::Rc;

use anyhow::Result;
use slint::ComponentHandle;
use trust_privacy::Shields;

use crate::engine::Engine;
use crate::{input, BrowserWindow, Config};

pub fn run(config: Config) -> Result<()> {
    let ui = BrowserWindow::new()?;
    let shields = Shields::from_dir(&config.filters_dir);
    let engine = Engine::new(&ui, shields)?;

    // Toolbar actions.
    let e = engine.clone();
    ui.on_navigate(move |input| e.navigate(&input));
    let e = engine.clone();
    ui.on_go_back(move || e.go_back());
    let e = engine.clone();
    ui.on_go_forward(move || e.go_forward());
    let e = engine.clone();
    ui.on_reload(move || e.reload());
    let e = engine.clone();
    ui.on_stop(move || e.stop());
    let e = engine.clone();
    ui.on_toggle_shields(move || e.toggle_shields());

    // Page area: input and size. Slint gives logical px; Servo wants device px.
    let e = engine.clone();
    ui.on_page_pointer(move |button, down, x, y| {
        e.send_input(input::pointer_button(button, down, e.to_device(x, y)))
    });
    let e = engine.clone();
    ui.on_page_moved(move |x, y| e.send_input(input::pointer_move(e.to_device(x, y))));
    let e = engine.clone();
    ui.on_page_scroll(move |dx, dy, x, y| {
        let scale = e.scale();
        e.send_input(input::wheel(dx * scale, dy * scale, e.to_device(x, y)))
    });
    let e = engine.clone();
    ui.on_page_key(move |text, down, shift, ctrl, alt, meta| {
        if let Some(event) = input::key(&text, down, input::Mods { shift, ctrl, alt, meta }) {
            e.send_input(event);
        }
    });
    let e = engine.clone();
    ui.on_page_resized(move |w, h| e.resize(w, h));

    engine.open(config.start_url);
    ui.run()?;
    drop(engine);
    Ok(())
}

/// Keep the engine reachable for Servo's waker, which can only post a plain
/// closure to the Slint event loop.
pub fn with_engine(f: impl FnOnce(&Rc<Engine>)) {
    crate::engine::ENGINE.with(|slot| {
        if let Some(engine) = slot.borrow().as_ref() {
            f(engine);
        }
    });
}
