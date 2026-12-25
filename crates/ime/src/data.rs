use std::path::PathBuf;

/// Where the engines are: `mozc_server`, `librime.so.1` where the system's is not the one, and
/// `rime/` with `build` and `opencc`.
pub fn dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SUBLINE_IME_DATA") {
        return dir.into();
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.join("share/subline/ime")))
        .unwrap_or_default()
}
