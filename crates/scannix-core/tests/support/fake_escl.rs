//! A fake eSCL scanner over HTTP, serving the mock scanner's pages. Used by the integration tests
//! and by `cargo run -p scannix-core --example fake_escl` for trying the app without hardware.
#![allow(dead_code)]

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use scannix_core::backend::escl::xml;
use scannix_core::backend::mock::{feeder_stack, render};

pub const CAPS: &str = include_str!("../../src/backend/escl/fixtures/caps_mfp.xml");

#[derive(Debug, Clone, Default)]
pub struct FakeOptions {
    /// Answer 503 once before the first page of each job (scanner warming up).
    pub busy_first: bool,
    /// The feeder has no paper.
    pub empty_feeder: bool,
    /// Wait this long before sending each page.
    pub page_delay: Duration,
}

#[derive(Debug, Clone)]
enum Item {
    Flatbed,
    Side(render::SideContent),
}

#[derive(Debug)]
struct Job {
    dpi: u32,
    gray: bool,
    queue: Vec<Item>,
    warmed: bool,
}

#[derive(Default)]
pub struct FakeState {
    pub opts: FakeOptions,
    jobs: HashMap<u32, Job>,
    next_id: u32,
    /// Raw `ScanSettings` bodies received, newest last.
    pub settings: Vec<String>,
    /// Jobs deleted (cancelled) by the client.
    pub deleted: Vec<u32>,
}

pub type Shared = Arc<Mutex<FakeState>>;

pub fn router(state: Shared) -> Router {
    Router::new()
        .route("/eSCL/ScannerCapabilities", get(|| async { ([(header::CONTENT_TYPE, "text/xml")], CAPS) }))
        .route("/eSCL/ScannerStatus", get(status))
        .route("/eSCL/ScanJobs", post(create_job))
        .route("/eSCL/ScanJobs/{id}/NextDocument", get(next_document))
        .route("/eSCL/ScanJobs/{id}", delete(delete_job))
        .with_state(state)
}

/// Start on a free localhost port. Returns the address and the shared state.
pub async fn start(opts: FakeOptions) -> (SocketAddr, Shared) {
    start_on("127.0.0.1:0", opts).await
}

pub async fn start_on(bind: &str, opts: FakeOptions) -> (SocketAddr, Shared) {
    let state: Shared = Arc::new(Mutex::new(FakeState { opts, next_id: 1, ..Default::default() }));
    let listener = tokio::net::TcpListener::bind(bind).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = router(state.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (addr, state)
}

async fn status(State(s): State<Shared>) -> impl IntoResponse {
    let state = if s.lock().unwrap().jobs.is_empty() { "Idle" } else { "Processing" };
    let body = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><scan:ScannerStatus xmlns:scan="http://schemas.hp.com/imaging/escl/2011/05/03" xmlns:pwg="http://www.pwg.org/schemas/2010/12/sm"><pwg:Version>2.63</pwg:Version><pwg:State>{state}</pwg:State><scan:AdfState>ScannerAdfLoaded</scan:AdfState></scan:ScannerStatus>"#
    );
    ([(header::CONTENT_TYPE, "text/xml")], body)
}

async fn create_job(State(s): State<Shared>, body: String) -> Response {
    let Ok(doc) = xml::parse(&body) else { return StatusCode::BAD_REQUEST.into_response() };
    let mut st = s.lock().unwrap();
    st.settings.push(body.clone());
    if !st.jobs.is_empty() {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let feeder = doc.text_of(&["InputSource"]) == Some("Feeder");
    let duplex = doc.text_of(&["Duplex"]) == Some("true");
    let queue: Vec<Item> = if !feeder {
        vec![Item::Flatbed]
    } else if st.opts.empty_feeder {
        Vec::new()
    } else if duplex {
        feeder_stack().into_iter().flat_map(|sh| [Item::Side(sh.front), Item::Side(sh.back)]).collect()
    } else {
        feeder_stack().into_iter().map(|sh| Item::Side(sh.front)).collect()
    };
    let id = st.next_id;
    st.next_id += 1;
    st.jobs.insert(
        id,
        Job {
            dpi: doc.num_of(&["XResolution"]).unwrap_or(75.0) as u32,
            gray: doc.text_of(&["ColorMode"]).is_some_and(|m| m != "RGB24"),
            queue: queue.into_iter().rev().collect(),
            warmed: false,
        },
    );
    let mut h = HeaderMap::new();
    h.insert(header::LOCATION, format!("/eSCL/ScanJobs/{id}").parse().unwrap());
    (StatusCode::CREATED, h).into_response()
}

async fn next_document(State(s): State<Shared>, Path(id): Path<u32>) -> Response {
    let (item, dpi, gray, delay) = {
        let mut st = s.lock().unwrap();
        let busy_first = st.opts.busy_first;
        let delay = st.opts.page_delay;
        let Some(job) = st.jobs.get_mut(&id) else { return StatusCode::NOT_FOUND.into_response() };
        if busy_first && !job.warmed {
            job.warmed = true;
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        match job.queue.pop() {
            Some(item) => (item, job.dpi, job.gray, delay),
            None => {
                st.jobs.remove(&id);
                return StatusCode::NOT_FOUND.into_response();
            }
        }
    };
    if !delay.is_zero() {
        tokio::time::sleep(delay).await;
    }
    let jpeg = tokio::task::spawn_blocking(move || {
        let mut img = match item {
            Item::Flatbed => render::render_flatbed(dpi, 1),
            Item::Side(c) => render::render_sheet_side(&c, dpi, 2, 0.8),
        };
        if gray {
            img = image::DynamicImage::ImageLuma8(img.to_luma8());
        }
        let mut out = std::io::Cursor::new(Vec::new());
        img.to_rgb8().write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        out.into_inner()
    })
    .await
    .unwrap();
    ([(header::CONTENT_TYPE, "image/jpeg")], jpeg).into_response()
}

async fn delete_job(State(s): State<Shared>, Path(id): Path<u32>) -> StatusCode {
    let mut st = s.lock().unwrap();
    st.deleted.push(id);
    if st.jobs.remove(&id).is_some() { StatusCode::OK } else { StatusCode::NOT_FOUND }
}
