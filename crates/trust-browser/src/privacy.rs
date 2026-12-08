//! Per-window privacy state: the filter engine plus the blocked count for the
//! current page.
//!
//! THREADS: the engine is loaded on a background thread ("filter-engine") at
//! start-up, in parallel with Servo; see `start_loading`. Decisions are made on
//! the UI thread: every page request hops here through
//! `WebViewDelegate::load_web_resource`. TEMPORARY: see CLAUDE.md, architecture
//! rule 2 (move blocking into Servo's network layer).

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use trust_privacy::{Shields, Verdict};
use url::Url;

pub struct PagePrivacy {
    /// `None` until the background load has been received.
    shields: RefCell<Option<Shields>>,
    loading: RefCell<Option<Receiver<Shields>>>,
    blocked: Cell<u32>,
    filters_dir: PathBuf,
    cache_dir: Option<PathBuf>,
}

impl PagePrivacy {
    /// Start loading the engine on a background thread: from the cached,
    /// serialised engine when the lists are unchanged, else by parsing them
    /// (and caching the result). Returns at once.
    pub fn start_loading(filters_dir: PathBuf) -> Self {
        let cache_dir = dirs::cache_dir().map(|d| d.join("trust-browser"));
        let (sender, receiver) = mpsc::channel();
        let (dir, cache) = (filters_dir.clone(), cache_dir.clone());
        let spawned = std::thread::Builder::new().name("filter-engine".into()).spawn(move || {
            let _ = sender.send(Shields::load_cached(&dir, cache.as_deref()));
        });
        if let Err(e) = &spawned {
            log::error!("cannot start the filter-engine thread ({e}); will load on first use");
        }
        Self {
            shields: RefCell::new(None),
            loading: RefCell::new(spawned.ok().map(|_| receiver)),
            blocked: Cell::new(0),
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
                Shields::load_cached(&self.filters_dir, self.cache_dir.as_deref())
            });
            let ms = waited.elapsed().as_millis();
            if ms > 0 {
                log::info!("waited {ms} ms for the filter engine");
            }
            *shields = Some(loaded);
        }
        f(shields.as_mut().expect("loaded above"))
    }

    /// Decide on one request of `page`; counts what it stops (blocked or replaced).
    pub fn check(&self, request: &Url, page: Option<&Url>, method: &str) -> Verdict {
        let verdict = self.with_shields(|s| s.check(request, page, false, method));
        if verdict.stops_request() {
            self.blocked.set(self.blocked.get() + 1);
        }
        verdict
    }

    pub fn blocked(&self) -> u32 {
        self.blocked.get()
    }

    /// A new page started loading.
    pub fn reset_count(&self) {
        self.blocked.set(0);
    }

    pub fn is_enabled_for(&self, page: &Url) -> bool {
        self.with_shields(|s| s.is_enabled_for(page))
    }

    /// Flip blocking for the site of `page`; returns the new state.
    pub fn toggle_for(&self, page: &Url) -> bool {
        self.with_shields(|s| {
            let enabled = !s.is_enabled_for(page);
            s.set_enabled_for(page, enabled);
            enabled
        })
    }
}
