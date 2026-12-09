//! Start-up and wiring. Slint owns the window and event loop on every
//! platform; Servo starts once Slint's wgpu renderer exists, because the
//! webview renders into textures on that same GPU device (zero-copy).

use std::cell::RefCell;
use std::rc::Rc;

use anyhow::{Result, anyhow};
use slint::{ComponentHandle, SharedString};
use url::Url;

use crate::privacy::PagePrivacy;
use crate::settings::{RenderMode, Settings};
use crate::tabs;
use crate::webview::{SlintServoAdapter, WebView};
use crate::{BrowserWindow, Config, WebviewLogic};

/// Desktop identity on Linux; also the installed command and data dir name.
pub const APP_ID: &str = "io.github.clogboy.Equis";

pub fn run(config: Config) -> Result<()> {
    let settings = Settings::load();
    let mode = config.render_mode.unwrap_or(settings.render_mode);
    log::info!("render mode: {}", mode.as_str());
    // Sets environment variables: must run before any other thread starts.
    let cpu_adapter = select_wgpu_renderer(mode)?;

    // THREAD: the engine loads on a background thread ("filter-engine", cached
    // and serialised), in parallel with the window and Servo's start-up.
    let privacy = Rc::new(PagePrivacy::start_loading(config.filters_dir.clone()));

    // Wayland app_id / X11 WM_CLASS: must match the installed desktop entry
    // (io.github.clogboy.Equis.desktop) so the desktop shows the right name and icon.
    slint::set_xdg_app_id(APP_ID).map_err(|e| anyhow!("cannot set app id: {e}"))?;

    let ui = BrowserWindow::new()?;
    ui.set_software_mode(mode == RenderMode::Software);
    ui.set_cpu_adapter(cpu_adapter);

    let weak = ui.as_weak();
    let shields = privacy.clone();
    ui.on_toggle_shields(move || {
        let Some(ui) = weak.upgrade() else { return };
        let Ok(url) = Url::parse(&ui.global::<WebviewLogic>().get_current_url()) else { return };
        ui.set_shields_enabled(shields.toggle_for(&url));
        ui.global::<WebviewLogic>().invoke_reload();
    });

    // Filled once Servo has started (in the rendering notifier below).
    let engine: Rc<RefCell<Option<Rc<SlintServoAdapter>>>> = Rc::new(RefCell::new(None));
    let current_webview = {
        let engine = engine.clone();
        move || engine.borrow().as_ref().and_then(|adapter| adapter.try_webview())
    };

    // Servo 0.7's WebView has no stop(); the page's own window.stop() does the same.
    let webview = current_webview.clone();
    ui.on_stop(move || {
        if let Some(webview) = webview() {
            webview.evaluate_javascript("window.stop()", |_| {});
        }
    });

    // Tabs (crate::tabs). The adapter exists once Servo has started.
    tabs::init_model(&ui);
    let adapter = {
        let engine = engine.clone();
        move || engine.borrow().clone()
    };
    let (weak, get) = (ui.as_weak(), adapter.clone());
    ui.on_new_tab(move || {
        let Some(adapter) = get() else { return };
        tabs::open(&weak, &adapter, Url::parse("about:blank").expect("valid URL"));
        if let Some(ui) = weak.upgrade() {
            ui.invoke_focus_address_bar();
        }
    });
    let (weak, get) = (ui.as_weak(), adapter.clone());
    ui.on_close_tab(move |index| {
        if let (Some(adapter), Ok(index)) = (get(), usize::try_from(index)) {
            tabs::close(&weak, &adapter, index);
        }
    });
    let (weak, get) = (ui.as_weak(), adapter.clone());
    ui.on_select_tab(move |index| {
        if let (Some(adapter), Ok(index)) = (get(), usize::try_from(index)) {
            tabs::select(&weak, &adapter, index);
        }
    });
    let (weak, get) = (ui.as_weak(), adapter.clone());
    ui.on_cycle_tab(move |step| {
        if let Some(adapter) = get() {
            tabs::cycle(&weak, &adapter, step);
        }
    });

    let weak = ui.as_weak();
    let webview = current_webview.clone();
    ui.on_zoom(move |step| {
        let (Some(ui), Some(webview)) = (weak.upgrade(), webview()) else { return };
        let zoom = next_zoom(webview.page_zoom(), step);
        webview.set_page_zoom(zoom);
        ui.set_zoom_percent((zoom * 100.0).round() as i32);
    });

    let weak = ui.as_weak();
    let filters_dir = config.filters_dir.clone();
    ui.on_set_render_mode(move |software| {
        let Some(ui) = weak.upgrade() else { return };
        let mode = if software { RenderMode::Software } else { RenderMode::Hardware };
        let mut settings = Settings::load();
        settings.render_mode = mode;
        if let Err(e) = settings.save() {
            log::error!("cannot save settings: {e}");
            return;
        }
        let url = ui.global::<WebviewLogic>().get_current_url();
        match restart(&filters_dir, &url) {
            Ok(()) => {
                log::info!("restarting in {} mode", mode.as_str());
                let _ = slint::quit_event_loop();
            }
            Err(e) => log::error!("cannot restart: {e}"),
        }
    });

    let engine_slot = engine.clone();
    let weak = ui.as_weak();
    let start_url: SharedString = config.start_url.as_str().into();
    ui.window()
        .set_rendering_notifier(move |state, graphics_api| {
            if !matches!(state, slint::RenderingState::RenderingSetup)
                || engine_slot.borrow().is_some()
            {
                return;
            }
            let slint::GraphicsAPI::WGPU30 { device, queue, .. } = graphics_api else {
                log::error!("Slint did not select a wgpu-30 renderer; cannot start Servo");
                return;
            };
            let Some(ui) = weak.upgrade() else { return };
            let adapter =
                WebView::new(ui, start_url.clone(), device.clone(), queue.clone(), privacy.clone());
            tabs::refresh(&weak, &adapter);
            *engine_slot.borrow_mut() = Some(adapter);
        })
        .map_err(|e| anyhow!("cannot install rendering notifier: {e:?}"))?;

    ui.run()?;

    // Window closed or restart requested: stop Servo before the process exits.
    if let Some(adapter) = engine.borrow_mut().take() {
        log::info!("shutting down Servo");
        adapter.shutdown();
    }
    Ok(())
}

