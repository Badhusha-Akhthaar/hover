//! Reads the text selected in whichever app is in front. Each system has its own module with the
//! same function, `capture_selection`.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::capture_selection;

#[cfg(not(windows))]
mod unsupported;
#[cfg(not(windows))]
pub use unsupported::capture_selection;

#[derive(Debug, PartialEq, Eq)]
pub struct Captured {
    pub text: String,
    /// False if the clipboard could not be put back as it was.
    pub clipboard_restored: bool,
}

// Each system uses only some of these.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureError {
    /// The shortcut's modifier keys stayed down, so a simulated copy would be another shortcut.
    KeysHeld,
    /// The clipboard did not change, so nothing was copied.
    NothingSelected,
    NotText,
    ClipboardBusy,
    InputBlocked,
    Unsupported,
}

impl CaptureError {
    pub fn message(self) -> &'static str {
        match self {
            Self::KeysHeld => "Let go of the shortcut keys, then try again.",
            Self::NothingSelected => {
                "Nothing is selected, or this app doesn't allow copying. \
                 Select a word, then press the shortcut."
            }
            Self::NotText => "The selection isn't text.",
            Self::ClipboardBusy => "Another app is using the clipboard. Try again.",
            Self::InputBlocked => "Your system didn't let Hover copy the selection.",
            Self::Unsupported => "Hover can't read the selection on this system yet.",
        }
    }
}
