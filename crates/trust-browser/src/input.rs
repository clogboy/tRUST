//! Slint input (from the page area's callbacks) -> Servo input events.

use keyboard_types::{Code, Key, KeyState, Location, Modifiers};
use servo::webrender_api::units::DevicePoint;
use servo::{
    // SERVO-API
    InputEvent, MouseButton, MouseButtonAction, MouseButtonEvent, MouseMoveEvent, WheelDelta,
    WheelEvent, WheelMode,
};
use slint::platform::Key as SKey;

pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

/// `button` as numbered in ui/browser.slint: 0 left, 1 middle, 2 right, 3 back, 4 forward.
pub fn pointer_button(button: i32, down: bool, point: DevicePoint) -> InputEvent {
    let button = match button {
        0 => MouseButton::Left,
        1 => MouseButton::Middle,
        2 => MouseButton::Right,
        3 => MouseButton::Back,
        _ => MouseButton::Forward,
    };
    let action = if down { MouseButtonAction::Down } else { MouseButtonAction::Up };
    InputEvent::MouseButton(MouseButtonEvent::new(action, button, point)) // SERVO-API
}

pub fn pointer_move(point: DevicePoint) -> InputEvent {
    InputEvent::MouseMove(MouseMoveEvent::new(point)) // SERVO-API
}

/// Slint's scroll deltas are positive when content should move down/right;
/// DOM wheel deltas are the opposite, hence the minus.
pub fn wheel(dx: f32, dy: f32, point: DevicePoint) -> InputEvent {
    let delta = WheelDelta { x: -dx as f64, y: -dy as f64, z: 0.0, mode: WheelMode::DeltaPixel };
    InputEvent::Wheel(WheelEvent::new(delta, point)) // SERVO-API
}

/// Slint gives a key as text; special keys are private-use characters that
/// `slint::platform::Key` names.
pub fn key(text: &str, down: bool, mods: Mods) -> Option<InputEvent> {
    let mut chars = text.chars();
    let first = chars.next()?;
    let key = if chars.next().is_none() {
        special(first).unwrap_or_else(|| Key::Character(text.to_owned()))
    } else {
        Key::Character(text.to_owned())
    };
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::SHIFT, mods.shift);
    modifiers.set(Modifiers::CONTROL, mods.ctrl);
    modifiers.set(Modifiers::ALT, mods.alt);
    modifiers.set(Modifiers::META, mods.meta);

    let event = keyboard_types::KeyboardEvent {
        state: if down { KeyState::Down } else { KeyState::Up },
        key,
        code: Code::Unidentified,
        location: Location::Standard,
        modifiers,
        repeat: false,
        is_composing: false,
    };
    // SERVO-API: Servo wraps keyboard_types::KeyboardEvent in its own type.
    Some(InputEvent::Keyboard(servo::KeyboardEvent::new(event)))
}

fn special(c: char) -> Option<Key> {
    const MAP: &[(SKey, Key)] = &[
        (SKey::Backspace, Key::Backspace),
        (SKey::Tab, Key::Tab),
        (SKey::Return, Key::Enter),
        (SKey::Escape, Key::Escape),
        (SKey::Delete, Key::Delete),
        (SKey::LeftArrow, Key::ArrowLeft),
        (SKey::RightArrow, Key::ArrowRight),
        (SKey::UpArrow, Key::ArrowUp),
        (SKey::DownArrow, Key::ArrowDown),
        (SKey::Home, Key::Home),
        (SKey::End, Key::End),
        (SKey::PageUp, Key::PageUp),
        (SKey::PageDown, Key::PageDown),
        (SKey::Shift, Key::Shift),
        (SKey::Control, Key::Control),
        (SKey::Alt, Key::Alt),
        (SKey::Meta, Key::Meta),
        (SKey::F5, Key::F5),
    ];
    MAP.iter().find(|(s, _)| char::from(s.clone()) == c).map(|(_, k)| k.clone())
}
