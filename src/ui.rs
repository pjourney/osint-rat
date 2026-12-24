//! Embedded Gotham-grade web UI served alongside the localhost ontology API.
//!
//! Assets come from `web/dist` via `rust-embed`. When the SPA has not been built yet,
//! [`build.rs`] writes a minimal placeholder so Rust compiles cleanly.

use axum::body::Body;
use axum::http::{StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use rust_embed::Embed;
use serde::Serialize;

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'";
const NOSNIFF: &str = "nosniff";
const DENY: &str = "DENY";

#[derive(Embed)]
#[folder = "web/dist"]
struct UiAssets;

#[derive(Clone)]
pub struct UiState {
    pub token: String,
    pub bind: String,
    pub default_case: Option<String>,
}

#[derive(Serialize)]
struct Bootstrap {
    token: String,
    bind: String,
    default_case: Option<String>,
    version: String,
}

/// Routes for the embedded SPA: bootstrap JSON, hashed assets, and `index.html` fallback.
pub fn ui_router(state: UiState) -> Router {
    Router::new()
        .route("/ui/bootstrap", get(bootstrap))
        .route("/", get(index))
        .route("/{*path}", get(spa_or_asset))
        .with_state(state)
}

async fn bootstrap(axum::extract::State(state): axum::extract::State<UiState>) -> Json<Bootstrap> {
    Json(Bootstrap {
        token: state.token,
        bind: state.bind,
        default_case: state.default_case,
        version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

async fn index() -> Response {
    serve_index()
}

async fn spa_or_asset(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.is_empty() || path == "index.html" {
        return serve_index();
    }
    if path.starts_with("v1/")
        || path == "health"
        || path == "openapi.json"
        || path.starts_with("ui/")
    {
        return not_found();
    }
    if let Some(file) = UiAssets::get(path) {
        return embedded_file(path, file.data.as_ref(), hashed_asset(path));
    }
    // Client-side routes fall back to the SPA shell.
    if !path.contains('.') {
        return serve_index();
    }
    not_found()
}

fn serve_index() -> Response {
    match UiAssets::get("index.html") {
        Some(file) => embedded_file("index.html", file.data.as_ref(), false),
        None => (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "os-int UI assets missing; run `cd web && npm run build`",
        )
            .into_response(),
    }
}

fn embedded_file(path: &str, bytes: &[u8], immutable: bool) -> Response {
    let mime = mime_for_path(path);
    let cache = if immutable {
        "public, max-age=31536000, immutable"
    } else if path == "index.html" {
        "no-cache"
    } else {
        "public, max-age=3600"
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, cache)
        .header(header::X_CONTENT_TYPE_OPTIONS, NOSNIFF)
        .header(header::X_FRAME_OPTIONS, DENY)
        .header(header::CONTENT_SECURITY_POLICY, CSP)
        .body(Body::from(bytes.to_vec()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn hashed_asset(path: &str) -> bool {
    path.starts_with("assets/")
}

fn mime_for_path(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if lower.ends_with(".js") || lower.ends_with(".mjs") {
        "application/javascript; charset=utf-8"
    } else if lower.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".woff2") {
        "font/woff2"
    } else if lower.ends_with(".woff") {
        "font/woff"
    } else if lower.ends_with(".json") || lower.ends_with(".map") {
        "application/json"
    } else if lower.ends_with(".ico") {
        "image/x-icon"
    } else {
        "application/octet-stream"
    }
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        "not found",
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_types_cover_spa_assets() {
        assert!(mime_for_path("index.html").starts_with("text/html"));
        assert!(mime_for_path("assets/index-abc.js").contains("javascript"));
        assert!(mime_for_path("assets/index-abc.css").starts_with("text/css"));
        assert_eq!(mime_for_path("icon.svg"), "image/svg+xml");
    }

    #[test]
    fn hashed_assets_are_under_assets_prefix() {
        assert!(hashed_asset("assets/index-deadbeef.js"));
        assert!(!hashed_asset("index.html"));
    }
}
