//! `scannix://localhost/<page-id>/<thumb|view|original|uncropped|mask>`: serves page images of the
//! open session. `thumb` and `view` are files; `original` (the scan as it came, only turned) and
//! `uncropped` (all edits but the crop) are made on demand. Only pages in the current session, plus
//! `/preview` (the latest flatbed preview) and `/library/<id>` (thumbnails of exported files the
//! library knows), are reachable; nothing else on disk.

use scannix_core::model::PageEdits;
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
    // `/library/<id>`: the thumbnail of an exported file (only ids the library knows).
    if let Some(id) = path.trim_matches('/').strip_prefix("library/") {
        let id = Uuid::parse_str(id).map_err(|_| StatusCode::BAD_REQUEST)?;
        let lib = app.state::<AppState>().library.clone();
        let bytes = tokio::task::spawn_blocking(move || lib.thumb(id)).await.ok().flatten().ok_or(StatusCode::NOT_FOUND)?;
        return Response::builder()
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::CACHE_CONTROL, "max-age=31536000, immutable")
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(bytes)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
    }
    let mut parts = path.trim_start_matches('/').split('/');
    let page = parts.next().and_then(|p| Uuid::parse_str(p).ok()).ok_or(StatusCode::BAD_REQUEST)?;
    let kind = parts.next().unwrap_or_default();
    let state = app.state::<AppState>();
    let (sid, doc) = {
        let s = state.ctx.session.lock().await;
        (s.id, s.page(page).cloned().ok_or(StatusCode::NOT_FOUND)?)
    };
    let bytes = match kind {
        "thumb" | "view" => {
            let r = if kind == "thumb" { Rendition::Thumb } else { Rendition::View };
            tokio::fs::read(state.ctx.store.page_path(sid, page, r)).await.map_err(|_| StatusCode::NOT_FOUND)?
        }
        "original" | "uncropped" => {
            let edits = if kind == "original" {
                PageEdits { quarter_turns: doc.edits.quarter_turns, ..Default::default() }
            } else {
                PageEdits { crop: None, ..doc.edits }
            };
            let store = state.ctx.store.clone();
            tokio::task::spawn_blocking(move || -> Option<Vec<u8>> {
                let img = store.render_on_demand(sid, page, &edits).ok()?;
                let mut out = std::io::Cursor::new(Vec::new());
                img.to_rgb8().write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
                Some(out.into_inner())
            })
            .await
            .ok()
            .flatten()
            .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?
        }
        "mask" => {
            let store = state.ctx.store.clone();
            let edits = doc.edits.clone();
            let png = tokio::task::spawn_blocking(move || store.restore_mask_png(sid, page, &edits).ok())
                .await
                .ok()
                .flatten()
                .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
            return Response::builder()
                .header(header::CONTENT_TYPE, "image/png")
                .header(header::CACHE_CONTROL, "max-age=31536000, immutable")
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(png)
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
        }
        _ => return Err(StatusCode::BAD_REQUEST),
    };
    Response::builder()
        .header(header::CONTENT_TYPE, "image/jpeg")
        // Renditions change only when edits change; the UI adds a version query for that.
        .header(header::CACHE_CONTROL, "max-age=31536000, immutable")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(bytes)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}
