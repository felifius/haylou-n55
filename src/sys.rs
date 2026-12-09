//! Integração com o Windows: área útil da tela, iniciar com o Windows, instância única.

#[cfg(windows)]
pub fn work_area() -> (i32, i32, i32, i32) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETWORKAREA, SystemParametersInfoW};
    let mut r = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut RECT as *mut _, 0);
    }
    (r.left, r.top, r.right, r.bottom)
}
#[cfg(not(windows))]
pub fn work_area() -> (i32, i32, i32, i32) {
    (0, 0, 1920, 1040)
}

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "HaylouN55";

#[cfg(windows)]
fn reg(args: &[&str]) -> Option<std::process::Output> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("reg").args(args).creation_flags(0x0800_0000).output().ok()
}

#[cfg(windows)]
pub fn autostart_enabled() -> bool {
    reg(&["query", RUN_KEY, "/v", VALUE]).is_some_and(|o| o.status.success())
}
#[cfg(not(windows))]
pub fn autostart_enabled() -> bool {
    false
}

#[cfg(windows)]
pub fn set_autostart(on: bool) {
    if on {
        if let Ok(exe) = std::env::current_exe() {
            let cmd = format!("\"{}\" --background", exe.display());
            reg(&["add", RUN_KEY, "/v", VALUE, "/t", "REG_SZ", "/d", &cmd, "/f"]);
        }
    } else {
        reg(&["delete", RUN_KEY, "/v", VALUE, "/f"]);
    }
}
#[cfg(not(windows))]
pub fn set_autostart(_on: bool) {}

/// Na primeira execução liga o "iniciar com o Windows"; depois respeita a escolha.
pub fn first_run_autostart() {
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let marker = base.join("haylou-n55").join("autostart-set");
    if !marker.exists() {
        set_autostart(true);
        let _ = std::fs::create_dir_all(marker.parent().unwrap());
        let _ = std::fs::write(marker, "1");
    } else if autostart_enabled() {
        set_autostart(true); // atualiza o caminho se o .exe mudou de pasta
    }
}

/// true se já existe outra cópia rodando.
#[cfg(windows)]
pub fn already_running() -> bool {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<u16> = "Local\\HaylouN55App\0".encode_utf16().collect();
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        !h.is_null() && GetLastError() == ERROR_ALREADY_EXISTS
    }
}
#[cfg(not(windows))]
pub fn already_running() -> bool {
    false
}

/// Registra o link `haylou-n55:` (o widget da Game Bar usa para abrir o app).
#[cfg(windows)]
pub fn register_url_protocol() {
    let Ok(exe) = std::env::current_exe() else { return };
    let key = r"HKCU\Software\Classes\haylou-n55";
    reg(&["add", key, "/ve", "/t", "REG_SZ", "/d", "URL:Haylou N55", "/f"]);
    reg(&["add", key, "/v", "URL Protocol", "/t", "REG_SZ", "/d", "", "/f"]);
    let cmd = format!("\"{}\" --background \"%1\"", exe.display());
    reg(&["add", &format!(r"{key}\shell\open\command"), "/ve", "/t", "REG_SZ", "/d", &cmd, "/f"]);
}
#[cfg(not(windows))]
pub fn register_url_protocol() {}
