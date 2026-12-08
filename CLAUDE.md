# tRUST — notes for Claude Code

Privacy-first browser: Servo engine, Slint UI. See README.md (Dutch) for the
overview. The user writes Dutch; reply in Dutch, keep code and comments in English.

## Two environments

- **Windows PC (local)**: no Rust toolchain can be installed. Work there: `ui/*.slint`
  (check with `tools/ui-check`: `npm install && npm run check`), docs,
  `filters/lists.txt`, CI config. Do not try to run cargo there.
- **GitHub Codespaces (Linux)**: full toolchain via `.devcontainer/`. All Rust work.
- **GitHub Actions** produces Windows + Linux builds; it is the only Windows build.

## Commands (Codespaces)

- Fast tests, no Servo: `cargo test -p trust-privacy`
- UI check: `cd tools/ui-check && npm install && npm run check`
- Browser: `cargo build -p trust-browser` (first build is long), run with
  `DISPLAY=:1 cargo run -p trust-browser -- [url]` (desktop on port 6080).
- `cargo fmt --all` before committing.

## Architecture

- Slint owns the window and event loop. `ui/browser.slint` is compiled into the binary
  by `crates/trust-browser/build.rs` (edition 1.19).
- The UI's interface is the `BrowserWindow` component: `in` properties (state Rust
  sets) and callbacks (actions Rust handles). Wired in `app.rs`. Keep the UI free of
  logic that belongs in Rust; keep Rust free of layout.
- `engine.rs`: Servo with an offscreen rendering context. Servo's `EventLoopWaker`
  posts to Slint with `slint::invoke_from_event_loop`; the engine is reached through
  the thread-local `ENGINE`. Frames go through `present_frame`.
- `trust-privacy` must not depend on Servo or Slint.
- Servo is embedded whole through its embedding API. Our own composition lives around
  it (UI, privacy, storage). Do not plan on swapping Servo internals (JS engine, layout);
  changes inside Servo go upstream as small PRs, or as a minimal patch on a fork via
  `[patch]` while the PR is pending.

## Architecture rules (user's requirements: multicore, GPU, no CPU copies)

1. **The UI thread does UI only.** No per-request work, no heavy start-up work. Anything
   new that runs per network request, per frame or at start-up: say which thread it
   runs on, and keep it off the UI thread.
2. **Content blocking belongs in Servo's network layer, on its threads.** The current
   `WebViewDelegate::load_web_resource` route hops to the UI thread for every request:
   TEMPORARY. Target: a `Send + Sync` filter that Servo's net code calls directly, with
   one shared filter engine (`Arc`). Check whether `adblock::Engine` is `Sync` with its
   default features (regex caching may make it `!Sync`; adjust features if so).
   **First investigation once the build works:** in the locked Servo source
   (`components/net/`), find where fetches start and where `load_web_resource` is
   triggered; report whether a public hook exists, and if not, design the smallest
   upstreamable hook (an embedder-provided request filter on `ServoBuilder`).
3. **No CPU copies between layers.** "Zero-copy" here means: never through RAM. One
   GPU-side copy is allowed (Servo is GL, Slint is Vulkan/D3D12, so the shared texture
   is blitted and flipped once on the GPU). Readback is only for the no-GPU fallback.

**Start-up of the filter engine:** do not parse the text lists on every start. Keep the
engine serialised on disk (adblock's serialize/deserialize), rebuild it only when the
lists change, and load it on a background thread in parallel with Servo's start-up.
Privacy first: requests never pass unfiltered; if the engine is not ready, the request
waits (deserialising is fast, so the wait is short).

## Frames: no CPU copy (user's requirement)

- Primary path: share Servo's GL texture with Slint's wgpu renderer on the GPU, no
  CPU copy. Port it from Slint's `examples/servo` (git clone github.com/slint-ui/slint,
  read the example's Cargo.toml for the Slint wgpu feature, wgpu and surfman versions,
  and its per-platform modules): Linux = Vulkan external memory fd imported into GL;
  Windows = D3D11 shared NT handle via ANGLE/Surfman, opened in D3D12. Keep the unsafe
  interop in its own module (`gpu_share/` with one file per platform) behind a safe API.
- Fallback path: the current readback in `present_frame`. Keep it, selected at runtime
  when the GPU path cannot start (Codespaces has no GPU; old drivers). Log which path
  is active. Never make the fallback the silent default on a machine with a GPU.
- Codespaces cannot test the GPU path; the user tests it with the Windows CI build.
- Respect the example's license (check the SPDX header of its files) when porting.

## Priorities

1. Get the base building in Codespaces; commit `Cargo.lock`.
2. Investigate the network-layer filter hook (rule 2), then move blocking there.
3. Port GPU texture sharing (Frames).
4. Serialised filter engine loaded in the background; automatic list updates.

## Known limits (do not oversell these to the user)

- Not all Rust: SpiderMonkey (C++), GStreamer (C), ANGLE on Windows (C++).
- Servo's web compatibility is still limited.
- A rare engine is itself a fingerprint; blocking does not make the user invisible.
- Servo's multiprocess sandbox is less mature than Chromium's/Firefox's, esp. on Windows.

## Servo API: where it is fragile

Servo's embedding API (`servo` crate, git dependency) changes often. Code in
`crates/trust-browser` was written without compiling against a specific revision;
every call into Servo is marked `SERVO-API`. When it does not compile:

1. Find the locked revision in Cargo.lock and its source under
   `~/.cargo/git/checkouts/servo-*/<rev>/`.
2. Compare with `components/servo/examples/` and `ports/servoshell/`, and with Slint's
   `examples/servo`, which embeds Servo in Slint the same way.
   Typical drift: `WebViewBuilder::new` arguments, `SoftwareRenderingContext` vs
   `OffscreenRenderingContext`, `read_to_image`, input event constructors
   (`DevicePoint` vs `WebViewPoint`), the `KeyboardEvent` wrapper, `WebViewDelegate`
   method names, where `webrender_api` units are re-exported, whether Servo needs a
   resources dir or a rustls crypto provider installed at start-up.
3. Check `euclid`, `keyboard-types`, `dpi` against `cargo tree -i <crate>` so they
   match Servo's versions.

## Rules

- Commit `Cargo.lock`; upgrade Servo deliberately (`cargo update -p servo`).
- Keep `slint`, `slint-build` and the `slint-ui` npm package on the same version.
- The UI must stay previewable without Rust: no Rust-only types in `.slint` files.
