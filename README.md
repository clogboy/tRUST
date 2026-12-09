# Equis

```
  ___           _
 | __|__ _ _  _(_)___
 | _|/ _` | || | (_-<
 |___\__, |\_,_|_/__/
        |_|
```

*Equis*: Latin for "with horses". A browser on the [Servo](https://servo.org) engine
with a [Slint](https://slint.dev) UI, built for performance and privacy: multicore, GPU
rendering, no CPU copies between layers, ad blocking with uBlock Origin's filter lists.
One codebase for Linux and Windows.

Formerly called tRUST. Settings and filter lists from tRUST are moved to the new
folders on the first start of Equis.

## Layout

```
┌──────────── Slint window (ui/browser.slint) ──────────────┐
│  [ tab ×][ tab ×] +                                        │  tab bar
│  ← → ↻  [ address bar ..................... ]  🛡 12  GPU  │  Slint components
├───────────────────────────────────────────────────────────┤
│                                                           │
│  Webview { }   ← Servo's GPU texture, no CPU copy          │  ui/webview.slint
│  mouse / keys / scroll  → Servo                           │
│                                                           │
└───────────────────────────────────────────────────────────┘
   every request a page makes → equis-privacy (uBO/EasyList) → allowed / blocked
```

Slint owns the window. Servo renders into a GPU texture that Slint shows directly (see
Rendering). UI and Rust talk directly: the `.slint` files declare properties (`loading`,
`blocked`, …) and callbacks, which Rust fills in and implements. There is no IPC layer
between UI and engine, so a web page cannot reach the UI either.

The Servo ↔ Slint bridge (`crates/equis/src/webview/` and `ui/webview.slint`)
comes from Slint's [Servo example](https://github.com/slint-ui/slint/tree/master/examples/servo)
(MIT). Files we changed start with "Equis: modified". Servo itself comes from crates.io
(`servo` 0.7); Slint is pinned to the same commit as that example, because the newest
Slint and Servo cannot currently be built together (servo/mozjs#831).

| Path | What | Where you work on it |
|---|---|---|
| `ui/browser.slint` | The window: toolbar, address bar, shield, render toggle | Locally (any PC) |
| `ui/webview.slint` | The page area (from Slint's example, plus a shortcut hook) | Locally |
| `crates/equis` | Start-up, settings, privacy wiring; `src/webview/`: Servo in Slint, zero-copy per platform | Codespaces |
| `crates/equis-privacy` | Ad blocking (uBO syntax via `adblock`), URL cleaning, address-bar logic | Codespaces |
| `filters/lists.txt` | Which filter lists (EasyList, EasyPrivacy, uBO), with their licences | Both |
| `tools/ui-check` | Compiles the `.slint` files with the real Slint compiler via Node | Both, and CI |
| `.devcontainer/` | Codespaces environment with all of Servo's build dependencies | — |
| `.github/workflows/build.yml` | Builds the Linux and Windows versions | — |

## Architecture principles

**Servo as the base, the rest around it.** Servo is itself made of open-source
components that already handle multicore and GPU:

| Layer | Component | Multicore / GPU |
|---|---|---|
| HTML parser | html5ever | — |
| CSS styling | Stylo (also in Firefox) | Parallel across all cores |
| Layout | Servo layout | Partly parallel |
| Rendering | WebRender | GPU; scenes built on separate threads |
| Network/TLS | hyper, rustls | Async, no OpenSSL |
| JavaScript | SpiderMonkey (via mozjs) | Own JIT and GC threads |
| Process model | Constellation, one script thread per site | Sites run in parallel |

We add the Slint shell, the privacy layer (Brave's adblock-rust) and later storage.
Servo is embedded whole through its embedding API; replacing parts *of* Servo (another
JS or layout engine) is not realistic.

**Three fixed rules:**

1. **The UI thread does UI only.** No per-request work, no heavy start-up tasks. Whatever
   lands on the UI thread slows down both the UI and page loading.
2. **Blocking happens in Servo's network layer, on the network threads.** Goal: a
   thread-safe filter that Servo calls directly, with one shared filter engine. The
   current approach (through the webview delegate, so via the UI thread) is temporary.
   As far as known Servo has no public hook for this yet: that becomes a small
   contribution to Servo, or a patch of our own in the meantime. **This is the first
   investigation** now that the base builds.
3. **No CPU copies between layers.** Data on the GPU stays on the GPU (see Rendering).
   One cheap copy *on* the GPU is allowed; through RAM never, except in the fallback for
   machines without a GPU.

**Start-up:** the filter engine is not rebuilt from the text lists on every start
(hundreds of ms) but kept serialised on disk and loaded on a background thread, in
parallel with Servo's start-up. Requests never pass unfiltered: if the engine is not
ready yet, the request waits briefly.

## Workflow

**UI (locally, no Rust needed)**
1. Install the **Slint** extension in VS Code (it is in the recommended extensions). It
   gives errors, completion and a live preview of `ui/browser.slint`. The page area shows
   a placeholder in the preview, as Servo does not run there.
2. Check as CI does: `cd tools/ui-check`, `npm install`, `npm run check`.
3. Commit and push.

**Engine (Codespaces)**
1. Open a codespace (Code → Codespaces) on the 4-core machine: the largest this account
   gets without Codespaces billing. With billing set up, 8 or 16 cores are available and
   much faster.
2. `cargo build -p equis`. The first Servo build takes long on 4 cores (from
   tens of minutes to a few hours); after that, builds are incremental. The disk (32 GB) is tight; the codespace builds in `/tmp`.
3. Commit `Cargo.lock` after dependency changes: it pins the Servo version everyone
   uses. The CI build (`--locked`) fails without it.
4. Run with a display: open port 6080 (password `vscode`) and start
   `DISPLAY=:1 cargo run -p equis`. Codespaces has no GPU, so it renders in
   software: slow, but testable.
5. `cargo fmt --all` before committing.

**Trying it on Windows**
Every push to `master` builds a Windows and a Linux version with GitHub Actions.
Download `equis-windows-x86_64` under Actions → latest run → Artifacts, unpack it and
start `equis.exe`. The UI is compiled into the exe, so a UI change shows in the real
browser only after a new build; the live preview is there for quick iteration.

**Installing on Arch Linux / CachyOS (pacman)**
CI also builds a pacman package from the Linux build: download `equis-arch-x86_64`
from the run's Artifacts, unpack it and install with
`sudo pacman -U equis-git-*.pkg.tar.zst`. Start it from the application menu
or as `equis`. Remove it with
`sudo pacman -R equis-git`. To build the package yourself from a checkout:
`cd packaging/arch && makepkg -si` (compiles Servo: an hour or more).

The package follows Arch's layout: `/usr/bin/equis`,
`/usr/share/equis/filters`, a desktop entry and icon, and licences in
`/usr/share/licenses/equis-git`. It has no install scripts and nothing runs as
root. Per-user data follows XDG: settings in `~/.config/equis`, filter lists you add in
`~/.local/share/equis/filters` (these take precedence over the system copy).

## Rendering: no CPU copy between Servo and Slint

Decision: frames go from Servo to Slint **without passing through RAM**. Servo's GL
texture is shared with Slint's wgpu renderer, on the GPU. Because Servo uses OpenGL and
Slint uses Vulkan/D3D12, one copy *on* the GPU remains (a blit that also flips the
image); it costs next to nothing. Truly zero copies needs both to use the same GPU API;
that is long-term.

| Platform | Path (as in Slint's [Servo example](https://github.com/slint-ui/slint/tree/master/examples/servo)) |
|---|---|
| Linux | Vulkan image with `VK_KHR_external_memory_fd`, imported into GL via `GL_EXT_memory_object_fd` |
| Windows | Shared D3D11 texture (ANGLE/Surfman), opened in D3D12 |

Background: [Servo with Slint update](https://slint.dev/blog/servo-with-slint-update).

- **In the code:** the zero-copy path from Slint's example
  (`src/webview/rendering_context/`: `vulkan.rs`, `directx.rs`).
- **Fallback:** if the GPU path fails (no usable GPU, as in Codespaces), the webview falls
  back to reading frames back through the CPU and says so in the log
  (`[GPU] ... falling back to software`). Force it for testing:
  `SLINT_SERVO_FORCE_SOFTWARE=1`.
- **Hardware/software toggle:** the button at the right of the toolbar shows what is
  actually running: **GPU** in green (hardware GPU, zero-copy), **GPU** in orange (GPU,
  but frames read back through the CPU) or **CPU** (software adapter: WARP on Windows,
  lavapipe on Linux). Click it for details and to switch; the browser saves the choice
  and restarts on the same page. For one run from the command line:
  `equis --render software` (or `hardware`). Settings live in
  `%APPDATA%\Equis\settings.txt` (Linux: `~/.config/equis/settings.txt`).
- **Testing:** Codespaces has no GPU; test the zero-copy path with the Windows build from
  CI on a real machine.

## Privacy today

- Network requests from pages pass the filter engine (EasyList, EasyPrivacy, uBO
  filters/privacy/badware/unbreak/quick-fixes, Peter Lowe when downloaded locally).
  Switch it off per site with the shield. This still runs via the UI thread; see rule 2.
- Tracking parameters (`utm_*`, `fbclid`, `gclid`, …) are removed when navigating.
- Pop-ups (`window.open`, `target=_blank`) open as a tab only right after a click or
  key press in the page; pop-ups without one are refused.
- Sites where you switch blocking off are remembered (`shields-off.txt` in the
  settings folder).
- Search via DuckDuckGo (HTML version); bare host names become HTTPS.

## Limits and risks

- **Not everything is Rust.** SpiderMonkey is C++, WebGL on Windows goes through ANGLE
  (C++), and audio/video uses the system's GStreamer (C, Linux only for now: Windows
  builds have no audio/video yet). The critical path (styling, layout, rendering) is
  Rust.
- **Small packages.** What the system can provide is a dependency, not shipped:
  FreeType, Fontconfig and GStreamer with its codecs come from the distribution
  (pacman package), the Visual C++ runtime from winget (`packaging/winget/`).
- **Web compatibility.** Servo is still experimental: many sites work, not all. In
  practice that matters more than the architecture.
- **A rare engine is itself recognisable.** A "Servo" fingerprint stands out among
  Chrome and Firefox. Blocking and URL cleaning really help, but do not make you
  invisible.
- **Security.** Servo has a multiprocess mode with a sandbox, but it is less mature than
  Chromium's or Firefox's, especially on Windows. A point to address before daily use.

## Licensing

Equis's own code is under the [MPL-2.0](LICENSE). Builds include Slint, used under
GPL-3.0, so a distributed build is GPL-3.0 as a whole. Details, the third-party notices
shipped with each build, and the licences of the filter lists: [LICENSING.md](LICENSING.md).

## Roadmap

In order:

Done:

- Base builds in Codespaces and CI; `Cargo.lock` committed.
- Zero-copy path verified on a real Windows machine (toolbar shows a green **GPU**).
- Pacman package for Arch / CachyOS (`packaging/arch`, built by CI).
- Redirect stand-ins for blocked tag managers and analytics (see below).

Next, in order:

1. **High priority: the filter engine off the UI thread.** Both parts of the
   architecture rules:
   - done: the engine is serialised on disk, rebuilt only when the lists change, and
     loaded on a background thread in parallel with Servo's start-up (from cache in
     ~35 ms in a debug build, against ~190 ms to parse);
   - next: blocking on Servo's network threads instead of a hop to the UI thread per
     request. Servo 0.7 has no hook for this (every fetch asks the embedder); the
     design for a small upstreamable request filter is in `CLAUDE.md`, rule 2.
2. **Tabs** (implemented): several webviews in one window, a tab bar, Ctrl+T / Ctrl+W /
   Ctrl+Tab / Ctrl+PageUp/PageDown, middle click closes a tab. Pop-ups
   (`window.open`, `target=_blank`) open as a tab only right after a click or key press
   in the page; others are refused.
3. **uBO-level blocking** (below): cosmetic filters, scriptlets.
4. Filter lists downloaded and updated by the browser itself, including lists that may
   not be bundled (Peter Lowe's).
5. **Interface language follows the system language** (Slint's `@tr()` translations,
   bundled into the binary, chosen from the OS locale at start-up).
6. **Logo** for the new name (Equis; the rename itself is done). Then more Linux
   packages (Flatpak with xdg-desktop-portal, `.deb`) and winget.
7. Back to a Slint release once servo/mozjs#831 is resolved.

All documentation is in English.

### uBO-level blocking

The uBlock Origin extension itself cannot run in Servo (Servo does not support
WebExtensions). We do use uBO's filter lists and an engine that reads uBO's syntax
(`adblock-rust`, as Brave does). Network filters and redirects work; this is missing:

| Feature | What the engine provides | What we build |
|---|---|---|
| Cosmetic filters (`##`, including procedural ones like `:has()`) | CSS selectors per page | Inject CSS into the page via Servo |
| Scriptlets (`##+js(...)`, e.g. against anti-adblock) | The script per page | Load uBO's scriptlet file; inject the script before page scripts via Servo |
| ~~Redirects (`$redirect=`)~~ | Which neutral replacement | Done: served as the response via `load_web_resource` |

**Redirects.** A blocked request can be answered with a harmless stand-in instead of
failing, so pages that wait for a tracker script keep working. Our own stand-ins (`crates/equis-privacy/src/resources.rs`, MPL-2.0, under uBO's resource
names) cover Google Tag Manager, Google Analytics, and the generic `noop` files and
`1x1.gif`; built-in `redirect-rule`s apply the GTM and Analytics stand-ins whenever a
list blocks them. Nothing reaches Google either way.

Known issue: on a first visit, nu.nl's consent page (DPG Media) stays blurred without
showing its dialog; a reload goes through, with blocking on. This is not caused by
blocking (it happens with only the GTM stand-in served) but by how Servo runs that page;
still to investigate.

Servo 0.7 can inject them: a `UserContentManager` per webview adds user stylesheets
(user origin) and user scripts. They apply to every page of the webview, so per-site
rules are swapped in when a main-frame navigation starts (details in `CLAUDE.md`).

**Licence:** uBO's scriptlets and lists (uAssets) are GPL-3.0. Downloading lists at
runtime is fine. Bundling uBO's scriptlet code is compatible while builds are GPL-3.0
(see [LICENSING.md](LICENSING.md)); decide before bundling.

Later:

- Strict blocking of whole sites (badware) with a warning page.
- Limit third-party cookies and referrers, reduce fingerprinting via Servo prefs.
- Cursor shapes, IME, clipboard, context menu.
