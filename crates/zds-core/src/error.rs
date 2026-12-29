#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not read the shapefile: {0}")]
    Shapefile(#[from] shapefile::Error),
    #[error("could not read the file: {0}")]
    Io(#[from] std::io::Error),
    #[error("project file problem: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("the run was cancelled")]
    Cancelled,
    #[error("{0}")]
    Input(String),
}

pub(crate) fn input<T>(message: impl Into<String>) -> Result<T, Error> {
    Err(Error::Input(message.into()))
}
