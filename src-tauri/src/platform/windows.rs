//! Reads the selection by sending the copy shortcut and watching the clipboard, which is then put
//! back as it was.

use std::ptr::{null, null_mut};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VK_C, VK_CONTROL, VK_INSERT,
    VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetClassNameW, GetForegroundWindow, HWND_MESSAGE,
};

use super::{CaptureError, Captured};

const CF_UNICODETEXT: u32 = 13;
const POLL: Duration = Duration::from_millis(10);
const KEYS_TIMEOUT: Duration = Duration::from_secs(3);
const COPY_TIMEOUT: Duration = Duration::from_millis(1000);
/// Some apps write the clipboard more than once per copy, so wait until it stays the same.
const SETTLE: Duration = Duration::from_millis(50);
const OPEN_TIMEOUT: Duration = Duration::from_millis(500);

pub fn capture_selection() -> Result<Captured, CaptureError> {
    if !wait_until(KEYS_TIMEOUT, || !modifiers_down()) {
        return Err(CaptureError::KeysHeld);
    }
    capture_with(send_copy)
}

/// Everything except the keyboard, so that tests can stand in for the app being copied from.
fn capture_with(copy: impl FnOnce() -> Result<(), CaptureError>) -> Result<Captured, CaptureError> {
    // Without a copy of the old content there is no way back, so nothing is touched on failure.
    let saved = Snapshot::take()?;
    let before = sequence();
    copy()?;
    if !wait_until(COPY_TIMEOUT, || sequence() != before) {
        return Err(CaptureError::NothingSelected);
    }
    let mut seen = sequence();
    let mut since = Instant::now();
    let deadline = since + COPY_TIMEOUT;
    while since.elapsed() < SETTLE && Instant::now() < deadline {
        sleep(POLL);
        if sequence() != seen {
            seen = sequence();
            since = Instant::now();
        }
    }
    let text = read_text();
    // If someone copied something else meanwhile, that is newer than what was saved: keep it.
    let clipboard_restored = sequence() != seen || (saved.restore().is_ok() && !saved.all_lost);
    Ok(Captured {
        text: text?.ok_or(CaptureError::NotText)?,
        clipboard_restored,
    })
}

fn wait_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if done() {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        sleep(POLL);
    }
}

fn sequence() -> u32 {
    // SAFETY: no arguments and no preconditions.
    unsafe { GetClipboardSequenceNumber() }
}

