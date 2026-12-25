//! Xcode projelerini bulma, scheme listeleme, derleme ve .ipa paketleme.
use proto::{AgentMsg, Outbox};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

pub type Running = Arc<Mutex<Option<Child>>>;

/// Verilen klasörün altında .xcworkspace ve .xcodeproj arar (en çok 4 seviye).
pub fn find(root: &Path) -> Vec<String> {
    fn walk(d: &Path, depth: u8, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let (p, n) = (e.path(), e.file_name().to_string_lossy().to_string());
            if !e.file_type().is_ok_and(|t| t.is_dir()) || n.starts_with('.') { continue; }
            if n.ends_with(".xcworkspace") || n.ends_with(".xcodeproj") { out.push(p); }
            else if depth > 0 && !["node_modules", "Pods", "Library", "DerivedData", "build", "Carthage"].contains(&n.as_str()) { walk(&p, depth - 1, out); }
        }
    }
    let mut v = vec![];
    walk(root, 4, &mut v);
    // Aynı adlı workspace varsa projeyi gizle: CocoaPods projelerinde workspace derlenmeli.
    let ws: Vec<PathBuf> = v.iter().filter(|p| p.extension().is_some_and(|e| e == "xcworkspace")).map(|p| p.with_extension("")).collect();
    v.retain(|p| p.extension().is_some_and(|e| e == "xcworkspace") || !ws.contains(&p.with_extension("")));
    v.sort();
    v.iter().map(|p| p.to_string_lossy().into()).collect()
}

fn base(project: &str) -> Result<Command, String> {
    let p = Path::new(project);
    let flag = match p.extension().and_then(|e| e.to_str()) {
        Some("xcworkspace") => "-workspace",
        Some("xcodeproj") => "-project",
        _ => return Err("geçerli bir Xcode projesi değil".into()),
    };
    let mut c = Command::new("xcodebuild");
    c.arg(flag).arg(p).current_dir(p.parent().unwrap_or(Path::new("/")));
    Ok(c)
}

fn output(mut c: Command) -> Result<Vec<u8>, String> {
    let o = c.stdin(Stdio::null()).output().map_err(|e| format!("{:?}: {e}", c.get_program()))?;
    if o.status.success() { Ok(o.stdout) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_string()) }
}

pub fn schemes(project: &str) -> Result<Vec<String>, String> {
    let mut c = base(project)?;
    c.args(["-list", "-json"]);
    let v: serde_json::Value = serde_json::from_slice(&json_part(&output(c)?)).map_err(|e| e.to_string())?;
    let l = v["workspace"]["schemes"].as_array().or(v["project"]["schemes"].as_array()).ok_or("scheme bulunamadı")?;
    Ok(l.iter().filter_map(|s| s.as_str().map(String::from)).collect())
}
/// xcodebuild JSON'dan önce uyarı satırları basabilir.
fn json_part(b: &[u8]) -> Vec<u8> {
    let s = String::from_utf8_lossy(b);
    let i = s.lines().scan(0, |at, l| { let i = *at; *at += l.len() + 1; Some((i, l)) }).find(|(_, l)| l.starts_with('{') || l.starts_with('[')).map_or(0, |x| x.0);
    s.as_bytes()[i.min(s.len())..].to_vec()
}

pub fn build(out: &Outbox, run: &Running, project: &str, scheme: &str, config: &str) -> Result<(String, String), String> {
    if scheme.starts_with('-') || !["Debug", "Release"].contains(&config) { return Err("geçersiz scheme veya yapılandırma".into()); }
    let home = PathBuf::from(std::env::var("HOME").map_err(|e| e.to_string())?);
    let work = home.join("Library/Caches/MacWinPortal");
    let dd = work.join("DerivedData").join(proto::safe_name(&project.replace('/', "_")));
    let args = |c: &mut Command| {
        c.args(["-scheme", scheme, "-configuration", config, "-destination", "generic/platform=iOS", "-derivedDataPath"]).arg(&dd);
    };
    let mut c = base(project)?;
    args(&mut c);
    c.args(["-allowProvisioningUpdates", "build"]);
    stream(out, run, c, "xcodebuild")?;

    let mut c = base(project)?;
    args(&mut c);
    c.args(["-showBuildSettings", "-json"]);
    let v: serde_json::Value = serde_json::from_slice(&json_part(&output(c)?)).map_err(|e| e.to_string())?;
    let s = v.as_array().into_iter().flatten().map(|t| &t["buildSettings"])
        .find(|s| s["PRODUCT_TYPE"] == "com.apple.product-type.application")
        .ok_or("bu scheme bir iOS uygulaması üretmiyor")?;
    let get = |k: &str| s[k].as_str().map(String::from).ok_or(format!("{k} okunamadı"));
    let app = Path::new(&get("TARGET_BUILD_DIR")?).join(get("WRAPPER_NAME")?);
    let bundle = get("PRODUCT_BUNDLE_IDENTIFIER")?;
    if !app.is_dir() { return Err(format!("çıktı bulunamadı: {}", app.display())); }

    let pkg = work.join("paket");
    let _ = std::fs::remove_dir_all(&pkg);
    std::fs::create_dir_all(pkg.join("Payload")).map_err(|e| e.to_string())?;
    let mut c = Command::new("cp");
    c.arg("-R").arg(&app).arg(pkg.join("Payload/"));
    output(c)?;
    let ipa = pkg.join(proto::safe_name(&format!("{scheme}.ipa")));
    let mut c = Command::new("zip");
    c.current_dir(&pkg).args(["-qry"]).arg(&ipa).arg("Payload");
    output(c)?;
    Ok((ipa.to_string_lossy().into(), bundle))
}

fn stream(out: &Outbox, run: &Running, mut c: Command, what: &str) -> Result<(), String> {
    let (r, w) = std::io::pipe().map_err(|e| e.to_string())?;
    c.stdin(Stdio::null()).stdout(w.try_clone().map_err(|e| e.to_string())?).stderr(w);
    {
        let mut g = run.lock().unwrap();
        if g.is_some() { return Err("zaten bir derleme sürüyor".into()); }
        *g = Some(c.spawn().map_err(|e| format!("{what}: {e}"))?);
    }
    drop(c); // borunun yazma ucunu bırak, yoksa okuma hiç bitmez
    for l in BufReader::new(r).split(b'\n').map_while(Result::ok) {
        out.json(&AgentMsg::BuildLog { line: String::from_utf8_lossy(&l).into() });
    }
    let st = run.lock().unwrap().take().unwrap().wait().map_err(|e| e.to_string())?;
    if st.success() { Ok(()) } else { Err(format!("{what} başarısız ({st})")) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn json_after_warnings() {
        assert_eq!(super::json_part(b"uyar\xc4\xb1: x\n{\"a\":1}"), b"{\"a\":1}");
        assert_eq!(super::json_part(b"[1]"), b"[1]");
    }
}
