use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("scanner not found: {0}")]
    ScannerNotFound(String),
    #[error("the scanner does not support {0}")]
    Unsupported(String),
    #[error("the scanner is busy")]
    Busy,
    #[error("the feeder is empty")]
    FeederEmpty,
    #[error("scan cancelled")]
    Cancelled,
    #[error("page not found")]
    PageNotFound,
    #[error("group not found")]
    GroupNotFound,
    #[error("{0}")]
    Invalid(String),
    #[error("device error: {0}")]
    Device(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Image(#[from] image::ImageError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
