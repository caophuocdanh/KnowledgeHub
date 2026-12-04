use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
use winreg::RegKey;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APP_NAME: &str = "KnowledgeHub";

pub fn is_autostart_enabled() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) = hkcu.open_subkey_with_flags(RUN_KEY, KEY_READ) else {
        return false;
    };
    key.get_value::<String, _>(APP_NAME).is_ok()
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey_with_flags(RUN_KEY, KEY_WRITE)
        .map_err(|e| format!("Không thể mở Registry: {e}"))?;

    if enabled {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Không thể lấy đường dẫn exe: {e}"))?;
        let cmd = format!("\"{}\" --minimized", exe.display());
        key.set_value(APP_NAME, &cmd)
            .map_err(|e| format!("Không thể ghi Registry: {e}"))?;
    } else {
        match key.delete_value(APP_NAME) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Không thể xóa Registry: {e}")),
        }
    }
    Ok(())
}
