//! Per-window privacy state: the filter engine plus the blocked count for the
//! current page of each tab.
//!
//! THREADS: the engine is loaded on a background thread ("filter-engine") at
//! start-up, in parallel with Servo; see `start_loading`. Decisions are made on
//! the UI thread: every page request hops here through
//! `WebViewDelegate::load_web_resource`. TEMPORARY: see CLAUDE.md, architecture
//! rule 2 (move blocking into Servo's network layer).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use equis_privacy::{Shields, Verdict};
use servo::WebViewId;
use url::Url;

use crate::settings;

pub struct PagePrivacy {
    /// `None` until the background load has been received.
    shields: RefCell<Option<Shields>>,
    loading: RefCell<Option<Receiver<Shields>>>,
    /// Stopped requests per tab, for the current page of each.
    blocked: RefCell<HashMap<WebViewId, u32>>,
    filters_dir: PathBuf,
    cache_dir: Option<PathBuf>,
}

impl PagePrivacy {
    /// Start loading the engine on a background thread: from the cached,
    /// serialised engine when the lists are unchanged, else by parsing them
    /// (and caching the result). Returns at once.
    pub fn start_loading(filters_dir: PathBuf) -> Self {
        let cache_dir = dirs::cache_dir().map(|d| d.join("equis"));
        let (sender, receiver) = mpsc::channel();
        let (dir, cache) = (filters_dir.clone(), cache_dir.clone());
        let spawned = std::thread::Builder::new().name("filter-engine".into()).spawn(move || {
            let _ = sender.send(load(&dir, cache.as_deref()));
        });
        if let Err(e) = &spawned {
            log::error!("cannot start the filter-engine thread ({e}); will load on first use");
        }
        Self {
            shields: RefCell::new(None),
            loading: RefCell::new(spawned.ok().map(|_| receiver)),
            blocked: RefCell::default(),
            filters_dir,
            cache_dir,
        }
    }

    /// Run `f` with the engine. Requests never pass unfiltered: if the engine
    /// is still loading, wait for it (loading from cache takes milliseconds).
    fn with_shields<R>(&self, f: impl FnOnce(&mut Shields) -> R) -> R {
        let mut shields = self.shields.borrow_mut();
        if shields.is_none() {
            let waited = Instant::now();
            let receiver = self.loading.borrow_mut().take();
            let loaded = receiver.and_then(|r| r.recv().ok()).unwrap_or_else(|| {
                // The thread could not start or panicked: still never unfiltered.
                log::error!("filter engine thread failed; loading on the UI thread");
                load(&self.filters_dir, self.cache_dir.as_deref())
            });
            let ms = waited.elapsed().as_millis();
            if ms > 0 {
                log::info!("waited {ms} ms for the filter engine");
            }
            *shields = Some(loaded);
        }
        f(shields.as_mut().expect("loaded above"))
    }

    /// Decide on one request of `page` in tab `tab`; counts what it stops
    /// (blocked or replaced).
    pub fn check(
        &self,
        tab: WebViewId,
        request: &Url,
        page: Option<&Url>,
        method: &str,
    ) -> Verdict {
        let verdict = self.with_shields(|s| s.check(request, page, false, method));
        if verdict.stops_request() {
            *self.blocked.borrow_mut().entry(tab).or_default() += 1;
        }
        verdict
    }

    /// Requests stopped on the current page of tab `tab`.
    pub fn blocked(&self, tab: WebViewId) -> u32 {
        self.blocked.borrow().get(&tab).copied().unwrap_or(0)
    }

    /// A new page started loading in tab `tab`.
    pub fn reset_count(&self, tab: WebViewId) {
        self.blocked.borrow_mut().remove(&tab);
    }

    /// Tab `tab` was closed.
    pub fn forget(&self, tab: WebViewId) {
        self.reset_count(tab);
    }

    pub fn is_enabled_for(&self, page: &Url) -> bool {
        self.with_shields(|s| s.is_enabled_for(page))
    }

    /// Flip blocking for the site of `page` and remember it; returns the new state.
    /// THREAD: UI; a user action, and the file is a few lines.
    pub fn toggle_for(&self, page: &Url) -> bool {
        self.with_shields(|s| {
            let enabled = !s.is_enabled_for(page);
            s.set_enabled_for(page, enabled);
            if let Err(e) = settings::save_disabled_sites(&s.disabled_sites()) {
                log::error!("cannot save the sites with blocking off: {e}");
            }
            enabled
        })
    }
}

/// The engine plus the sites where the user switched blocking off.
/// THREAD: "filter-engine" (normally).
fn load(dir: &Path, cache: Option<&Path>) -> Shields {
    let mut shields = Shields::load_cached(dir, cache);
    shields.disable_sites(settings::load_disabled_sites());
    shields
}
