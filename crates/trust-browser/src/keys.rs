//! winit key events -> Servo keyboard events (DOM KeyboardEvent semantics).
//! Covers typing, editing and navigation keys; extend `named` as needed.

use keyboard_types::{Code, Key, KeyState, Location, Modifiers};
use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{Key as WKey, ModifiersState, NamedKey};

// SERVO-API: Servo wraps keyboard_types::KeyboardEvent in its own type.
pub fn to_servo(event: &KeyEvent, mods: ModifiersState) -> servo::KeyboardEvent {
    let key = match &event.logical_key {
        WKey::Character(s) => Key::Character(s.to_string()),
        WKey::Named(n) => named(*n),
        _ => Key::Unidentified,
    };
    let state = match event.state {
        ElementState::Pressed => KeyState::Down,
        ElementState::Released => KeyState::Up,
    };
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::SHIFT, mods.shift_key());
    modifiers.set(Modifiers::CONTROL, mods.control_key());
    modifiers.set(Modifiers::ALT, mods.alt_key());
    modifiers.set(Modifiers::META, mods.super_key());

    servo::KeyboardEvent::new(keyboard_types::KeyboardEvent {
        state,
        key,
        code: Code::Unidentified,
        location: Location::Standard,
        modifiers,
        repeat: event.repeat,
        is_composing: false,
    })
}

fn named(key: NamedKey) -> Key {
    match key {
        NamedKey::Enter => Key::Enter,
        NamedKey::Tab => Key::Tab,
        NamedKey::Space => Key::Character(" ".into()),
        NamedKey::Backspace => Key::Backspace,
        NamedKey::Delete => Key::Delete,
        NamedKey::Escape => Key::Escape,
        NamedKey::ArrowLeft => Key::ArrowLeft,
        NamedKey::ArrowRight => Key::ArrowRight,
        NamedKey::ArrowUp => Key::ArrowUp,
        NamedKey::ArrowDown => Key::ArrowDown,
        NamedKey::Home => Key::Home,
        NamedKey::End => Key::End,
        NamedKey::PageUp => Key::PageUp,
        NamedKey::PageDown => Key::PageDown,
        NamedKey::Shift => Key::Shift,
        NamedKey::Control => Key::Control,
        NamedKey::Alt => Key::Alt,
        NamedKey::Super => Key::Meta,
        NamedKey::F5 => Key::F5,
        _ => Key::Unidentified,
    }
}
