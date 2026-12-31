use thiserror::Error;

use crate::save::SaveError;

#[derive(Debug, Error)]
pub enum ServerError {
    #[error("integrated server channel disconnected")]
    Disconnected,
    #[error("integrated server channel timed out")]
    Timeout,
    #[error("integrated server thread stopped")]
    Join,
    #[error("failed to spawn the integrated server thread")]
    Spawn(#[source] std::io::Error),
    #[error("arena archive is invalid")]
    Archive,
    #[error("arena archive decompress failed")]
    Decompress,
    #[error("save error: {0}")]
    Save(#[from] SaveError),
    #[error("the vanilla world generator cannot start: {0}")]
    Worldgen(String),
}
