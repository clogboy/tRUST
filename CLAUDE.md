# tRUST — notes for Claude Code

Privacy-first browser on Servo. See README.md (Dutch) for the overview. The user
writes Dutch; reply in Dutch, keep code and comments in English.

## Two environments

- **Windows PC (local)**: no Rust toolchain can be installed. Work there is limited to
  `ui/`, docs, `filters/lists.txt`, CI config. Do not try to run cargo there.
- **GitHub Codespaces (Linux)**: full toolchain via `.devcontainer/`. All Rust work.
- **GitHub Actions** produces Windows + Linux builds; it is the only Windows build.

## Commands (Codespaces)

- Fast tests, no Servo: `cargo test -p trust-protocol -p trust-privacy`
- Browser: `cargo build -p trust-browser` (first build is long), run with
  `DISPLAY=:1 cargo run -p trust-browser -- [url]` (desktop on port 6080).
- `cargo fmt --all` before committing.

## Servo API: where it is fragile

Servo's embedding API (`servo` crate, git dependency) changes often. Code in
`crates/trust-browser` was written without compiling against a specific revision;
every call into Servo is marked `SERVO-API`. When it does not compile:

1. Find the locked revision in Cargo.lock and its source under
   `~/.cargo/git/checkouts/servo-*/<rev>/`.
2. Compare with `components/servo/examples/` (the minimal winit embedder) and with
   `ports/servoshell/` (full embedder: input mapping, multiple webviews, keyutils).
   Typical drift: `WebViewBuilder::new` arguments, `show`/`hide`, input event
   constructors (`DevicePoint` vs `WebViewPoint`), `KeyboardEvent` wrapper,
   `WebViewDelegate` method names, `evaluate_javascript` signature, where
   `webrender_api` units are re-exported, whether Servo needs a resources dir
   or a rustls crypto provider installed at start-up.
3. Keep the structure: Servo stays inside `trust-browser`; protocol and privacy crates
   must not depend on Servo.

Also check versions of `winit`, `euclid`, `http`, `keyboard-types` against
`cargo tree -i <crate>` so they match Servo's.

## Rules of the design

- UI ↔ engine only through `trust-protocol` (JSON, `type` tag, snake_case). Change
  `crates/trust-protocol/src/lib.rs`, `ui/js/protocol.js` and the mock in
  `ui/js/bridge.js` together.
- The IPC host `trust.ipc` must answer only the UI webview; pages get 403.
- UI is plain HTML/CSS/JS without a build step (must open from file:// in any
  browser, and render in Servo: avoid exotic CSS).
- `CHROME_HEIGHT` (Rust) = `--chrome-height` (CSS) = `CHROME_HEIGHT` (JS).
- Commit `Cargo.lock`; upgrade Servo deliberately (`cargo update -p servo`).
