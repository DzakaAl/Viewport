//! Paths and the control file that lets `viewport mcp` find the running app.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub fn config_dir() -> PathBuf {
    std::env::var_os("VIEWPORT_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("viewport"))
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("VIEWPORT_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("viewport"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Control {
    pub port: u16,
    pub token: String,
    pub pid: u32,
    pub version: String,
}

pub fn control_path() -> PathBuf {
    config_dir().join("control.json")
}

/// Writes the control file readable only by the current user.
pub fn write_control(c: &Control) -> std::io::Result<()> {
    let path = control_path();
    std::fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(c)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(tmp, path)
}

pub fn read_control() -> Option<Control> {
    serde_json::from_slice(&std::fs::read(control_path()).ok()?).ok()
}

pub fn remove_control(pid: u32) {
    if read_control().is_some_and(|c| c.pid == pid) {
        let _ = std::fs::remove_file(control_path());
    }
}

/// Reads/writes small JSON state files (workspace, custom devices, favorites...).
pub fn load_json<T: for<'de> Deserialize<'de>>(name: &str) -> Option<T> {
    serde_json::from_slice(&std::fs::read(config_dir().join(name)).ok()?).ok()
}

pub fn save_json<T: Serialize>(name: &str, value: &T) -> std::io::Result<()> {
    let path = config_dir().join(name);
    std::fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
    std::fs::rename(tmp, path)
}
