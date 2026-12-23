//! What the Start menu's side column shows about the signed-in user: the account picture and the
//! usual places, named by Windows itself so they follow the display language.
//!
//! Everything here blocks: call it from a worker thread that has initialized COM.

use crate::file_search::SettingsTask;
use glass_core::logging::log_msg;
use glass_core::LogLevel;
use windows::core::{w, Result, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::{
    IShellItem, SHCreateItemFromParsingName, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
};

const PICTURE_PX: u32 = 192;

fn current_user_sid() -> Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        // u64 keeps the buffer aligned for TOKEN_USER and the SID behind it.
        let mut buffer = [0u64; 32];
        let mut needed = 0;
        let read = GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            std::mem::size_of_val(&buffer) as u32,
            &mut needed,
        );
        let closed = CloseHandle(token);
        read?;
        closed?;
        let user = &*(buffer.as_ptr() as *const TOKEN_USER);
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let sid = text.to_string().unwrap_or_default();
        // LocalFree returns null on success, which the binding reports as an error.
        let _ = LocalFree(HLOCAL(text.0.cast()));
        Ok(sid)
    }
}

/// Path of the account picture Windows stored for this user, if they set one.
fn picture_path() -> Option<String> {
    let sid = match current_user_sid() {
        Ok(sid) => sid,
        Err(e) => {
            log_msg(
                LogLevel::Warn,
                "start",
                &format!("Cannot read the SID: {e}"),
            );
            return None;
        }
    };
    let key: Vec<u16> =
        format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AccountPicture\\Users\\{sid}")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
    let mut buffer = [0u16; 512];
    let mut bytes = std::mem::size_of_val(&buffer) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(key.as_ptr()),
            w!("Image192"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    // A missing value only means the default picture: nothing to report.
    status.is_ok().then(|| {
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        String::from_utf16_lossy(&buffer[..end])
    })
}

/// The account picture as premultiplied BGRA.
pub fn user_picture() -> Option<(u32, u32, Vec<u8>)> {
    let path = picture_path()?;
    match std::fs::read(&path) {
        Ok(raw) => crate::clipboard::decode_wic_thumbnail_bgra(&raw, PICTURE_PX),
        Err(e) => {
            log_msg(
                LogLevel::Warn,
                "start",
                &format!("Cannot read the account picture: {e}"),
            );
            None
        }
    }
}

/// Documents, Downloads, Music, Pictures, the user's folder, Control Panel and Run.
pub fn quick_links() -> Vec<SettingsTask> {
    [
        w!("shell:Personal"),
        w!("shell:Downloads"),
        w!("shell:My Music"),
        w!("shell:My Pictures"),
        w!("shell:Profile"),
        w!("shell:::{26EE0668-A00A-44D7-9371-BEB064C98683}"),
        w!("shell:::{2559a1f3-21d7-11d4-bdaf-00c04f60b9f0}"),
    ]
    .into_iter()
    .filter_map(|source| {
        let resolve = || -> Result<SettingsTask> {
            unsafe {
                let item: IShellItem = SHCreateItemFromParsingName(source, None)?;
                let text = |kind| -> Result<String> {
                    let raw = item.GetDisplayName(kind)?;
                    let value = raw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(raw.0 as *const _));
                    Ok(value)
                };
                Ok(SettingsTask {
                    name: text(SIGDN_NORMALDISPLAY)?,
                    id: text(SIGDN_DESKTOPABSOLUTEPARSING)?,
                })
            }
        };
        resolve()
            .map_err(|e| {
                log_msg(
                    LogLevel::Warn,
                    "start",
                    &format!("A quick link is missing: {e}"),
                )
            })
            .ok()
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_names_the_quick_links_and_the_user_has_a_sid() {
        let _com = crate::ComApartmentGuard::init_sta().ok();
        assert!(current_user_sid().is_ok_and(|s| s.starts_with("S-1-")));
        let links = quick_links();
        assert_eq!(links.len(), 7);
        assert!(links.iter().all(|l| !l.name.is_empty() && !l.id.is_empty()));
    }
}
