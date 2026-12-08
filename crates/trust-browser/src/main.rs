//! tRUST: a privacy-first browser on the Servo engine with a Slint UI.
//!
//! * `ui/browser.slint` - the window (compiled in by build.rs).
//! * `app.rs`    - connects the Slint window to the engine.
//! * `engine.rs` - Servo: renders offscreen, frames become the `page` image.
//! * `input.rs`  - Slint input -> Servo input events.
//!
//! Lines that call Servo's still-changing API are marked `SERVO-API`.

mod app;
mod engine;
mod input;

use std::path::PathBuf;

use anyhow::Result;
use url::Url;

slint::include_modules!();

pub struct Config {
    /// Folder with downloaded filter lists (`*.txt`).
    pub filters_dir: PathBuf,
    pub start_url: Url,
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    app::run(parse_args())
}

/// `trust [--filters <dir>] [url]`
fn parse_args() -> Config {
    let mut filters_dir = None;
    let mut start = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--filters" => filters_dir = args.next().map(PathBuf::from),
            "-h" | "--help" => {
                println!("usage: trust [--filters <dir>] [url]");
                std::process::exit(0);
            }
            other => start = Some(other.to_owned()),
        }
    }
    // A downloaded build ships filters/ beside the executable; in the repo
    // they are in filters/cache (scripts/fetch-filters.sh).
    let filters_dir = filters_dir.unwrap_or_else(|| {
        let beside_exe = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join("filters/cache")));
        let in_repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../filters/cache");
        beside_exe.filter(|p| p.is_dir()).unwrap_or(in_repo)
    });
    let start_url = trust_privacy::resolve_input(start.as_deref().unwrap_or("https://servo.org"));
    Config { filters_dir, start_url }
}
