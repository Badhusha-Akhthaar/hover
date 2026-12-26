//! Stand-in for systems that can't read the selection yet. macOS is next: it needs Cmd+C sent
//! with `CGEvent`, `NSPasteboard.changeCount`, and the Accessibility permission.

use super::{CaptureError, Captured};

pub fn capture_selection() -> Result<Captured, CaptureError> {
    Err(CaptureError::Unsupported)
}
