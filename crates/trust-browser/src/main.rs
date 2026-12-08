//! tRUST: a privacy-first browser on the Servo engine with a Slint UI.
//!
//! * `ui/browser.slint`  - the window (compiled in by build.rs).
//! * `app.rs`            - start-up: Slint with wgpu, then Servo, wiring.
//! * `privacy.rs`        - filter engine + blocked count for the page.
//! * `webview/`          - Servo inside Slint, zero-copy GPU frames. From
//!   Slint's examples/servo (MIT, SixtyFPS GmbH); files we changed say
//!   "tRUST: modified" at the top.

mod app;
mod privacy;
mod settings;
mod webview;

// GL extension bindings used by the zero-copy texture sharing (webview/rendering_context).
#[cfg(any(target_os = "linux", target_os = "android", target_os = "windows"))]
mod gl_bindings {
    #![allow(unsafe_op_in_unsafe_fn, clippy::all)]
    include!(concat!(env!("OUT_DIR"), "/gl_bindings.rs"));
}

use std::path::PathBuf;

use anyhow::Result;
use url::Url;

slint::include_modules!();

/// The vendored webview module names the window type `MyApp`.
pub type MyApp = BrowserWindow;

pub struct Config {
    /// Folder with downloaded filter lists (`*.txt`).
    pub filters_dir: PathBuf,
    pub start_url: Url,
    /// `--render`: overrides the saved setting for this run only.
    pub render_mode: Option<settings::RenderMode>,
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    app::run(parse_args())
}

const USAGE: &str = "usage: trust [--filters <dir>] [--render hardware|software] [url]";

/// `trust [--filters <dir>] [--render hardware|software] [url]`
fn parse_args() -> Config {
    let mut filters_dir = None;
    let mut render_mode = None;
    let mut start = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--filters" => filters_dir = args.next().map(PathBuf::from),
            "--render" => {
                render_mode = args.next().as_deref().and_then(settings::RenderMode::parse);
                if render_mode.is_none() {
                    eprintln!("{USAGE}");
                    std::process::exit(2);
                }
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            other => start = Some(other.to_owned()),
        }
    }
    // A downloaded build ships filters/ beside the executable; in the repo
    // they are in filters/cache (scripts/fetch-filters.sh).
    let filters_dir = filters_dir.unwrap_or_else(|| {
        let beside_exe =
            std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("filters/cache")));
        let in_repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../filters/cache");
        beside_exe.filter(|p| p.is_dir()).unwrap_or(in_repo)
    });
    let start_url = trust_privacy::resolve_input(start.as_deref().unwrap_or("https://servo.org"));
    Config { filters_dir, start_url, render_mode }
}
