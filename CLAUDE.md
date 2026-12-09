# Equis (formerly tRUST) — notes for Claude Code

Privacy-first browser: Servo engine, Slint UI. Renamed from tRUST to Equis; only the
GitHub repository is still called tRUST (renaming it is the user's action). See README.md for the
overview and LICENSING.md for licences. The user writes Dutch; reply in Dutch, keep code and comments in English.

## Two environments

- **Windows PC (local)**: no Rust toolchain can be installed. Work there: `ui/*.slint`
  (check with `tools/ui-check`: `npm install && npm run check`), docs,
  `filters/lists.txt`, CI config. Do not try to run cargo there.
- **GitHub Codespaces (Linux)**: full toolchain via `.devcontainer/`. All Rust work.
- **GitHub Actions** produces Windows + Linux builds; it is the only Windows build.

## Commands (Codespaces)

- Fast tests, no Servo: `cargo test -p equis-privacy`
- UI check: `cd tools/ui-check && npm install && npm run check`
- Browser: `cargo build -p equis` (first build is long), run with
  `DISPLAY=:1 cargo run -p equis -- [url]` (desktop on port 6080).
- `cargo fmt --all` before committing.

## Architecture

- Slint owns the window and event loop and renders with wgpu. `ui/browser.slint` (which
  imports `ui/webview.slint`) is compiled into the binary by `crates/equis/build.rs`.
- The UI's interface is the `BrowserWindow` component: `in` properties (state Rust
  sets) and callbacks (actions Rust handles). Wired in `app.rs`. Keep the UI free of
  logic that belongs in Rust; keep Rust free of layout.
- `src/webview/` + `ui/webview.slint`: vendored from Slint's `examples/servo` (MIT,
  `src/webview/LICENSE-MIT`). Keep changes there small and marked `Equis:`; files we
  changed say "Equis: modified" at the top. Our hooks: `delegate.rs` (blocking, toolbar
  state, popups), `webview.rs` (privacy passed in), `webview_events.rs` (address input via
  `equis_privacy::resolve_input`), `webview.slint` (`shortcut` callback). When Slint's
  example improves, diff against it and pull changes in.
