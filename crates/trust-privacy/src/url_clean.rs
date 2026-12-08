use url::Url;

/// Query parameters that only exist to track people across sites.
const TRACKING_PARAMS: &[&str] = &[
    "fbclid",
    "gclid",
    "gclsrc",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "yclid",
    "twclid",
    "ttclid",
    "li_fat_id",
    "igshid",
    "mc_cid",
    "mc_eid",
    "_hsenc",
    "_hsmi",
    "mkt_tok",
    "oly_anon_id",
    "oly_enc_id",
    "vero_id",
    "rb_clickid",
    "s_cid",
];

fn is_tracking(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("utm_") || TRACKING_PARAMS.contains(&name.as_str())
}

/// Remove tracking parameters. Returns the URL unchanged when there are none.
pub fn clean_url(url: &Url) -> Url {
    // Re-encoding a query can change it (e.g. %20 -> +), so leave it alone
    // unless there is something to remove.
    if !url.query_pairs().any(|(k, _)| is_tracking(&k)) {
        return url.clone();
    }
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| !is_tracking(k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    let mut out = url.clone();
    if kept.is_empty() {
        out.set_query(None);
    } else {
        out.query_pairs_mut().clear().extend_pairs(kept);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_trackers_keeps_the_rest() {
        let u = Url::parse("https://a.example/p?id=7&utm_source=x&fbclid=y").unwrap();
        assert_eq!(clean_url(&u).as_str(), "https://a.example/p?id=7");
        let u = Url::parse("https://a.example/p?utm_medium=x").unwrap();
        assert_eq!(clean_url(&u).as_str(), "https://a.example/p");
    }
}
