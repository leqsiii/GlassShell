//! Which shortcut switches the keyboard layout in Windows, and switching it for the window in use.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, WPARAM};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, PostMessageW,
    GUITHREADINFO, WM_INPUTLANGCHANGEREQUEST,
};

/// A shortcut Windows offers for switching the layout ("Advanced key settings").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutChord {
    LeftAltShift,
    CtrlShift,
    Grave,
}

/// What a shortcut goes through: languages, or the layouts of one language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutStep {
    Language,
    LayoutOfLanguage,
}

/// The shortcuts chosen in Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutHotkeys {
    language: Option<LayoutChord>,
    layout: Option<LayoutChord>,
}

impl LayoutHotkeys {
    /// `None` is a value that is not in the registry: Windows then uses its own default.
    fn from_values(language: Option<&str>, layout: Option<&str>) -> Self {
        let chord = |value: Option<&str>, default| match value.map(str::trim) {
            None | Some("") => Some(default),
            Some("1") => Some(LayoutChord::LeftAltShift),
            Some("2") => Some(LayoutChord::CtrlShift),
            Some("4") => Some(LayoutChord::Grave),
            Some(_) => None,
        };
        Self {
            language: chord(language, LayoutChord::LeftAltShift),
            layout: chord(layout, LayoutChord::CtrlShift),
        }
    }

    /// Reads the current choice, so a change in Windows Settings counts at once.
    pub fn read() -> Self {
        let language =
            read_toggle_value(w!("Language Hotkey")).or_else(|| read_toggle_value(w!("Hotkey")));
        let layout = read_toggle_value(w!("Layout Hotkey"));
        Self::from_values(language.as_deref(), layout.as_deref())
    }

    pub fn step_for(self, chord: LayoutChord) -> Option<LayoutStep> {
        if self.language == Some(chord) {
            Some(LayoutStep::Language)
        } else if self.layout == Some(chord) {
            Some(LayoutStep::LayoutOfLanguage)
        } else {
            None
        }
    }
}

fn read_user_string(key: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 32];
    let mut bytes = std::mem::size_of_val(&buf) as u32;
    // SAFETY: `buf` is writable for `bytes` bytes and both live through the call.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

fn read_toggle_value(name: PCWSTR) -> Option<String> {
    read_user_string(w!("Keyboard Layout\\Toggle"), name)
}

/// Languages in the order of the list in Windows Settings.
fn language_order() -> Vec<u16> {
    (1u32..)
        .map_while(|n| {
            let name: Vec<u16> = n.to_string().encode_utf16().chain([0]).collect();
            read_user_string(w!("Keyboard Layout\\Preload"), PCWSTR(name.as_ptr()))
        })
        .filter_map(|id| u32::from_str_radix(id.trim(), 16).ok())
        .map(|id| (id & 0xFFFF) as u16)
        .collect()
}

fn language_of(hkl: isize) -> u16 {
    (hkl as usize & 0xFFFF) as u16
}

fn pick_next_layout(
    installed: &[isize],
    order: &[u16],
    current: isize,
    step: LayoutStep,
    backward: bool,
) -> Option<isize> {
    let mut list = installed.to_vec();
    let rank = |hkl: isize| order.iter().position(|&lang| lang == language_of(hkl));
    list.sort_by_key(|&hkl| rank(hkl).unwrap_or(usize::MAX));
    let at = list.iter().position(|&hkl| hkl == current)?;
    let len = list.len();
    (1..len)
        .map(|n| list[(at + if backward { len - n } else { n }) % len])
        .find(|&hkl| {
            let same_language = language_of(hkl) == language_of(current);
            same_language == (step == LayoutStep::LayoutOfLanguage)
        })
}

/// The layout the shortcut should lead to from `current`; `None` when there is nothing to switch.
pub fn next_keyboard_layout(current: isize, step: LayoutStep, backward: bool) -> Option<isize> {
    // SAFETY: the first call only counts, the second writes at most `list.len()` handles.
    let installed: Vec<isize> = unsafe {
        let mut list = vec![HKL::default(); GetKeyboardLayoutList(None).max(0) as usize];
        let copied = GetKeyboardLayoutList(Some(&mut list)).max(0) as usize;
        list.iter().take(copied).map(|h| h.0 as isize).collect()
    };
    pick_next_layout(&installed, &language_order(), current, step, backward)
}

/// Where the user types and with which layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputTarget {
    pub window: isize,
    /// The control with the focus. In Store apps it belongs to another thread than `window`.
    pub focus: isize,
    pub hkl: isize,
}

