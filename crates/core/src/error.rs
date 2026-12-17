use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    /// No camera was found on any transport.
    #[error(
        "no camera found: connect the camera by USB, switch it on, and set MENU > Setup > USB Connection to \"PC Remote\""
    )]
    NoDevice,

    /// The device was found but is not in a mode that accepts remote control.
    #[error("{0}")]
    WrongMode(String),

    /// The link to the camera failed (USB error, driver error, unplugged).
    #[error("connection to the camera failed: {0}")]
    Transport(String),

    /// The camera answered an operation with something other than OK.
    #[error("camera refused {operation}: {} (0x{code:04X})", crate::ptp::response_name(*.code))]
    Response { operation: String, code: u16 },

    /// The camera sent data we could not parse.
    #[error("unexpected data from the camera: {0}")]
    Protocol(String),

    /// The request cannot be carried out on this camera or in its current state.
    #[error("{0}")]
    Unsupported(String),

    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
}

impl Error {
    /// True when the link itself is gone and the session should be torn down.
    pub fn is_disconnect(&self) -> bool {
        matches!(self, Error::Transport(_) | Error::NoDevice)
    }
}
