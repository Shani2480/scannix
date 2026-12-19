//! Write the mock scanner's test pages as PNGs: `cargo run -p scannix-core --example render_mock -- <dir>`.
use scannix_core::backend::mock::{feeder_stack, render};

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    render::render_flatbed(100, 1).save(format!("{dir}/flatbed.png")).unwrap();
    for (i, s) in feeder_stack().iter().enumerate() {
        render::render_sheet_side(&s.front, 100, i as u64, 1.2).save(format!("{dir}/sheet{}_front.png", i + 1)).unwrap();
    }
}
