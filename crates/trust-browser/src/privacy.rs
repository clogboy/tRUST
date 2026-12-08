//! Per-window privacy state: the filter engine plus the blocked count for the
//! current page.
//!
//! THREAD: UI thread. Every page request currently hops here through
//! `WebViewDelegate::load_web_resource` (Servo calls the delegate on the UI
//! thread). TEMPORARY: see CLAUDE.md, architecture rule 2 (move blocking into
//! Servo's network layer).

use std::cell::{Cell, RefCell};

use trust_privacy::Shields;
use url::Url;

pub struct PagePrivacy {
    shields: RefCell<Shields>,
    blocked: Cell<u32>,
}

impl PagePrivacy {
    pub fn new(shields: Shields) -> Self {
        Self { shields: RefCell::new(shields), blocked: Cell::new(0) }
    }

    /// Decide on one request of `page`; counts what it blocks.
    pub fn should_block(&self, request: &Url, page: Option<&Url>, method: &str) -> bool {
        let block = self.shields.borrow().should_block(request, page, false, method);
        if block {
            self.blocked.set(self.blocked.get() + 1);
        }
        block
    }

    pub fn blocked(&self) -> u32 {
        self.blocked.get()
    }

    /// A new page started loading.
    pub fn reset_count(&self) {
        self.blocked.set(0);
    }

    pub fn is_enabled_for(&self, page: &Url) -> bool {
        self.shields.borrow().is_enabled_for(page)
    }

    /// Flip blocking for the site of `page`; returns the new state.
    pub fn toggle_for(&self, page: &Url) -> bool {
        let mut shields = self.shields.borrow_mut();
        let enabled = !shields.is_enabled_for(page);
        shields.set_enabled_for(page, enabled);
        enabled
    }
}
