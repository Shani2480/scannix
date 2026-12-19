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
    #[error("paper jam: clear the feeder and try again")]
    PaperJam,
    #[error("the scanner cover is open")]
    CoverOpen,
    /// The scanner can't be reached (switched off, asleep, other network).
    #[error("{0}")]
    Unreachable(String),
    #[error("scan cancelled")]
    Cancelled,
    #[error("page not found")]
    PageNotFound,
    #[error("group not found")]
    GroupNotFound,
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Device(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Image(#[from] image::ImageError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
