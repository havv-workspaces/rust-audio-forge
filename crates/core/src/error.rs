/// Why a file was refused. `code` is the string the web app shows a message for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AudioError {
    #[error("unknown format")]
    UnknownFormat,
    #[error("unsupported")]
    Unsupported,
    #[error("corrupt file")]
    Corrupt,
    #[error("no audio track")]
    NoAudio,
    #[error("bad options")]
    BadOptions,
    #[error("too long")]
    TooLong,
    #[error("encoding failed")]
    EncodeFailed,
}

impl AudioError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownFormat => "unknown_format",
            Self::Unsupported => "unsupported",
            Self::Corrupt => "corrupt",
            Self::NoAudio => "no_audio",
            Self::BadOptions => "bad_options",
            Self::TooLong => "too_long",
            Self::EncodeFailed => "encode_failed",
        }
    }
}
