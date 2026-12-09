//! Privacy layer: everything that decides what a page may load, kept apart
//! from Servo so it can be built and unit-tested quickly.

mod omnibox;
mod resources;
mod url_clean;

pub use omnibox::resolve_input;
pub use url_clean::clean_url;

use std::collections::HashSet;
use std::path::Path;

use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::Engine;
use url::Url;

/// What to do with one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// Cancel the request: the page sees a network error.
    Block,
    /// Answer the request ourselves with a harmless stand-in (`$redirect=`),
    /// so pages that wait for a blocked script keep working.
    Redirect {
        mime: String,
        body: Vec<u8>,
    },
}

impl Verdict {
    /// Blocked or replaced: either way, nothing reaches the original server.
    pub fn stops_request(&self) -> bool {
        !matches!(self, Verdict::Allow)
    }
}

/// Content blocker built from uBO / EasyList filter lists.
pub struct Shields {
    engine: Engine,
    rule_lists: usize,
    /// Sites (registrable host) where the user switched blocking off.
    allowed_sites: HashSet<String>,
}

impl Shields {
    /// Build from list texts (each one a complete filter list). Our built-in
    /// rules and redirect resources are always added.
    pub fn from_lists<S: Into<String>>(lists: impl IntoIterator<Item = S>) -> Self {
        let mut set = FilterSet::new(false);
        let mut count = 0;
        for text in lists {
            set.add_filter_list(text.into(), ParseOptions::default());
            count += 1;
        }
        set.add_filter_list(resources::BUILTIN_RULES.to_owned(), ParseOptions::default());
        let mut engine = Engine::new_with_filter_set(set);
        engine.use_resources(resources::all());
        Self { engine, rule_lists: count, allowed_sites: HashSet::new() }
    }

    /// Load every `*.txt` in `dir` (filled by `scripts/fetch-filters.sh`).
    /// A missing folder gives a blocker without rules, and a warning.
    pub fn from_dir(dir: &Path) -> Self {
        let shields = Self::from_lists(read_lists(dir));
        log::info!("loaded {} filter lists from {}", shields.rule_lists, dir.display());
        shields
    }

    /// Like [`Shields::from_dir`], but keeps the parsed engine in `cache_dir` and
    /// reuses it while the lists are unchanged: parsing the lists takes hundreds of
    /// milliseconds, loading the cached engine only a few. Meant for a background
    /// thread at start-up. Any cache problem falls back to parsing.
    pub fn load_cached(dir: &Path, cache_dir: Option<&Path>) -> Self {
        let started = std::time::Instant::now();
        let texts = read_lists(dir);
        let cache_file =
            cache_dir.map(|c| c.join(format!("engine-{:016x}.dat", cache_key(&texts))));

        if let Some(file) = &cache_file {
            if let Ok(bytes) = std::fs::read(file) {
                let mut engine = Engine::new_with_filter_set(FilterSet::new(false));
                match engine.deserialize(&bytes) {
                    Ok(()) => {
                        engine.use_resources(resources::all());
                        log::info!(
                            "loaded {} filter lists from cache in {} ms",
                            texts.len(),
                            started.elapsed().as_millis()
                        );
                        return Self {
                            engine,
                            rule_lists: texts.len(),
                            allowed_sites: HashSet::new(),
                        };
                    }
                    Err(e) => log::warn!("discarding engine cache {} ({e:?})", file.display()),
                }
            }
        }

        let count = texts.len();
        let shields = Self::from_lists(texts);
        log::info!(
            "parsed {count} filter lists from {} in {} ms",
            dir.display(),
            started.elapsed().as_millis()
        );
        if let Some(file) = &cache_file {
            if let Err(e) = write_cache(file, &shields.engine.serialize()) {
                log::warn!("cannot write engine cache {}: {e}", file.display());
            }
        }
        shields
    }

    pub fn list_count(&self) -> usize {
        self.rule_lists
    }

    /// Decide on one request.
    /// `source` is the page that makes the request (the top-level document);
    /// `method` is the HTTP method (for `$method=` filters).
    pub fn check(
        &self,
        request_url: &Url,
        source: Option<&Url>,
        is_document: bool,
        method: &str,
    ) -> Verdict {
        if !matches!(request_url.scheme(), "http" | "https") {
            return Verdict::Allow;
        }
        if let Some(src) = source {
            if self.allowed_sites.contains(&site_key(src)) {
                return Verdict::Allow;
            }
        }
        let source_str = source.map(Url::as_str).unwrap_or("");
        let kind = if is_document { "document" } else { guess_request_type(request_url) };
        let Ok(req) = Request::new(request_url.as_str(), source_str, kind, method) else {
            return Verdict::Allow;
        };
        let result = self.engine.check_network_request(&req);
        if !result.should_block() {
            return Verdict::Allow;
        }
        match result.redirect.as_deref().and_then(resources::decode_data_url) {
            Some((mime, body)) => Verdict::Redirect { mime, body },
            None => Verdict::Block,
        }
    }

    /// Shorthand: does `check` stop this request (blocked or replaced)?
    pub fn should_block(
        &self,
        request_url: &Url,
        source: Option<&Url>,
        is_document: bool,
        method: &str,
    ) -> bool {
        self.check(request_url, source, is_document, method).stops_request()
    }

    pub fn is_enabled_for(&self, page: &Url) -> bool {
        !self.allowed_sites.contains(&site_key(page))
    }

    /// Sites where blocking is off, sorted (for saving them).
    pub fn disabled_sites(&self) -> Vec<String> {
        let mut sites: Vec<String> = self.allowed_sites.iter().cloned().collect();
        sites.sort();
        sites
    }