fn modifiers_down() -> bool {
    [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
        .iter()
        // SAFETY: takes any key code. The top bit of the result says whether the key is down.
        .any(|key| unsafe { GetAsyncKeyState(i32::from(*key)) } < 0)
}

/// Sends Ctrl+C, or Ctrl+Insert to a terminal, where Ctrl+C could stop the running program.
fn send_copy() -> Result<(), CaptureError> {
    let (key, extra) = if terminal_in_front() {
        (VK_INSERT, KEYEVENTF_EXTENDEDKEY)
    } else {
        (VK_C, 0)
    };
    let press = |key: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                // SAFETY: takes any key code. Some apps read the scan code instead of the key.
                wScan: unsafe { MapVirtualKeyW(u32::from(key), MAPVK_VK_TO_VSC) } as u16,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [
        press(VK_CONTROL, 0),
        press(key, extra),
        press(key, extra | KEYEVENTF_KEYUP),
        press(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    // SAFETY: the pointer, count and size describe `inputs`.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(CaptureError::InputBlocked)
    }
}

fn terminal_in_front() -> bool {
    let mut name = [0u16; 128];
    // SAFETY: the buffer and its length match. A null window only makes the call return 0.
    let length =
        unsafe { GetClassNameW(GetForegroundWindow(), name.as_mut_ptr(), name.len() as i32) };
    is_terminal(&String::from_utf16_lossy(&name[..length.max(0) as usize]))
}

fn is_terminal(class: &str) -> bool {
    [
        "ConsoleWindowClass",            // Command Prompt and PowerShell
        "CASCADIA_HOSTING_WINDOW_CLASS", // Windows Terminal
        "mintty",                        // Git Bash
        "org.wezfurlong.wezterm",
        "PuTTY",
    ]
    .contains(&class)
}

/// The open clipboard. Dropping it closes it.
struct Clipboard;

impl Clipboard {
    fn open(owner: HWND) -> Result<Self, CaptureError> {
        // Only one program can have it open, so another one's turn may have to end first.
        // SAFETY: `owner` is null or a window of this thread.
        if wait_until(OPEN_TIMEOUT, || unsafe { OpenClipboard(owner) } != 0) {
            Ok(Self)
        } else {
            Err(CaptureError::ClipboardBusy)
        }
    }

    fn formats(&self) -> Vec<u32> {
        let mut formats = Vec::new();
        let mut format = 0;
        loop {
            // SAFETY: the clipboard is open.
            format = unsafe { EnumClipboardFormats(format) };
            if format == 0 {
                return formats;
            }
            formats.push(format);
        }
    }

    /// Copies the data of a format that is stored as plain memory.
    fn read(&self, format: u32) -> Option<Vec<u8>> {
        // SAFETY: the clipboard is open, and the caller only asks for memory formats. The handle
        // belongs to the clipboard, so it is read and never freed.
        unsafe {
            let handle = GetClipboardData(format);
            if handle.is_null() {
                return None;
            }
            let data = GlobalLock(handle);
            if data.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(data.cast::<u8>(), GlobalSize(handle)).to_vec();
            GlobalUnlock(handle);
            Some(bytes)
        }
    }

    fn write(&self, format: u32, bytes: &[u8]) -> Result<(), CaptureError> {
        // SAFETY: the clipboard is open. The block is as large as `bytes`, and it belongs to the
        // clipboard once `SetClipboardData` succeeds, so it is freed only on failure.
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
            if handle.is_null() {
                return Err(CaptureError::ClipboardBusy);
            }
            let data = GlobalLock(handle);
            if data.is_null() {
                GlobalFree(handle);
                return Err(CaptureError::ClipboardBusy);
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast::<u8>(), bytes.len());
            GlobalUnlock(handle);
            if SetClipboardData(format, handle).is_null() {
                GlobalFree(handle);
                return Err(CaptureError::ClipboardBusy);
            }
        }
        Ok(())
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: this value exists only while the clipboard is open.
        unsafe { CloseClipboard() };
    }
}

fn read_text() -> Result<Option<String>, CaptureError> {
    let bytes = Clipboard::open(null_mut())?.read(CF_UNICODETEXT);
    Ok(bytes.map(|bytes| {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .take_while(|unit| *unit != 0)
            .collect();
        String::from_utf16_lossy(&units)
    }))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// What the clipboard held: text, pictures, files and app formats, each as plain memory.
struct Snapshot {
    data: Vec<(u32, Vec<u8>)>,
    /// Whether there was content, but none of it could be saved.
    all_lost: bool,
}

impl Snapshot {
    fn take() -> Result<Self, CaptureError> {
        let clipboard = Clipboard::open(null_mut())?;
        let formats = clipboard.formats();
        let data: Vec<_> = formats
            .iter()
            .filter(|format| is_memory(**format) && !is_ole_link(**format))
            .filter_map(|format| Some((*format, clipboard.read(*format)?)))
            .collect();
        let all_lost = data.is_empty() && !formats.is_empty();
        Ok(Self { data, all_lost })
    }

    fn restore(&self) -> Result<(), CaptureError> {
        // Clipboard data needs an owner window. This one is never visible.
        // SAFETY: "STATIC" is a system class, and the other arguments may be null.
        let owner = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        let result = self.write_all(owner);
        if !owner.is_null() {
            // SAFETY: this thread created the window. The data stays on the clipboard.
            unsafe { DestroyWindow(owner) };
        }
        result
    }

    fn write_all(&self, owner: HWND) -> Result<(), CaptureError> {
        let clipboard = Clipboard::open(owner)?;
        // SAFETY: the clipboard is open.
        if unsafe { EmptyClipboard() } == 0 {
            return Err(CaptureError::ClipboardBusy);
        }
        let mut result = Ok(());
        for (format, bytes) in &self.data {
            // Keep going after a failure: the other formats are still worth having.
            result = result.and(clipboard.write(*format, bytes));
        }
        if !self.data.is_empty() {
            // The old content is in the clipboard history already, so don't add it again.
            for name in [
                "ExcludeClipboardContentFromMonitorProcessing",
                "CanIncludeInClipboardHistory",
                "CanUploadToCloudClipboard",
            ] {
                // SAFETY: the name ends with a zero.
                let format = unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) };
                if format != 0 && !self.data.iter().any(|(saved, _)| *saved == format) {
                    let _ = clipboard.write(format, &0u32.to_le_bytes());
                }
            }
        }
        result
    }
}

/// Whether the format's handle is plain memory, and not a drawing object or private to its owner.
fn is_memory(format: u32) -> bool {
    // CF_BITMAP, CF_METAFILEPICT, CF_PALETTE, CF_ENHMETAFILE, CF_OWNERDISPLAY, CF_DSPBITMAP,
    // CF_DSPMETAFILEPICT and CF_DSPENHMETAFILE. Windows makes CF_BITMAP again from CF_DIB.
    let handles = [2, 3, 9, 14, 0x80, 0x82, 0x83, 0x8E];
    // CF_PRIVATEFIRST to CF_PRIVATELAST, then CF_GDIOBJFIRST to CF_GDIOBJLAST.
    !handles.contains(&format) && !(0x200..=0x3FF).contains(&format)
}

