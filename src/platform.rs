use anyhow::{Context, Result, bail};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{io::Error, ptr};
use windows_sys::Win32::{
    Foundation::*, Security::Cryptography::*, System::Threading::*, UI::WindowsAndMessaging::*,
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE},
};

pub struct InstanceGuard(HANDLE);
impl InstanceGuard {
    pub fn acquire() -> Result<Option<Self>> {
        let name = wide("Local\\DesktopWidgets-4ff14dc2");
        unsafe {
            let handle = CreateMutexW(ptr::null(), 0, name.as_ptr());
            if handle.is_null() {
                return Err(Error::last_os_error().into());
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                return Ok(None);
            }
            Ok(Some(Self(handle)))
        }
    }
}
impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub fn set_autostart(enabled: bool) -> Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        KEY_READ | KEY_WRITE,
    )?;
    if enabled {
        let exe = std::env::current_exe()?;
        key.set_value(
            "DesktopWidgets",
            &format!("\"{}\" --background", exe.display()),
        )?;
    } else {
        match key.delete_value("DesktopWidgets") {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// The Windows mode controls the desktop shell. In custom mode it can differ
/// from the app mode, so prefer the former for desktop widgets.
pub fn system_theme() -> Option<crate::config::SystemTheme> {
    use crate::config::SystemTheme;
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .ok()?;
    let value: u32 = key
        .get_value("SystemUsesLightTheme")
        .or_else(|_| key.get_value("AppsUseLightTheme"))
        .ok()?;
    match value {
        0 => Some(SystemTheme::Dark),
        1 => Some(SystemTheme::Light),
        _ => None,
    }
}
pub fn autostart_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")
        .and_then(|key| key.get_value::<String, _>("DesktopWidgets"))
        .is_ok()
}

pub fn protect_password(value: &str) -> Result<Vec<u8>> {
    if value.is_empty() {
        return Ok(vec![]);
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: value.len().try_into()?,
        pbData: value.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if CryptProtectData(
            &input,
            ptr::null(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        ) == 0
        {
            return Err(Error::last_os_error().into());
        }
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

pub fn unprotect_password(value: &[u8]) -> Result<String> {
    if value.is_empty() {
        return Ok(String::new());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: value.len().try_into()?,
        pbData: value.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if CryptUnprotectData(
            &input,
            ptr::null_mut(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        ) == 0
        {
            return Err(Error::last_os_error().into());
        }
        let result = String::from_utf8(
            std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec(),
        );
        LocalFree(output.pbData.cast());
        Ok(result?)
    }
}

pub(crate) fn hwnd(window: &slint::Window) -> Result<HWND> {
    let handle = window.window_handle();
    match handle
        .window_handle()
        .context("native window unavailable")?
        .as_raw()
    {
        RawWindowHandle::Win32(h) => Ok(h.hwnd.get() as HWND),
        _ => bail!("Win32 window required"),
    }
}

pub fn show_error(message: &str) {
    let title = wide("Desktop Widgets");
    let message = wide(message);
    unsafe {
        MessageBoxW(
            ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

pub fn default_font_family() -> &'static str {
    static FAMILY: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    FAMILY.get_or_init(|| {
        let mut fonts = slint::fontique_012::shared_collection();
        let names: Vec<_> = fonts.family_names().collect();
        ["Segoe UI Variable Text", "Segoe UI Variable", "Segoe UI"]
            .into_iter()
            .find(|candidate| {
                names
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(candidate))
            })
            .unwrap_or("Segoe UI")
    })
}
