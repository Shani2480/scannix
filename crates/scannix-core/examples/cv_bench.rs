//! Timing of the clean-up steps on mock pages: `cargo run --release -p scannix-core --example cv_bench`.
use std::time::Instant;

use scannix_core::backend::mock::render::{SideContent, render_flatbed, render_sheet_side};
use scannix_core::imaging::{detect, edit};
use scannix_core::model::PageEdits;
use scannix_core::session::render_view;

fn main() {
    let page = render_sheet_side(&SideContent::Text { title: "Energy bill".into(), page: 1 }, 300, 5, 1.2);
    let t = Instant::now();
    let found = edit::auto_straighten(&page);
    println!("auto_straighten 300 dpi A4: {:?} in {:?}", found, t.elapsed());
    let (deskew, crop) = found.unwrap_or_default();
    let t = Instant::now();
    let _ = render_view(&page, &PageEdits { deskew_deg: deskew, crop, ..Default::default() });
    println!("render_view with tilt: {:?}", t.elapsed());
    let bed = render_flatbed(300, 11);
    let t = Instant::now();
    let items = detect::detect_items(&bed, 300);
    println!("detect_items 300 dpi bed: {} items in {:?}", items.len(), t.elapsed());
    let t = Instant::now();
    for r in &items {
        let _ = edit::extract_region(&bed, r);
    }
    println!("extract all: {:?}", t.elapsed());
}
