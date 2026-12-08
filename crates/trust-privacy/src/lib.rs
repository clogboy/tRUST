//! Privacy layer: everything that decides what a page may load, kept apart
//! from Servo so it can be built and unit-tested quickly.

mod omnibox;
mod url_clean;

pub use omnibox::resolve_input;
pub use url_clean::clean_url;

use std::collections::HashSet;
use std::path::Path;

use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::Engine;
use url::Url;

/// Content blocker built from uBO / EasyList filter lists.
pub struct Shields {
    engine: Engine,
    rule_lists: usize,
    /// Sites (registrable host) where the user switched blocking off.
    allowed_sites: HashSet<String>,
}

impl Shields {
    /// Build from list texts (each one a complete filter list).
    pub fn from_lists<S: Into<String>>(lists: impl IntoIterator<Item = S>) -> Self {
        let mut set = FilterSet::new(false);
        let mut count = 0;
        for text in lists {
            set.add_filter_list(text.into(), ParseOptions::default());
            count += 1;
        }
        Self {
            engine: Engine::new_with_filter_set(set),
            rule_lists: count,
            allowed_sites: HashSet::new(),
        }
    }

    /// Load every `*.txt` in `dir` (filled by `scripts/fetch-filters.sh`).
    /// A missing folder gives a blocker without rules, and a warning.
    pub fn from_dir(dir: &Path) -> Self {
        let mut texts = Vec::new();
        match std::fs::read_dir(dir) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().is_some_and(|e| e == "txt") {
                        match std::fs::read_to_string(&path) {
                            Ok(text) => texts.push(text),
                            Err(e) => log::warn!("skipping {}: {e}", path.display()),
                        }
                    }
                }
            }
            Err(e) => log::warn!("no filter lists in {} ({e}): blocking nothing", dir.display()),
        }
        let shields = Self::from_lists(texts);
        log::info!("loaded {} filter lists from {}", shields.rule_lists, dir.display());
        shields
    }

    pub fn list_count(&self) -> usize {
        self.rule_lists
    }

    /// Should this request be cancelled?
    /// `source` is the page that makes the request (the top-level document);
    /// `method` is the HTTP method (for `$method=` filters).
    pub fn should_block(
        &self,
        request_url: &Url,
        source: Option<&Url>,
        is_document: bool,
        method: &str,
    ) -> bool {
        if !matches!(request_url.scheme(), "http" | "https") {
            return false;
        }
        if let Some(src) = source {
            if self.allowed_sites.contains(&site_key(src)) {
                return false;
            }
        }
        let source_str = source.map(Url::as_str).unwrap_or("");
        let kind = if is_document { "document" } else { guess_request_type(request_url) };
        match Request::new(request_url.as_str(), source_str, kind, method) {
            Ok(req) => self.engine.check_network_request(&req).should_block(),
            Err(_) => false,
        }
    }

    pub fn is_enabled_for(&self, page: &Url) -> bool {
        !self.allowed_sites.contains(&site_key(page))
    }

    pub fn set_enabled_for(&mut self, page: &Url, enabled: bool) {
        let key = site_key(page);
        if enabled {
            self.allowed_sites.remove(&key);
        } else {
            self.allowed_sites.insert(key);
        }
    }
}

fn site_key(url: &Url) -> String {
    url.host_str().unwrap_or_default().trim_start_matches("www.").to_owned()
}

/// Servo does not tell us the resource type, so guess it from the path.
/// Good enough for `$script`/`$image` style options in filter lists.
fn guess_request_type(url: &Url) -> &'static str {
    let path = url.path().to_ascii_lowercase();
    let ext = path.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match ext {
        "js" | "mjs" => "script",
        "css" => "stylesheet",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "svg" | "ico" => "image",
        "woff" | "woff2" | "ttf" | "otf" => "font",
        "mp4" | "webm" | "mp3" | "ogg" | "m3u8" => "media",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn blocks_listed_tracker_and_honours_site_toggle() {
        let mut shields = Shields::from_lists(["||tracker.example^", "@@||tracker.example/ok.js"]);
        let page = url("https://news.example/article");

        assert!(shields.should_block(
            &url("https://tracker.example/t.js"),
            Some(&page),
            false,
            "GET"
        ));
        assert!(!shields.should_block(
            &url("https://tracker.example/ok.js"),
            Some(&page),
            false,
            "GET"
        ));
        assert!(!shields.should_block(
            &url("https://cdn.example/app.js"),
            Some(&page),
            false,
            "GET"
        ));

        shields.set_enabled_for(&page, false);
        assert!(!shields.should_block(
            &url("https://tracker.example/t.js"),
            Some(&page),
            false,
            "GET"
        ));
    }

    #[test]
    fn never_blocks_local_schemes() {
        let shields = Shields::from_lists(["*"]);
        assert!(!shields.should_block(&url("file:///tmp/ui/index.html"), None, true, "GET"));
    }
}
