//! Stub for a later platform adapter: Android: a Kotlin Tauri plugin exposing the camera and Mopria/eSCL discovery through JNI.
//!
//! It will implement [`super::ScannerDiscovery`], [`super::ScannerDevice`] and [`super::ScanJob`]
//! exactly like the mock and the Linux backends. eSCL network scanning already works on this
//! platform through the shared, pure-Rust eSCL backend, so this adapter only adds local devices.

use std::sync::Arc;

use async_trait::async_trait;

use super::{ScannerDevice, ScannerDiscovery};
use crate::model::{ScannerInfo, Transport};
use crate::{Error, Result};

#[derive(Default)]
pub struct Discovery;

#[async_trait]
impl ScannerDiscovery for Discovery {
    fn transport(&self) -> Transport {
        Transport::AndroidBridge
    }

    async fn discover(&self) -> Result<Vec<ScannerInfo>> {
        Ok(Vec::new())
    }

    async fn open(&self, id: &str) -> Result<Arc<dyn ScannerDevice>> {
        Err(Error::ScannerNotFound(id.to_string()))
    }
}
