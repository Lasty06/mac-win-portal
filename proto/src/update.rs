//! Sürüm denetimi ve paket indirme. Sistemdeki curl kullanılır (macOS ve Windows 11'de hazır gelir).
use std::path::{Path, PathBuf};
use std::process::Command;

pub const REPO: &str = "https://github.com/Lasty06/mac-win-portal";

pub fn command(p: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(p);
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
    c
}
pub fn run(mut c: Command) -> Result<String, String> {
    let n = c.get_program().to_string_lossy().to_string();
    let o = c.stdin(std::process::Stdio::null()).output().map_err(|e| format!("{n}: {e}"))?;
    if o.status.success() { return Ok(String::from_utf8_lossy(&o.stdout).trim().into()); }
    let all = format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    Err(format!("{n}: {}", all.trim().lines().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" / ")))
}
/// Test için: GitHub yerine VERSION dosyası ve zip'ler içeren yerel klasör.
fn local() -> Option<PathBuf> { std::env::var_os("MACWINPORTAL_UPDATE_DIR").map(PathBuf::from) }

fn parts(v: &str) -> Option<Vec<u32>> {
    let p: Option<Vec<u32>> = v.trim().trim_start_matches('v').split('.').map(|x| x.parse().ok()).collect();
    p.filter(|p| p.len() == 3)
}
pub fn newer(latest: &str, current: &str) -> bool { matches!((parts(latest), parts(current)), (Some(a), Some(b)) if a > b) }

/// Yayımlanmış son sürüm, ör. "0.4.0"
pub fn latest() -> Result<String, String> {
    let t = match local() {
        Some(d) => std::fs::read_to_string(d.join("VERSION")).map_err(|e| e.to_string())?,
        None => {
            // /releases/latest, son sürümün etiketine yönlendirir; API sınırına takılmaz.
            let mut c = command("curl");
            c.args(["-fsSI", "--proto", "=https", "--max-time", "20", "-o", if cfg!(windows) { "NUL" } else { "/dev/null" }, "-w", "%{redirect_url}"]).arg(format!("{REPO}/releases/latest"));
            run(c)?.rsplit('/').next().unwrap_or("").to_string()
        }
    };
    parts(&t).map(|p| format!("{}.{}.{}", p[0], p[1], p[2])).ok_or("sürüm bilgisi okunamadı".into())
}

/// Paketi indirip `dir` içine açar.
pub fn fetch(version: &str, asset: &str, dir: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let zip = dir.join(asset);
    match local() {
        Some(d) => { std::fs::copy(d.join(asset), &zip).map_err(|e| e.to_string())?; }
        None => {
            let mut c = command("curl");
            c.args(["-fsSL", "--proto", "=https", "--retry", "2", "--max-time", "600", "-o"]).arg(&zip).arg(format!("{REPO}/releases/download/v{version}/{asset}"));
            run(c)?;
        }
    }
    let mut c;
    if cfg!(target_os = "macos") { c = command("/usr/bin/ditto"); c.args(["-x", "-k"]).arg(&zip).arg(dir); }
    else if cfg!(windows) {
        // Git'in GNU tar'ı değil, zip açabilen sistem tar'ı.
        c = command(&format!("{}\\System32\\tar.exe", std::env::var("SystemRoot").unwrap_or("C:\\Windows".into())));
        c.arg("-xf").arg(&zip).arg("-C").arg(dir);
    } else { c = command("unzip"); c.arg("-q").arg(&zip).arg("-d").arg(dir); }
    run(c).map(|_| ())
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions() {
        use super::newer;
        assert!(newer("0.10.0", "0.9.9") && newer("v1.0.0", "0.4.0"));
        assert!(!newer("0.4.0", "0.4.0") && !newer("0.3.9", "0.4.0") && !newer("releases", "0.4.0"));
    }
}
