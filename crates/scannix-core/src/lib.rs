//! Scannix core: platform-neutral scanning, session, grouping and imaging logic.
//!
//! The Tauri shell (and later the Android host) only wires these pieces to a UI. Hardware access
//! lives behind the traits in [`backend`]; adding a platform means adding one adapter there.

pub mod backend;
pub mod config;
pub mod duplex;
pub mod error;
pub mod export;
pub mod grouping;
pub mod history;
pub mod imaging;
pub mod library;
pub mod limits;
pub mod model;
pub mod redact;
pub mod scan;
pub mod session;
pub mod settings;

pub use error::{Error, Result};
