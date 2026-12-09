use url::Url;

use crate::clean_url;

/// Search engine for address-bar input that is not a URL. No account, no tracking.
const SEARCH_URL: &str = "https://duckduckgo.com/html/?q=";

/// Turn what the user typed into the URL to load, with tracking parameters removed.
pub fn resolve_input(input: &str) -> Url {
    let input = input.trim();
    let url = if let Ok(url) = Url::parse(input).and_then(|u| ensure_known_scheme(u, input)) {
        url
    } else if looks_like_host(input) {
        // Upgrade to HTTPS by default.
        Url::parse(&format!("https://{input}")).unwrap_or_else(|_| search(input))
    } else {
        search(input)
    };
    clean_url(&url)
}

fn ensure_known_scheme(url: Url, _input: &str) -> Result<Url, url::ParseError> {
    match url.scheme() {
        "http" | "https" | "file" | "about" | "data" => Ok(url),
        // "localhost:8080" parses with scheme "localhost": treat as host instead.
        _ => Err(url::ParseError::RelativeUrlWithoutBase),
    }
}

fn looks_like_host(input: &str) -> bool {
    !input.contains(char::is_whitespace) && (input.contains('.') || input.starts_with("localhost"))
}

fn search(terms: &str) -> Url {
    let mut url = Url::parse(SEARCH_URL).expect("valid constant");
    url.query_pairs_mut().clear().append_pair("q", terms);
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_hosts_and_searches() {
        assert_eq!(resolve_input("https://servo.org").as_str(), "https://servo.org/");
        assert_eq!(resolve_input("servo.org").as_str(), "https://servo.org/");
        assert_eq!(resolve_input("localhost:8080").as_str(), "https://localhost:8080/");
        assert!(resolve_input("rust gpu browser")
            .as_str()
            .starts_with("https://duckduckgo.com/html/?q=rust+gpu"));
    }
}
