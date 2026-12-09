//! UI assets compiled into the binary.
//!
//! No asset is loaded from disk or the network at runtime. Paths are a fixed
//! allow-list; everything else is a 404.

/// One embedded asset.
#[derive(Clone, Copy, Debug)]
pub struct Asset {
    /// UTF-8 content.
    pub content: &'static str,
    /// MIME type.
    pub content_type: &'static str,
}

const INDEX: Asset = Asset {
    content: include_str!("../../../assets/index.html"),
    content_type: "text/html; charset=utf-8",
};
const CSS: Asset = Asset {
    content: include_str!("../../../assets/app.css"),
    content_type: "text/css; charset=utf-8",
};
const API_JS: Asset = Asset {
    content: include_str!("../../../assets/api.js"),
    content_type: "text/javascript; charset=utf-8",
};
const DIAGRAM_JS: Asset = Asset {
    content: include_str!("../../../assets/diagram.js"),
    content_type: "text/javascript; charset=utf-8",
};
const CHARTS_JS: Asset = Asset {
    content: include_str!("../../../assets/charts.js"),
    content_type: "text/javascript; charset=utf-8",
};
const APP_JS: Asset = Asset {
    content: include_str!("../../../assets/app.js"),
    content_type: "text/javascript; charset=utf-8",
};

/// Look up a static asset by request path.
pub fn get(path: &str) -> Option<Asset> {
    match path {
        "/" | "/index.html" => Some(INDEX),
        "/app.css" => Some(CSS),
        "/api.js" => Some(API_JS),
        "/diagram.js" => Some(DIAGRAM_JS),
        "/charts.js" => Some(CHARTS_JS),
        "/app.js" => Some(APP_JS),
        _ => None,
    }
}

/// Names of all embedded assets, used by tests and diagnostics.
pub const PATHS: [&str; 6] = [
    "/",
    "/app.css",
    "/api.js",
    "/diagram.js",
    "/charts.js",
    "/app.js",
];

/// Total embedded asset bytes.
pub fn total_bytes() -> usize {
    PATHS
        .iter()
        .filter_map(|path| get(path))
        .map(|asset| asset.content.len())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_path_resolves() {
        for path in PATHS {
            let asset = get(path).expect("asset");
            assert!(!asset.content.is_empty());
            assert!(!asset.content_type.is_empty());
        }
        assert!(get("/nope").is_none());
        assert!(total_bytes() > 10_000);
    }

    #[test]
    fn index_references_only_local_assets() {
        let html = INDEX.content;
        assert!(html.contains("/app.css"));
        assert!(html.contains("/api.js"));
        assert!(html.contains("/diagram.js"));
        assert!(html.contains("/charts.js"));
        assert!(html.contains("/app.js"));
        assert!(!html.contains("src=\"http"));
        assert!(!html.contains("href=\"http"));
        assert!(!html.contains("cdn."));
    }

    #[test]
    fn assets_have_no_external_fetches() {
        for asset in [CSS, API_JS, DIAGRAM_JS, CHARTS_JS, APP_JS] {
            let content = asset.content;
            assert!(!content.contains("@import"));
            assert!(!content.contains("url(http"));
            assert!(!content.contains("fetch(\"http"));
            assert!(!content.contains("fetch('http"));
            assert!(!content.contains("fonts.googleapis"));
            // The SVG namespace string is not a network request and is allowed.
        }
    }

    #[test]
    fn javascript_avoids_dynamic_html_injection() {
        for asset in [API_JS, DIAGRAM_JS, CHARTS_JS, APP_JS] {
            assert!(
                !asset.content.contains("innerHTML"),
                "use textContent for user data"
            );
            assert!(!asset.content.contains("insertAdjacentHTML"));
            assert!(!asset.content.contains("document.write"));
        }
    }
}