/// Cheap enough for a keyboard hook: three kernel calls, no messages to other windows.
pub fn foreground_input_target() -> Option<InputTarget> {
    // SAFETY: plain queries; a window that closed meanwhile gives a zero thread id.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return None;
        }
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // Fails for a window without a message queue: the window itself is the target then.
        let focus = match GetGUIThreadInfo(0, &mut info) {
            Ok(()) if !info.hwndFocus.is_invalid() => info.hwndFocus,
            _ => window,
        };
        let thread = GetWindowThreadProcessId(focus, None);
        (thread != 0).then(|| InputTarget {
            window: window.0 as isize,
            focus: focus.0 as isize,
            hkl: GetKeyboardLayout(thread).0 as isize,
        })
    }
}

/// The classic console reports the layout of the program in it, not the one in use, so nobody
/// can tell from outside whether a switch worked.
pub fn hides_its_layout(window: isize) -> bool {
    let mut buf = [0u16; 64];
    // SAFETY: `buf` is a valid local buffer; a dead handle returns 0.
    let len = unsafe { GetClassNameW(HWND(window as *mut _), &mut buf) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..len]) == "ConsoleWindowClass"
}

/// Asks `window` to switch to `hkl`. Fails when Windows forbids it (a program run as administrator).
pub fn request_keyboard_layout(window: isize, hkl: isize) -> windows::core::Result<()> {
    // SAFETY: the message carries no pointers; a dead handle returns an error.
    unsafe {
        PostMessageW(
            HWND(window as *mut _),
            WM_INPUTLANGCHANGEREQUEST,
            WPARAM(0),
            LPARAM(hkl),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: isize = 0x0409_0409;
    const RU: isize = 0x0419_0419;
    const UK: isize = 0x0422_0422;
    const UK_ENHANCED: isize = 0xF0A8_0422;

    #[test]
    fn missing_values_mean_the_windows_defaults() {
        let keys = LayoutHotkeys::from_values(None, None);
        assert_eq!(
            keys.step_for(LayoutChord::LeftAltShift),
            Some(LayoutStep::Language)
        );
        assert_eq!(
            keys.step_for(LayoutChord::CtrlShift),
            Some(LayoutStep::LayoutOfLanguage)
        );
        assert_eq!(keys.step_for(LayoutChord::Grave), None);
    }

    #[test]
    fn a_shortcut_that_is_off_does_nothing() {
        let keys = LayoutHotkeys::from_values(Some("3"), Some("3"));
        for chord in [
            LayoutChord::LeftAltShift,
            LayoutChord::CtrlShift,
            LayoutChord::Grave,
        ] {
            assert_eq!(keys.step_for(chord), None);
        }
        let ctrl = LayoutHotkeys::from_values(Some("2"), Some("3"));
        assert_eq!(
            ctrl.step_for(LayoutChord::CtrlShift),
            Some(LayoutStep::Language)
        );
        assert_eq!(ctrl.step_for(LayoutChord::LeftAltShift), None);
    }

    #[test]
    fn languages_go_round_in_the_order_of_windows_settings() {
        let installed = [UK, EN, RU];
        let order = [0x0409, 0x0419, 0x0422];
        let next =
            |from, back| pick_next_layout(&installed, &order, from, LayoutStep::Language, back);
        assert_eq!(next(EN, false), Some(RU));
        assert_eq!(next(RU, false), Some(UK));
        assert_eq!(next(UK, false), Some(EN));
        assert_eq!(next(EN, true), Some(UK));
    }

    #[test]
    fn layouts_of_one_language_are_a_separate_round() {
        let installed = [EN, UK, UK_ENHANCED];
        let order = [0x0409, 0x0422];
        let next = |from, step| pick_next_layout(&installed, &order, from, step, false);
        assert_eq!(next(UK, LayoutStep::LayoutOfLanguage), Some(UK_ENHANCED));
        assert_eq!(next(UK_ENHANCED, LayoutStep::LayoutOfLanguage), Some(UK));
        assert_eq!(next(EN, LayoutStep::LayoutOfLanguage), None);
        assert_eq!(next(UK, LayoutStep::Language), Some(EN));
        assert_eq!(
            pick_next_layout(&[EN], &order, EN, LayoutStep::Language, false),
            None
        );
    }

    #[test]
    fn this_computer_gives_a_usable_next_layout() {
        let keys = LayoutHotkeys::read();
        println!(
            "{keys:?} order {:x?} now {:x?}",
            language_order(),
            foreground_input_target()
        );
        let Some(now) = foreground_input_target() else {
            return; // no desktop on a build server
        };
        for back in [false, true] {
            let next = next_keyboard_layout(now.hkl, LayoutStep::Language, back);
            println!("back {back}: {next:x?}");
            assert_ne!(next, Some(now.hkl));
        }
    }
}
