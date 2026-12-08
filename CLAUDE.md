# tRUST — notes for Claude Code

Privacy-first browser: Servo engine, Slint UI. See README.md for the
overview and LICENSING.md for licences. The user writes Dutch; reply in Dutch, keep code and comments in English.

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

- Slint owns the window and event loop and renders with wgpu. `ui/browser.slint` (which
  imports `ui/webview.slint`) is compiled into the binary by `crates/trust-browser/build.rs`.
- The UI's interface is the `BrowserWindow` component: `in` properties (state Rust
  sets) and callbacks (actions Rust handles). Wired in `app.rs`. Keep the UI free of
  logic that belongs in Rust; keep Rust free of layout.
- `src/webview/` + `ui/webview.slint`: vendored from Slint's `examples/servo` (MIT,
  `src/webview/LICENSE-MIT`). Keep changes there small and marked `tRUST:`; files we
  changed say "tRUST: modified" at the top. Our hooks: `delegate.rs` (blocking, toolbar
  state, popups), `webview.rs` (privacy passed in), `webview_events.rs` (address input via
  `trust_privacy::resolve_input`), `webview.slint` (`shortcut` callback). When Slint's
  example improves, diff against it and pull changes in.
- `app.rs`: selects Slint's wgpu renderer, then starts Servo in the rendering notifier
  (Servo needs Slint's wgpu device). `privacy.rs`: filter engine + blocked count.
- The vendored code calls the window `MyApp`; `main.rs` aliases it to `BrowserWindow`.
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

- Primary path (vendored, `src/webview/rendering_context/`): Servo renders via Surfman
  into a texture shared with Slint's wgpu renderer. Linux = Vulkan external memory fd
  imported into GL (`vulkan.rs`); Windows = D3D11 shared NT handle via ANGLE, opened in
  D3D12 (`directx.rs`; wgpu must run on DX12, set in `app.rs`).
- Fallback: `try_create_gpu_context` falls back to `SoftwareRenderingContext` (CPU
  readback) when the GPU context cannot be created, and logs `[GPU] ...`. Force it with
  `SLINT_SERVO_FORCE_SOFTWARE=1`. Never make the fallback the silent default on a
  machine with a GPU.
- Render mode (`settings.rs`, `--render hardware|software`, toolbar toggle): chosen at
  start-up only, because wgpu's adapter is fixed then; the toggle saves and restarts.
  Software = `SLINT_WGPU_CPU=1` + `SLINT_SERVO_FORCE_SOFTWARE=1`. The toolbar shows the
  path actually running (`cpu-adapter`, `zero-copy`), not the requested one.
- Shutdown: after `ui.run()`, `app.rs` calls `SlintServoAdapter::shutdown()` to drop
  Servo before exit; without it SpiderMonkey aborts at process exit. Nothing may hold
  the adapter (or a wgpu queue) in a task that lives until thread-local teardown.
- Codespaces cannot test the GPU path; the user tests it with the Windows CI build.

## Priorities

1. Done: base builds in Codespaces; `Cargo.lock` committed.
2. Verify the zero-copy path on a real Windows machine (CI build).
3. Linux packages that install by the rules. Now: pacman (`packaging/arch/PKGBUILD`,
   CI job `package-arch` repackages the Linux build in an Arch container, checked with
   namcap); the user tests it on CachyOS. Installed command is `trust-browser` (`trust`
   is p11-kit's on Arch); app id `trust-browser` (`app.rs` `APP_ID`) must match the
   desktop file. Filter lookup order is in `main.rs` `find_filters_dir`. Flatpak/`.deb`
   later, on request.
4. Investigate the network-layer filter hook (rule 2), then move blocking there.
5. uBO-level blocking (the uBO extension itself cannot run: Servo has no WebExtensions):
   - cosmetic filters: `adblock::Engine` cosmetic resources per URL -> inject CSS;
   - scriptlets (`##+js`): load uBO's scriptlet resources into the engine, inject the
     resulting script before page scripts;
   - `$redirect=`: answer the request with the neutral resource via `load_web_resource`.
   First find out whether Servo 0.7 can inject user stylesheets/scripts per page (look
   for user content / user scripts in the `servo` crate); if not, design a small
   upstreamable hook, like rule 2.
   LICENSE: uBO scriptlets and uAssets are GPLv3. Downloading lists at runtime is fine;
   do NOT bundle uBO scriptlet code into the binary without the user deciding first
   (compatible while builds use Slint under GPL-3.0; see LICENSING.md).
6. Serialised filter engine loaded in the background; the browser downloads and updates
   the lists itself, including ones that may not be bundled (Peter Lowe's).
7. UI language follows the system locale: Slint `@tr()` strings, translations bundled
   into the binary, locale chosen at start-up. Keep UI strings in `.slint` (English
   source strings), never hard-coded in Rust.
8. Back to a Slint release once servo/mozjs#831 is resolved.

## Known limits (do not oversell these to the user)

- Not all Rust: SpiderMonkey (C++), GStreamer (C), ANGLE on Windows (C++).
- Servo's web compatibility is still limited.
- A rare engine is itself a fingerprint; blocking does not make the user invisible.
- Servo's multiprocess sandbox is less mature than Chromium's/Firefox's, esp. on Windows.

## Versions: why they are what they are

- `servo = "0.7.0"` from crates.io (not git): stable API, no huge git clone.
- Slint is pinned to git rev `5fa335de` (a 1.19 pre-release, before parley 0.12): the
  newest Slint needs ICU4X 2.3 while mozjs pins `icu_capi =2.1.2` (servo/mozjs#831).
  Both versions follow Slint's `examples/servo`; upgrade them together, guided by that
  example's Cargo.toml. That Slint rev predates "editions", so `build.rs` sets none.
- `tools/ui-check` uses the `slint-ui` npm package (1.19.1); close enough to the pinned
  rev for checking syntax, but the Rust build is the authority.
- Windows needs `libEGL.dll` + `libGLESv2.dll` (ANGLE) beside `trust.exe`: built by
  mozangle (`build_dlls`, via servo's `no-wgl`) into its OUT_DIR, which is
  `build/mozangle/<hash>/out/` with current cargo (older: `build/mozangle-<hash>/out/`);
  CI's package step finds either, copies them and fails if missing. Without them: panic "egl function was not loaded".
- On Windows, cargo needs `git config core.longpaths true` (Servo's test tree has long
  paths); CI sets it.
## Rules

- Commit `Cargo.lock`; upgrade Servo and Slint deliberately and together.
- The UI must stay previewable without Rust: no Rust-only types in `.slint` files.
- All documentation in English (README, LICENSING, comments); only replies to the user
  are in Dutch.

## Licensing (see LICENSING.md)

- Our code: MPL-2.0 (`LICENSE`); vendored webview files: MIT. New files: MPL-2.0.
- Builds: Slint is used under GPL-3.0-only, so a distributed build is GPL-3.0 as a whole.
  Switching to Slint's Royalty-free licence (requires crediting Slint in the app) is the
  user's decision.
- CI ships `LICENSE`, `LICENSING.md`, `LICENSES/`, `THIRD-PARTY-LICENSES.html`
  (cargo-about, `about.toml`/`about.hbs`) and `SOURCE.txt` with every build. A new
  dependency with a licence not in `about.toml`'s `accepted` list fails the CI package
  step: check its compatibility with GPL-3.0 before adding it there.
- Filter lists: `filters/lists.txt` names each licence; `none` = never bundled.