/// Whether the format points to a live object in the app that copied. A copy of it is useless
/// once the clipboard has been emptied, and could mislead the app that pastes.
fn is_ole_link(format: u32) -> bool {
    let mut name = [0u16; 64];
    // SAFETY: the buffer and its length match. A standard format has no name and returns 0.
    let length = unsafe { GetClipboardFormatNameW(format, name.as_mut_ptr(), name.len() as i32) };
    let name = String::from_utf16_lossy(&name[..length.max(0) as usize]);
    name == "DataObject" || name == "Ole Private Data"
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::StationsAndDesktops::{
        CreateDesktopW, CreateWindowStationW, SetProcessWindowStation, SetThreadDesktop,
    };

    const CF_DIB: u32 = 8;
    const GENERIC_ALL: u32 = 0x1000_0000;

    /// Moves this process to a window station of its own. Each has its own clipboard, so the
    /// tests can't touch the one of the person at the computer.
    fn use_private_clipboard() {
        // SAFETY: all pointers are null or zero-terminated names.
        unsafe {
            let station = CreateWindowStationW(null(), 0, GENERIC_ALL, null());
            assert!(!station.is_null(), "no window station");
            assert_ne!(SetProcessWindowStation(station), 0);
            let name = wide("hover-test");
            let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0, GENERIC_ALL, null());
            assert!(!desktop.is_null(), "no desktop");
            assert_ne!(SetThreadDesktop(desktop), 0);
        }
    }

    fn put(items: &[(u32, Vec<u8>)]) {
        let data = items.to_vec();
        Snapshot {
            data,
            all_lost: false,
        }
        .restore()
        .unwrap();
    }

    fn text(text: &str) -> (u32, Vec<u8>) {
        let bytes = wide(text)
            .iter()
            .flat_map(|unit| unit.to_le_bytes())
            .collect();
        (CF_UNICODETEXT, bytes)
    }

    fn get(format: u32) -> Option<Vec<u8>> {
        Clipboard::open(null_mut()).unwrap().read(format)
    }

    // One test, because the clipboard is shared by the whole process.
    #[test]
    fn captures_and_restores_a_private_clipboard() {
        use_private_clipboard();

        // Text is captured, and the old text comes back.
        put(&[text("old")]);
        let copy = |value: &'static str| {
            move || {
                put(&[text(value)]);
                Ok(())
            }
        };
        let captured = capture_with(copy("wörd")).unwrap();
        assert_eq!(captured.text, "wörd");
        assert!(captured.clipboard_restored);
        assert_eq!(read_text().unwrap().unwrap(), "old");

        // Copying the text that was there already still counts as a selection.
        assert_eq!(capture_with(copy("old")).unwrap().text, "old");

        // No change means nothing is selected, and the clipboard is not touched.
        let before = sequence();
        assert_eq!(capture_with(|| Ok(())), Err(CaptureError::NothingSelected));
        assert_eq!(sequence(), before);

        // A picture and an app's own format come back byte for byte.
        let mut dib = vec![0u8; 44];
        dib[0] = 40; // header size
        dib[4] = 1; // width
        dib[8] = 1; // height
        dib[12] = 1; // planes
        dib[14] = 32; // bits per pixel
        dib[40..44].copy_from_slice(&[1, 2, 3, 4]);
        // SAFETY: the name ends with a zero.
        let custom = unsafe { RegisterClipboardFormatW(wide("Hover Test Format").as_ptr()) };
        put(&[(CF_DIB, dib.clone()), (custom, vec![9, 8, 7])]);
        assert_eq!(capture_with(copy("word")).unwrap().text, "word");
        assert_eq!(&get(CF_DIB).unwrap()[..44], &dib[..]);
        assert_eq!(&get(custom).unwrap()[..3], &[9, 8, 7]);
        assert_eq!(get(CF_UNICODETEXT), None, "the word is gone again");

        // An empty clipboard is empty again afterwards.
        put(&[]);
        assert_eq!(capture_with(copy("word")).unwrap().text, "word");
        assert!(Clipboard::open(null_mut()).unwrap().formats().is_empty());

        // A selection that is not text is reported, and the old content still comes back.
        put(&[text("old")]);
        let picture = capture_with(|| {
            put(&[(CF_DIB, dib.clone())]);
            Ok(())
        });
        assert_eq!(picture, Err(CaptureError::NotText));
        assert_eq!(read_text().unwrap().unwrap(), "old");
    }

    #[test]
    fn knows_terminals() {
        assert!(is_terminal("ConsoleWindowClass"));
        assert!(!is_terminal("Notepad"));
        assert!(!is_terminal(""));
    }
}
