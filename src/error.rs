use std::{fmt, io, time::Duration};

/// A `Result` whose error is [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong with a synthesis or a voice list.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The text is empty or only whitespace. Nothing was sent.
    EmptyText,
    /// A pitch, rate, volume, header or URL is not valid. Nothing was sent.
    InvalidOption(String),
    /// Audio was asked for before a synthesis.
    NoAudio,
    /// The service answered without audio. It does that when the voice cannot
    /// read the text: voices are locale specific, so an English voice cannot
    /// read Chinese or Cyrillic text. It does the same for a text of only
    /// punctuation.
    EmptyAudio,
    /// `save_metadata` was called without word boundaries.
    NoMetadata,
    /// The service refused the WebSocket connection with this HTTP status.
    Handshake { status: u16 },
    /// The service closed the connection with a reason, as it does for an
    /// unsupported voice or output format.
    Refused {
        /// The WebSocket close code, such as 1007.
        code: u16,
        /// What the service said, such as "Unsupported voice xx-XX-NobodyNeural."
        reason: String,
    },
    /// The connection dropped without a close frame.
    Closed,
    /// The service sent nothing for this long.
    Timeout(Duration),
    /// The voice list request failed with this HTTP status.
    VoiceList { status: u16 },
    /// The service sent something that could not be read.
    Protocol(String),
    /// A network or TLS error.
    Network(Box<dyn std::error::Error + Send + Sync>),
    /// Reading or writing a file failed.
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::EmptyText => f.write_str("the text is empty"),
            Error::InvalidOption(message) | Error::Protocol(message) => f.write_str(message),
            Error::NoAudio => {
                f.write_str("no audio data available, did you call synthesize first?")
            }
            Error::EmptyAudio => f.write_str(
                "the service returned no audio; voices are locale specific, \
                 check that the voice matches the language of the text \
                 and that the text has words to read",
            ),
            Error::NoMetadata => f.write_str("no metadata available to save"),
            Error::Handshake { status } => {
                write!(f, "the service refused the connection (HTTP {status})")
            }
            Error::Refused { code, reason } if reason.is_empty() => {
                write!(f, "the service refused the request (close code {code})")
            }
            Error::Refused { reason, .. } => {
                write!(f, "the service refused the request: {reason}")
            }
            Error::Closed => f.write_str("the service closed the connection"),
            Error::Timeout(after) => write!(f, "no response from the service for {after:?}"),
            Error::VoiceList { status } => {
                write!(f, "voice list request failed with status {status}")
            }
            Error::Network(err) => write!(f, "network error: {err}"),
            Error::Io(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Network(err) => Some(err.as_ref()),
            Error::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(err: io::Error) -> Self {
        Error::Io(err)
    }
}
