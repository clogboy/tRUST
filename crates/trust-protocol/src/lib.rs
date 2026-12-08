//! The contract between the browser UI (HTML/JS in `ui/`) and the engine.
//!
//! Every message is JSON with a `"type"` field in snake_case. Keep this file
//! and `ui/js/protocol.js` in step: that file documents the same shapes for
//! the JavaScript side, and the mock bridge in `ui/js/bridge.js` imitates them.
//!
//! Transport (implemented in `trust-browser`):
//! * UI -> engine: `fetch("https://trust.ipc/?msg=<url-encoded JSON Command>")`,
//!   intercepted by the engine and answered with `{"ok":true}` or an error.
//!   Only the UI webview may use it; requests from web pages are refused.
//! * engine -> UI: the engine evaluates `window.trust.receive(<JSON Event>)`.

use serde::{Deserialize, Serialize};

/// Host the UI calls to reach the engine. Never resolved on the network.
pub const IPC_HOST: &str = "trust.ipc";

/// Height of the toolbar in CSS pixels. `ui/css/app.css` uses the same value.
pub const CHROME_HEIGHT: f32 = 48.0;

/// UI -> engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    /// The UI has loaded and wants the current state.
    Ready,
    /// Load what the user typed: a URL, or search terms.
    Navigate { input: String },
    Back,
    Forward,
    Reload,
    Stop,
    /// Switch content blocking on or off for the current site.
    SetShieldsForSite { enabled: bool },
}

/// engine -> UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// Full state of the visible tab; the UI just renders it.
    State(TabState),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TabState {
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// Requests blocked on the current page.
    pub blocked: u32,
    pub shields_enabled: bool,
}

impl Command {
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}

impl Event {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("events always serialise")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_shape_matches_ui() {
        let cmd = Command::from_json(r#"{"type":"navigate","input":"servo.org"}"#).unwrap();
        assert_eq!(cmd, Command::Navigate { input: "servo.org".into() });
        assert_eq!(Command::from_json(r#"{"type":"back"}"#).unwrap(), Command::Back);
    }

    #[test]
    fn event_shape_matches_ui() {
        let json = Event::State(TabState::default()).to_json();
        assert!(json.starts_with(r#"{"type":"state","url":"#), "{json}");
    }
}
