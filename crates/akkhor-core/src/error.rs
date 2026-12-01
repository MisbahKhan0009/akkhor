use std::fmt;

use crate::Format;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// The bytes don't look like any format the engine knows.
    UnknownFormat,
    /// The format was recognised, but its support is switched off at build time.
    FormatDisabled(Format),
    /// The file is a known format but is damaged or uses something unsupported.
    Malformed(String),
    /// The file is DRM-protected.
    Protected,
    /// A container the engine recognises but cannot read (KFX, Topaz, CBR,
    /// CB7); the name says which.
    Unsupported(&'static str),
    /// A page, chapter or entry index is out of range.
    OutOfRange,
    /// The file needs a password to open (a PDF with a user password).
    PasswordNeeded,
    /// The password given does not open the file.
    WrongPassword,
    /// The work was stopped by the caller.
    Cancelled,
    /// A caller-supplied buffer is too small for the requested render.
    BufferTooSmall {
        needed: usize,
        got: usize,
    },
}

impl Error {
    pub fn malformed(msg: impl Into<String>) -> Self {
        Error::Malformed(msg.into())
    }

    /// What kind of failure this is, for an app to choose its screen.
    pub fn kind(&self) -> ErrorKind {
        match self {
            Error::Io(e) if e.kind() == std::io::ErrorKind::NotFound => ErrorKind::NotFound,
            Error::Io(_) => ErrorKind::Io,
            Error::UnknownFormat => ErrorKind::UnknownFormat,
            Error::FormatDisabled(_) | Error::Unsupported(_) => ErrorKind::Unsupported,
            Error::Malformed(_) | Error::BufferTooSmall { .. } => ErrorKind::Damaged,
            Error::Protected => ErrorKind::Protected,
            Error::OutOfRange => ErrorKind::OutOfRange,
            Error::PasswordNeeded => ErrorKind::PasswordNeeded,
            Error::WrongPassword => ErrorKind::WrongPassword,
            Error::Cancelled => ErrorKind::Cancelled,
        }
    }
}

/// Kinds of failure, with the numbers the Android interface uses
/// (`lastErrorKind`). Numbers never change meaning; new kinds get new ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ErrorKind {
    None = 0,
    /// Damaged beyond repair, or not what its format promises.
    Damaged = 1,
    /// DRM-protected: never opened.
    Protected = 2,
    PasswordNeeded = 3,
    WrongPassword = 4,
    /// A format or container the engine recognises but cannot read.
    Unsupported = 5,
    NotFound = 6,
    OutOfRange = 7,
    Cancelled = 8,
    /// Not a format the engine knows at all.
    UnknownFormat = 9,
    /// Reading the file failed (permissions, I/O).
    Io = 10,
    /// A caller passed something unusable (a null path, a bad handle).
    InvalidArgument = 11,
    /// A bug in the engine, caught before it reached the app.
    Internal = 12,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "io error: {e}"),
            Error::UnknownFormat => write!(f, "unknown file format"),
            Error::FormatDisabled(fmt) => {
                write!(f, "{fmt:?} support is not compiled into this build")
            }
            Error::Malformed(m) => write!(f, "malformed file: {m}"),
            Error::Protected => write!(f, "file is DRM-protected"),
            Error::Unsupported(what) => write!(f, "{what} files are not supported"),
            Error::OutOfRange => write!(f, "index out of range"),
            Error::PasswordNeeded => write!(f, "the file needs a password"),
            Error::WrongPassword => write!(f, "wrong password"),
            Error::Cancelled => write!(f, "cancelled"),
            Error::BufferTooSmall { needed, got } => {
                write!(f, "buffer too small: need {needed} bytes, got {got}")
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
