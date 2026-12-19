//! Run a fake eSCL network scanner for trying Scannix without hardware:
//! `cargo run -p scannix-core --example fake_escl -- [port]` (default 8765), then in Scannix use
//! "Add scanner" with `127.0.0.1:8765`.

#[path = "../tests/support/fake_escl.rs"]
mod fake_escl;

#[tokio::main]
async fn main() {
    let port = std::env::args().nth(1).unwrap_or_else(|| "8765".into());
    let (addr, _state) = fake_escl::start_on(&format!("127.0.0.1:{port}"), fake_escl::FakeOptions::default()).await;
    println!("Fake eSCL scanner on http://{addr}/eSCL/ (Ctrl+C to stop)");
    tokio::signal::ctrl_c().await.ok();
}
