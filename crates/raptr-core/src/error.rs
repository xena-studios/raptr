use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("network request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("{action} {path}: {source}")]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("download was corrupted (checksum mismatch for {0})")]
    Checksum(String),
    #[error("couldn't read {path}: {message}")]
    Config { path: PathBuf, message: String },
    #[error("no server with id {0}")]
    UnknownServer(String),
    #[error("{0}")]
    InvalidState(String),
    /// It doesn't exist (an add-on its source doesn't have).
    #[error("{0}")]
    NotFound(String),
    /// Someone else changed it first (a file edited since it was opened).
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Other(String),
}

impl Error {
    pub(crate) fn io(
        action: &'static str,
        path: impl Into<PathBuf>,
    ) -> impl FnOnce(std::io::Error) -> Error {
        let path = path.into();
        move |source| Error::Io {
            action,
            path,
            source,
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
