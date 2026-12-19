//! `scannix://localhost/<page-id>/<thumb|view>`: serves page renditions of the open session.
//! Only these two renditions of pages in the current session, plus `/preview` (the latest flatbed
//! preview), are reachable; nothing else on disk.

use scannix_core::session::Rendition;
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};
use uuid::Uuid;

use crate::state::AppState;

pub fn handle<R: Runtime>(ctx: UriSchemeContext<'_, R>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let app = ctx.app_handle().clone();
    let path = percent_encoding::percent_decode_str(request.uri().path()).decode_utf8_lossy().into_owned();
    tauri::async_runtime::spawn(async move {
        responder.respond(serve(&app, &path).await.unwrap_or_else(|status| {
            Response::builder().status(status).body(Vec::new()).unwrap()
        }));
    });
}

async fn serve<R: Runtime>(app: &tauri::AppHandle<R>, path: &str) -> Result<Response<Vec<u8>>, StatusCode> {
    if path.trim_matches('/') == "preview" {
        let state = app.state::<AppState>();
        let bytes = tokio::fs::read(state.ctx.store.root().join(scannix_core::scan::PREVIEW_FILE))
            .await
            .map_err(|_| StatusCode::NOT_FOUND)?;
        return Response::builder()
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::CACHE_CONTROL, "no-store")
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(bytes)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
    }
    let mut parts = path.trim_start_matches('/').split('/');
    let page = parts.next().and_then(|p| Uuid::parse_str(p).ok()).ok_or(StatusCode::BAD_REQUEST)?;
    let rendition = match parts.next() {
        Some("thumb") => Rendition::Thumb,
        Some("view") => Rendition::View,
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    let state = app.state::<AppState>();
    let file = {
        let s = state.ctx.session.lock().await;
        if s.page(page).is_none() {
            return Err(StatusCode::NOT_FOUND);
        }
        state.ctx.store.page_path(s.id, page, rendition)
    };
    let bytes = tokio::fs::read(file).await.map_err(|_| StatusCode::NOT_FOUND)?;
    Response::builder()
        .header(header::CONTENT_TYPE, "image/jpeg")
        // Renditions change only when edits change; the UI adds a version query for that.
        .header(header::CACHE_CONTROL, "max-age=31536000, immutable")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(bytes)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