    /// Switch blocking off for saved sites (as given by [`Shields::disabled_sites`]).
    pub fn disable_sites<S: Into<String>>(&mut self, sites: impl IntoIterator<Item = S>) {
        self.allowed_sites.extend(sites.into_iter().map(Into::into).filter(|s| !s.is_empty()));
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

/// The `*.txt` lists in `dir`, in file-name order (so the cache key is stable).
fn read_lists(dir: &Path) -> Vec<String> {
    let mut paths: Vec<_> = match std::fs::read_dir(dir) {
        Ok(entries) => entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "txt"))
            .collect(),
        Err(e) => {
            log::warn!("no filter lists in {} ({e}): blocking nothing", dir.display());
            Vec::new()
        }
    };
    paths.sort();
    paths
        .iter()
        .filter_map(|path| match std::fs::read_to_string(path) {
            Ok(text) => Some(text),
            Err(e) => {
                log::warn!("skipping {}: {e}", path.display());
                None
            }
        })
        .collect()
}

/// Identifies one engine: the list texts, our built-in rules, and the engine
/// format. std's hasher may change between Rust releases; that only costs one
/// rebuild of the cache.
fn cache_key(texts: &[String]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    "adblock-0.13".hash(&mut hasher);
    resources::BUILTIN_RULES.hash(&mut hasher);
    texts.hash(&mut hasher);
    hasher.finish()
}

/// Write the new cache atomically (temp file + rename) and drop older ones.
fn write_cache(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = file.parent().ok_or_else(|| std::io::Error::other("cache file has no folder"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, file)?;
    for entry in std::fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path != file && name.starts_with("engine-") && name.ends_with(".dat") {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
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
    fn disabled_sites_survive_a_save_and_load() {
        let mut shields = Shields::from_lists(["||tracker.example^"]);
        shields.set_enabled_for(&url("https://www.news.example/a"), false);
        let saved = shields.disabled_sites();
        assert_eq!(saved, ["news.example"]);

        let mut restored = Shields::from_lists(["||tracker.example^"]);
        restored.disable_sites(saved);
        let page = url("https://news.example/other");
        assert!(!restored.is_enabled_for(&page));
        assert!(!restored.should_block(
            &url("https://tracker.example/t.js"),
            Some(&page),
            false,
            "GET"
        ));
        assert!(restored.is_enabled_for(&url("https://elsewhere.example/")));
    }

    #[test]
    fn blocked_tag_manager_is_replaced_by_a_stub() {
        let shields = Shields::from_lists(["||googletagmanager.com^"]);
        let page = url("https://news.example/");
        let gtm = url("https://www.googletagmanager.com/gtm.js?id=GTM-TEST");
        match shields.check(&gtm, Some(&page), false, "GET") {
            Verdict::Redirect { mime, body } => {
                assert_eq!(mime, "application/javascript");
                assert!(String::from_utf8(body).unwrap().contains("eventCallback"));
            }
            other => panic!("expected a redirect, got {other:?}"),
        }
        // Other requests to the same host stay plainly blocked.
        let ns = url("https://www.googletagmanager.com/ns.html?id=GTM-TEST");
        assert_eq!(shields.check(&ns, Some(&page), false, "GET"), Verdict::Block);
    }

    #[test]
    fn redirect_rule_does_not_act_on_its_own() {
        // Without a blocking filter, the built-in redirect-rule leaves GTM alone.
        let shields = Shields::from_lists(Vec::<String>::new());
        let gtm = url("https://www.googletagmanager.com/gtm.js?id=GTM-TEST");
        assert_eq!(shields.check(&gtm, None, false, "GET"), Verdict::Allow);
    }

    #[test]
    fn list_redirects_use_our_resources() {
        let shields = Shields::from_lists(["||ads.example/pixel.gif$image,redirect=1x1.gif"]);
        let pixel = url("https://ads.example/pixel.gif");
        match shields.check(&pixel, None, false, "GET") {
            Verdict::Redirect { mime, body } => {
                assert_eq!(mime, "image/gif");
                assert!(body.starts_with(b"GIF89a"));
            }
            other => panic!("expected a redirect, got {other:?}"),
        }
    }

    #[test]
    fn engine_is_send_and_sync() {
        fn check<T: Send + Sync>() {}
        check::<Shields>();
    }

    #[test]
    fn cached_engine_blocks_the_same_and_is_reused() {
        let root = std::env::temp_dir().join(format!("equis-cache-test-{}", std::process::id()));
        let lists = root.join("lists");
        let cache = root.join("cache");
        std::fs::create_dir_all(&lists).unwrap();
        std::fs::write(lists.join("a.txt"), "||tracker.example^\n||googletagmanager.com^\n")
            .unwrap();
        let page = url("https://news.example/");
        let tracker = url("https://tracker.example/t.js");
        let gtm = url("https://www.googletagmanager.com/gtm.js?id=X");

        // First load parses and writes the cache; the second one reads it.
        for _ in 0..2 {
            let shields = Shields::load_cached(&lists, Some(&cache));
            assert_eq!(shields.check(&tracker, Some(&page), false, "GET"), Verdict::Block);
            assert!(matches!(
                shields.check(&gtm, Some(&page), false, "GET"),
                Verdict::Redirect { .. }
            ));
            assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
        }

        // A changed list gives a new cache file and removes the old one.
        std::fs::write(lists.join("a.txt"), "||other.example^\n").unwrap();
        let shields = Shields::load_cached(&lists, Some(&cache));
        assert_eq!(shields.check(&tracker, Some(&page), false, "GET"), Verdict::Allow);
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn never_blocks_local_schemes() {
        let shields = Shields::from_lists(["*"]);
        assert!(!shields.should_block(&url("file:///tmp/ui/index.html"), None, true, "GET"));
    }
}