- `app.rs`: selects Slint's wgpu renderer, then starts Servo in the rendering notifier
  (Servo needs Slint's wgpu device). `privacy.rs`: filter engine + blocked count.
- The vendored code calls the window `MyApp`; `main.rs` aliases it to `BrowserWindow`.
- `equis-privacy` must not depend on Servo or Slint.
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
   **Findings (servo-net 0.7.0):** no public hook. Every fetch calls
   `RequestInterceptor::intercept_request` (`fetch/methods.rs:546`, behind a tokio
   mutex), which builds a `WebResourceRequest` (method, url, headers, `destination`,
   `referrer_url`, `is_for_main_frame`, `is_redirect`), sends
   `NetToEmbedderMsg::WebResourceRequested` to the embedder and awaits the reply: one
   round-trip through the UI thread per request. `ServoBuilder` only offers `opts`,
   `preferences`, `event_loop_waker`, `protocol_registry`. `WebResourceLoad` is `!Send`
   (its responder is a `dyn AbstractSender` without a `Send` bound), so it cannot be
   handed to a worker thread either: tried and reverted. Matching takes microseconds,
   so a worker that answers via the UI thread would only add UI wake-ups.
   Upstream: servo/servo#48884 (content-blocker hook on `WebViewBuilder`, trait form);
   Servo's AI policy forbids LLM-written code/PRs/issue text, so the user comments there
   in their own words (literal translation of their own text is allowed).
   **Design for the upstream PR:** `ServoBuilder::request_filter(Arc<dyn RequestFilter>)`
   with `trait RequestFilter: Send + Sync { fn filter(&self, &WebResourceRequest)
   -> RequestFilterResult }` (`Allow` / `Block` / `Respond { headers, body }`),
   called on the net thread in `intercept_request` before the embedder message;
   only `Allow` falls through to the existing delegate route. The request's own
   origin (`Request::origin` / client URL) should be added to `WebResourceRequest`
   so the filter does not depend on `webview.url()`. `destination` is
   `content_security_policy::Destination` (Script, Image, Style, Document, ...):
   map it to adblock's request type instead of guessing from the URL.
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

Done: base builds (Codespaces, CI); zero-copy verified on Windows by the user (green
GPU); pacman package; `$redirect=` stand-ins (`equis-privacy/src/resources.rs`, our own
MPL code under uBO's resource names; `Verdict::Redirect` served in `delegate.rs`).

Pacman notes: `packaging/arch/PKGBUILD`, CI job `package-arch` repackages the Linux
build in an Arch container, checked with namcap. Installed command `equis`;
app id `io.github.clogboy.Equis` (`app.rs` `APP_ID`) must match the desktop file and icon
names (`packaging/linux/`). `replaces=trust-browser-git` upgrades the old package. Filter lookup order: `main.rs` `find_filters_dir`.

1. HIGH (user's call): filter engine off the UI thread.
   - Serialised engine (adblock `serialize`/`deserialize`), rebuilt only when lists
     change, loaded on a background thread during Servo's start-up.
   - Serialised engine + background load: implemented (`Shields::load_cached`,
     `PagePrivacy::start_loading`).
   - Network-layer filter hook (rule 2): investigated, design written in rule 2; next:
     implement it as a `[patch]` on a Servo fork + upstream PR, with one shared engine. adblock's default `single-thread` feature makes
     the engine `!Send`/`!Sync`: drop it for both parts.
   - Source page: `webview.url()` can lag behind the document making the request (seen
     on nu.nl's consent redirect); the network hook should use the request's own origin.
2. Tabs: implemented (`tabs.rs`; adapter keeps `webviews` + `active`, all on one
   rendering context; only the active tab paints and drives the toolbar). Pop-ups open
   as tabs only within 1 s of a click/key press in the page (user activation), else
   refused. Blocked count is per tab (`PagePrivacy` keyed by `WebViewId`).
3. uBO-level blocking (the uBO extension itself cannot run: Servo has no WebExtensions):
   - cosmetic filters: `adblock::Engine` cosmetic resources per URL -> inject CSS;
   - scriptlets (`##+js`): load uBO's scriptlet resources into the engine, inject the
     resulting script before page scripts.
   **Findings (servo 0.7.0):** `servo::UserContentManager::new(&servo)` with
   `add_script(Rc<UserScript>)` / `add_stylesheet(Rc<UserStyleSheet>)` (+ `remove_*`),
   attached with `WebViewBuilder::user_content_manager(..)`. Changes go via the
   constellation to the script threads; stylesheets are parsed as `Origin::User`
   (`!important` beats page styles); scripts are handed to each new `Window`. They apply
   to every page of the webview: no URL matching.
   Plan: (a) generic cosmetic CSS as one user stylesheet, added once; (b) per-site CSS
   and scriptlets: on a main-frame request (`is_for_main_frame` in `load_web_resource`),
   swap in that hostname's stylesheet/script before the document exists. Check the race
   (manager message vs. the new document) in a test; if it loses, the small upstream hook
   is URL patterns on `UserScript`/`UserStyleSheet` (like WebKit's user content).
   LICENSE: uBO scriptlets and uAssets are GPLv3. Downloading lists at runtime is fine;
   do NOT bundle uBO scriptlet or resource code into the binary without the user
   deciding first (compatible while builds use Slint under GPL-3.0; see LICENSING.md).
4. The browser downloads and updates the lists itself, including ones that may not be
   bundled (Peter Lowe's).
5. UI language follows the system locale: Slint `@tr()` strings, translations bundled
   into the binary, locale chosen at start-up. Keep UI strings in `.slint` (English
   source strings), never hard-coded in Rust.
6. Renamed to **Equis** (user's choice, 2026-12-09): crates `equis` / `equis-privacy`,
   command `equis`, app id `io.github.clogboy.Equis`, folders `equis` (config, data,
   cache); `settings::migrate_from_old_name` moves the old `tRUST` / `trust-browser`
   folders on first start. Still to do: rename the GitHub repo (user), logo. Logo idea: chariot / two horse heads crossing into an X; ASCII style.
   Then Flatpak/`.deb` (system packages as dependencies) and a winget submission.
7. Back to a Slint release once servo/mozjs#831 is resolved.

UI icons: SVG files in `ui/icons/` via `@image-url` + `colorize`; never font glyphs
like ↻/✕ (missing from Windows' default font, shown as a box).

## Known limits (do not oversell these to the user)

- Not all Rust: SpiderMonkey (C++), GStreamer (C), ANGLE on Windows (C++).
- No audio/video on Windows yet: Servo 0.7's `media-gstreamer` loads GStreamer's plugins
  from the exe's folder and `exit(1)`s if that fails, so it needs a shipped GStreamer.

## Packaging: take what we can from the system (user's requirement)

Keep our packages small: whatever a distribution (apt, pacman) or winget can provide
from the official source at install time is a dependency, not something we ship.
- Servo is built with `default-features = false` (no `bundled`): FreeType from the
  system. Every `servo` entry in `crates/equis/Cargo.toml` must repeat it.
  Still compiled in, not avoidable without changing Servo: SpiderMonkey, HarfBuzz
  (servo-fonts forces `bundled`), SQLite (servo-net forces `bundled`), AWS-LC.
- Linux: `media-gstreamer`, the system GStreamer; codecs are optdepends.
- Windows: winget manifests in `packaging/winget/` (templates filled by the CI
  `release` job on a `v*` tag), VC++ runtime as a winget dependency; ANGLE DLLs shipped.
  Submitting to microsoft/winget-pkgs is the user's decision.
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
- Windows needs `libEGL.dll` + `libGLESv2.dll` (ANGLE) beside `equis.exe`: built by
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
