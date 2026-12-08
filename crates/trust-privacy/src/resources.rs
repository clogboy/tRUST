//! Neutral replacements ("redirect resources") for blocked requests, so a page
//! that waits for a tracker script keeps working while nothing reaches the
//! tracker. Filter lists name them with `$redirect=` / `$redirect-rule=`, using
//! uBlock Origin's resource names.
//!
//! Written for tRUST (MPL-2.0). uBO's own resources are GPL-3.0 and are not used
//! here; see LICENSING.md before bundling them.

use adblock::resources::{MimeType, PermissionMask, Resource, ResourceType};
use base64::{prelude::BASE64_STANDARD, Engine as _};

/// Rules we always apply on top of the filter lists. `redirect-rule` only acts
/// when another filter already blocks the request: it turns "fail" into "serve a
/// harmless stand-in".
pub const BUILTIN_RULES: &str = "\
! tRUST built-in: keep pages working when their tag manager / analytics is blocked.
||googletagmanager.com/gtm.js$script,redirect-rule=googletagmanager_gtm.js
||googletagmanager.com/gtag/js$script,redirect-rule=googletagmanager_gtm.js
||google-analytics.com/analytics.js$script,redirect-rule=google-analytics_analytics.js
||google-analytics.com/ga.js$script,redirect-rule=google-analytics_analytics.js
";

/// Google Tag Manager / gtag stand-in. Pages often push events with an
/// `eventCallback` (or gtag's `event_callback`) and wait for it before going on
/// (consent walls, forms, outbound links): call those callbacks, do nothing else.
const GTM: &str = r#"(function () {
  'use strict';
  var noop = function () {};
  var fire = function (item) {
    if (!item || typeof item !== 'object') { return; }
    var cb = item.eventCallback;
    if (typeof cb === 'function') { item.eventCallback = noop; setTimeout(cb, 1); }
    // gtag('event', name, { event_callback: fn }) arrives as an arguments object.
    var params = item[2];
    if (params && typeof params === 'object' && typeof params.event_callback === 'function') {
      var ecb = params.event_callback; params.event_callback = noop; setTimeout(ecb, 1);
    }
  };
  var dl = window.dataLayer;
  if (Array.isArray(dl)) {
    dl.forEach(fire);
    var push = dl.push;
    dl.push = function () {
      for (var i = 0; i < arguments.length; i++) { fire(arguments[i]); }
      return push.apply(dl, arguments);
    };
  }
  window.google_tag_manager = window.google_tag_manager || {};
  window.google_tag_data = window.google_tag_data || {};
})();
"#;

/// Google Analytics (analytics.js / ga.js) stand-in: a `ga()` that accepts every
/// call and runs `hitCallback`s, so links and forms that wait for a hit still work.
const ANALYTICS: &str = r#"(function () {
  'use strict';
  var noop = function () {};
  var tracker = { get: noop, set: noop, send: noop };
  var ga = function () {
    var last = arguments[arguments.length - 1];
    if (last && typeof last === 'object' && typeof last.hitCallback === 'function') {
      setTimeout(last.hitCallback, 1);
    } else if (typeof last === 'function') {
      setTimeout(function () { last(tracker); }, 1);
    }
  };
  ga.create = function () { return tracker; };
  ga.getByName = function () { return tracker; };
  ga.getAll = function () { return [tracker]; };
  ga.remove = noop;
  ga.loaded = true;
  var queued = window.ga && window.ga.q;
  window.ga = ga;
  window[window.GoogleAnalyticsObject || 'ga'] = ga;
  if (Array.isArray(queued)) { queued.forEach(function (args) { ga.apply(null, args); }); }
  window._gaq = window._gaq || { push: noop };
})();
"#;

/// 1x1 transparent GIF.
const GIF_1X1: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xff, 0xff, 0xff, 0x21, 0xf9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x01, 0x00, 0x00, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3b,
];

fn resource(name: &str, aliases: &[&str], mime: MimeType, content: &[u8]) -> Resource {
    Resource {
        name: name.to_owned(),
        aliases: aliases.iter().map(|a| (*a).to_owned()).collect(),
        kind: ResourceType::Mime(mime),
        content: BASE64_STANDARD.encode(content),
        dependencies: Vec::new(),
        permission: PermissionMask::default(),
    }
}

/// Every resource we provide, under uBO's names and aliases.
pub fn all() -> Vec<Resource> {
    use MimeType::*;
    vec![
        resource(
            "googletagmanager_gtm.js",
            &["googletagmanager.com/gtm.js"],
            ApplicationJavascript,
            GTM.as_bytes(),
        ),
        resource(
            "google-analytics_analytics.js",
            &["google-analytics.com/analytics.js", "googletagmanager_gtag.js"],
            ApplicationJavascript,
            ANALYTICS.as_bytes(),
        ),
        resource("noop.js", &["noopjs"], ApplicationJavascript, b"(function () {})();\n"),
        resource("noop.txt", &["nooptext"], TextPlain, b""),
        resource("noop.css", &["noopcss"], TextCss, b""),
        resource("noop.html", &["noopframe"], TextHtml, b"<!DOCTYPE html>\n"),
        resource("noop.json", &["noopjson"], ApplicationJson, b"{}"),
        resource("empty", &[], TextPlain, b""),
        resource("1x1.gif", &["1x1-transparent.gif"], ImageGif, GIF_1X1),
    ]
}

/// A redirect as the engine reports it: a `data:<mime>;base64,<payload>` URL.
/// Returns the MIME type and the decoded body.
pub fn decode_data_url(data_url: &str) -> Option<(String, Vec<u8>)> {
    let rest = data_url.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?;
    let body = BASE64_STANDARD.decode(payload).ok()?;
    Some((mime.to_owned(), body))
}