/// Zoom levels for Ctrl +/-, as in common browsers.
const ZOOM_LEVELS: [f32; 14] =
    [0.3, 0.5, 0.67, 0.8, 0.9, 1.0, 1.1, 1.2, 1.33, 1.5, 1.7, 2.0, 2.4, 3.0];

/// The zoom level one `step` (-1 / +1) from `current`; 0 resets to 100%.
fn next_zoom(current: f32, step: i32) -> f32 {
    match step.signum() {
        0 => 1.0,
        1 => ZOOM_LEVELS.iter().copied().find(|&z| z > current + 0.001).unwrap_or(current),
        _ => ZOOM_LEVELS.iter().rev().copied().find(|&z| z < current - 0.001).unwrap_or(current),
    }
}

/// Start a new instance on the same page; the caller then quits this one.
/// The new instance reads the render mode from the saved settings.
fn restart(filters_dir: &std::path::Path, url: &str) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--filters").arg(filters_dir);
    if !url.is_empty() {
        cmd.arg(url);
    }
    cmd.spawn().map(drop)
}

/// Make Slint render with wgpu, so Servo's frames can be shared as GPU
/// textures. From Slint's examples/servo (MIT, SixtyFPS GmbH).
/// Returns true when Slint runs on a CPU (software) adapter.
fn select_wgpu_renderer(mode: RenderMode) -> Result<bool> {
    use slint::wgpu_30::{WGPUConfiguration, WGPUSettings};

    if mode == RenderMode::Software {
        // CPU adapter for Slint (WARP on Windows, lavapipe on Linux) and CPU
        // readback for Servo's frames.
        // SAFETY: called at start-up on the main thread, before Slint, Servo or
        // any other thread exists, so nothing reads the environment concurrently.
        unsafe {
            std::env::set_var("SLINT_WGPU_CPU", "1");
            std::env::set_var("SLINT_SERVO_FORCE_SOFTWARE", "1");
        }
    }

    #[allow(unused_mut)]
    let mut settings = WGPUSettings::default();
    #[cfg(target_os = "windows")]
    {
        // DX12 is required to share ANGLE's D3D11 textures via NT handles.
        settings.backends = slint::wgpu_30::wgpu::Backends::DX12;
    }
    let select = |settings: WGPUSettings| {
        slint::BackendSelector::new()
            .require_wgpu_30(WGPUConfiguration::Automatic(settings))
            .select()
    };
    let already_cpu = std::env::var_os("SLINT_WGPU_CPU").is_some();
    match select(settings.clone()) {
        Ok(()) => Ok(already_cpu),
        Err(e) if already_cpu => Err(anyhow!("no wgpu-capable renderer, not even on the CPU: {e}")),
        Err(gpu_error) => {
            // No hardware GPU adapter (VM, remote desktop, Codespaces): fall back to
            // a software adapter (Mesa lavapipe / WARP). Loud, never silent.
            log::warn!("no GPU adapter ({gpu_error}); falling back to a CPU (software) adapter");
            // SAFETY: as above, start-up on the main thread, no other threads yet.
            unsafe { std::env::set_var("SLINT_WGPU_CPU", "1") };
            select(settings)
                .map(|()| true)
                .map_err(|e| anyhow!("no wgpu-capable renderer, not even on the CPU: {e}"))
        }
    }
}
