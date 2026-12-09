//! Tabs: one Servo webview per tab, all rendering into the same context.
//! Only the active tab is shown, painted and wired to the toolbar; input goes
//! to it through `SlintServoAdapter::webview()`. The adapter keeps the list;
//! this module opens, switches and closes tabs and mirrors them into the UI's
//! `tabs` model.
//!
//! THREAD: UI only (Servo's embedding API and Slint are single-threaded here).

use std::rc::Rc;

use euclid::Scale;
use slint::{ComponentHandle, Model, ModelRc, VecModel, language::ColorScheme};
use url::Url;
use winit::dpi::PhysicalSize;

use servo::{LoadStatus, Theme, WebView, WebViewBuilder};

use crate::webview::SlintServoAdapter;
use crate::{MyApp, Palette, TabItem, WebviewLogic};

/// Give the window its (empty) tab model; `refresh` fills it.
pub fn init_model(app: &MyApp) {
    app.set_tabs(ModelRc::new(VecModel::<TabItem>::default()));
}

/// Open `url` in a new tab after the active one and switch to it.
pub fn open(app: &slint::Weak<MyApp>, adapter: &Rc<SlintServoAdapter>, url: Url) {
    let Some(ui) = app.upgrade() else { return };
    let (Some(context), Some(delegate)) = (adapter.rendering_context(), adapter.delegate()) else {
        return;
    };
    if !adapter.is_running() {
        return;
    }
    let servo = adapter.servo().clone();
    let webview = WebViewBuilder::new(&servo, context)
        .url(url)
        .delegate(delegate)
        .hidpi_scale_factor(Scale::new(ui.window().scale_factor()))
        .build();
    let dark = ui.global::<Palette>().get_color_scheme() == ColorScheme::Dark;
    webview.notify_theme_change(if dark { Theme::Dark } else { Theme::Light });
    adopt(app, adapter, webview);
}

/// Take a webview Servo created (a pop-up) or we built, as a new active tab.
pub fn adopt(app: &slint::Weak<MyApp>, adapter: &Rc<SlintServoAdapter>, webview: WebView) {
    let previous = adapter.try_webview();
    let index = adapter.insert_webview(webview);
    show(app, adapter, index, previous);
}

/// Switch to tab `index`.
pub fn select(app: &slint::Weak<MyApp>, adapter: &Rc<SlintServoAdapter>, index: usize) {
    if index == adapter.active_index() {
        return;
    }
    let previous = adapter.try_webview();
    show(app, adapter, index, previous);
}

/// Switch to the tab `step` places away (wrapping): Ctrl+Tab / Ctrl+Shift+Tab.
pub fn cycle(app: &slint::Weak<MyApp>, adapter: &Rc<SlintServoAdapter>, step: i32) {
    let count = adapter.webviews().len() as i32;
    if count > 1 {
        let next = (adapter.active_index() as i32 + step).rem_euclid(count);
        select(app, adapter, next as usize);
    }
}

/// Close tab `index`. Closing the last tab closes the window.
pub fn close(app: &slint::Weak<MyApp>, adapter: &Rc<SlintServoAdapter>, index: usize) {
    if adapter.webviews().len() <= 1 {
        let _ = slint::quit_event_loop();
        return;
    }
    let was_active = index == adapter.active_index();
    if let Some(closed) = adapter.remove_webview(index) {
        if let Some(delegate) = adapter.delegate() {
            delegate.privacy().forget(closed.id());
        }
        closed.hide();
        // Dropping the last handle closes the webview in Servo.
    }
    if was_active {
        show(app, adapter, adapter.active_index(), None);
    } else {
        refresh(app, adapter);
    }
}

/// Make tab `index` the visible one, hiding `previous`.
fn show(
    app: &slint::Weak<MyApp>,
    adapter: &Rc<SlintServoAdapter>,
    index: usize,
    previous: Option<WebView>,
) {
    let Some(ui) = app.upgrade() else { return };
    let Some(webview) = adapter.webviews().get(index).cloned() else { return };
    if let Some(previous) = previous.filter(|p| *p != webview) {
        previous.hide();
        previous.set_focused(false);
    }
    adapter.set_active(index);

    // The new tab may have been laid out for another size (or none yet).
    let scale = ui.window().scale_factor();
    let logic = ui.global::<WebviewLogic>();
    webview.set_hidpi_scale_factor(Scale::new(scale));
    webview.resize(PhysicalSize::new(
        (logic.get_viewport_width() * scale) as u32,
        (logic.get_viewport_height() * scale) as u32,
    ));
    webview.show();
    webview.set_focused(true);
    webview.paint();
    adapter.update_web_content_with_latest_frame(&ui);

    if let Some(delegate) = adapter.delegate() {
        delegate.show_state(&webview);
    }
    refresh(app, adapter);
}

/// Tab title for a page without one: the host, else the file name (file: URLs);
/// `None` for about:blank (shown as "New tab").
fn fallback_title(url: &Url) -> Option<String> {
    if let Some(host) = url.host_str() {
        return Some(host.trim_start_matches("www.").to_owned());
    }
    if url.scheme() == "about" {
        return None;
    }
    url.path_segments()
        .and_then(|mut segments| segments.next_back().filter(|s| !s.is_empty()).map(str::to_owned))
        .or_else(|| Some(url.to_string()))
}

/// Mirror the tabs into the UI (titles, loading state, active tab).
pub fn refresh(app: &slint::Weak<MyApp>, adapter: &SlintServoAdapter) {
    let Some(ui) = app.upgrade() else { return };
    let items: Vec<TabItem> = adapter
        .webviews()
        .iter()
        .map(|webview| {
            let url = webview.url();
            let title = webview
                .page_title()
                .filter(|t| !t.trim().is_empty())
                .or_else(|| url.as_ref().and_then(fallback_title))
                .unwrap_or_else(|| "New tab".to_owned());
            TabItem {
                title: title.into(),
                url: url.map(|u| u.to_string()).unwrap_or_default().into(),
                loading: webview.load_status() != LoadStatus::Complete,
            }
        })
        .collect();
    let model = ui.get_tabs();
    match model.as_any().downcast_ref::<VecModel<TabItem>>() {
        Some(tabs) => {
            // Only touch rows that changed, so the tab bar does not flicker.
            if tabs.row_count() == items.len() {
                for (row, item) in items.into_iter().enumerate() {
                    if tabs.row_data(row).as_ref() != Some(&item) {
                        tabs.set_row_data(row, item);
                    }
                }
            } else {
                tabs.set_vec(items);
            }
        }
        None => ui.set_tabs(ModelRc::new(VecModel::from(items))),
    }
    ui.set_active_tab(adapter.active_index() as i32);
}
