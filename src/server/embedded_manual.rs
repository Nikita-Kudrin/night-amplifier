//! Serves the VitePress manual from assets embedded at compile time.
//!
//! The `manual/.vitepress/dist/` directory is baked into the
//! binary via `rust_embed`.

use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::Embed;

use super::embedded_assets::{respond, Asset, AssetBundle};

#[derive(Embed)]
#[folder = "manual/.vitepress/dist/"]
struct ManualAssets;

impl AssetBundle for ManualAssets {
    fn get(path: &str) -> Option<Asset> {
        <Self as Embed>::get(path).map(|file| Asset {
            sha256: file.metadata.sha256_hash(),
            data: file.data,
        })
    }
}

/// Axum handler that serves files from the embedded `manual/.vitepress/dist/` bundle.
pub async fn serve_manual(uri: Uri, headers: HeaderMap) -> Response {
    serve_from::<ManualAssets>(&uri, &headers)
}

fn serve_from<B: AssetBundle>(uri: &Uri, headers: &HeaderMap) -> Response {
    let path = uri.path().trim_start_matches("/night-amplifier").trim_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    // VitePress links pages without their extension: `/stacking` is `stacking.html`.
    let pages = [path.to_string(), format!("{path}.html"), format!("{path}/index.html")];
    if let Some((file, page)) = pages.iter().find_map(|page| B::get(page).map(|file| (file, page))) {
        return respond(file, page, headers);
    }
    match B::get("404.html") {
        Some(page) => (StatusCode::NOT_FOUND, [(header::CONTENT_TYPE, "text/html")], page.data.into_owned()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    /// Shaped like VitePress's build, which a checkout need not have made.
    struct Fixture;

    impl AssetBundle for Fixture {
        fn get(path: &str) -> Option<Asset> {
            let data: &'static [u8] = match path {
                "index.html" => b"home",
                "stacking.html" => b"stacking",
                "guides/index.html" => b"guides",
                "404.html" => b"no such page",
                "assets/app.CWtFmPSr.js" => b"export {}",
                _ => return None,
            };
            Some(Asset { data: data.into(), sha256: Sha256::digest(data).into() })
        }
    }

    async fn get(path: &str, if_none_match: Option<&str>) -> (StatusCode, HeaderMap, String) {
        let mut headers = HeaderMap::new();
        if let Some(tag) = if_none_match {
            headers.insert(header::IF_NONE_MATCH, tag.parse().unwrap());
        }
        let response = serve_from::<Fixture>(&path.parse().unwrap(), &headers);
        let (parts, body) = response.into_parts();
        let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        (parts.status, parts.headers, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn pages_are_served_with_and_without_their_extension() {
        for (path, page) in [
            ("/", "home"),
            ("/night-amplifier/", "home"),
            ("/stacking", "stacking"),
            ("/stacking.html", "stacking"),
            ("/guides/", "guides"),
        ] {
            let (status, headers, body) = get(path, None).await;
            assert_eq!((status, body.as_str()), (StatusCode::OK, page), "{path}");
            assert_eq!(headers[header::CONTENT_TYPE], "text/html", "{path}");
        }
    }

    #[tokio::test]
    async fn a_missing_page_is_a_404_with_the_manuals_own_page() {
        let (status, headers, body) = get("/no-such-page", None).await;

        assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, "no such page"));
        assert_eq!(headers[header::CONTENT_TYPE], "text/html");
        // Nothing to revalidate: the page may exist after an update.
        assert!(!headers.contains_key(header::ETAG));
    }

    #[tokio::test]
    async fn a_page_already_held_is_not_sent_again() {
        let (_, headers, _) = get("/stacking", None).await;
        let etag = headers.get(header::ETAG).expect("a validator").to_str().unwrap();
        assert_eq!(headers[header::CACHE_CONTROL], "no-cache");

        let (status, _, body) = get("/stacking", Some(etag)).await;
        assert_eq!((status, body.as_str()), (StatusCode::NOT_MODIFIED, ""));

        let (_, headers, _) = get("/assets/app.CWtFmPSr.js", None).await;
        assert!(headers[header::CACHE_CONTROL].to_str().unwrap().contains("immutable"));
    }
}
