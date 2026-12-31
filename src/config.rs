use crate::routes::{AUTO, Hosts};
use std::{fs, path::Path};

pub fn load(dir: &Path) -> Result<Hosts, String> {
    let path = dir.join("hosts.toml");
    let mut hosts: Hosts = if path.exists() {
        toml::from_str(&fs::read_to_string(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
    } else {
        let data = fs::read_to_string(dir.join("hosts.json"))
            .map_err(|_| "Crea ~/.config/kvm-pilot/hosts.toml según el README")?;
        let old: Hosts = serde_json::from_str(&data).map_err(|e| e.to_string())?;
        fs::write(path, toml::to_string(&old).unwrap()).map_err(|e| e.to_string())?;
        old
    };
    hosts.retain(|n, _| !n.trim().is_empty() && n != AUTO);
    if hosts.is_empty() {
        return Err("Sin rutas válidas".into());
    }
    Ok(hosts)
}
pub fn recall(dir: &Path, h: &Hosts) -> Option<String> {
    let raw = fs::read_to_string(dir.join("choice.json")).ok()?;
    match serde_json::from_str(&raw).ok()? {
        serde_json::Value::Bool(true) => Some(AUTO.to_string()),
        serde_json::Value::String(n) if h.contains_key(&n) => Some(n),
        _ => None,
    }
}
pub fn save(dir: &Path, name: Option<&str>) -> std::io::Result<()> {
    let path = dir.join("choice.json");
    match name {
        Some(n) => {
            let tmp = dir.join("choice.tmp");
            fs::write(
                &tmp,
                if n == AUTO {
                    "true".into()
                } else {
                    serde_json::to_string(n)?
                },
            )?;
            fs::rename(tmp, path)
        }
        None if path.exists() => fs::remove_file(path),
        None => Ok(()),
    }
}
#[test]
fn migrate_and_forget() {
    let d = std::env::temp_dir().join(format!("pilot-test-{}", std::process::id()));
    fs::create_dir(&d).unwrap();
    fs::write(d.join("hosts.json"), r#"{"a":"192.0.2.1"}"#).unwrap();
    let h = load(&d).unwrap();
    assert_eq!(load(&d).unwrap(), h);
    for n in ["a", AUTO, "bad"] {
        save(&d, Some(n)).unwrap();
        assert_eq!(recall(&d, &h).as_deref(), (n != "bad").then_some(n));
    }
    save(&d, None).unwrap();
    assert_eq!(recall(&d, &h), None);
    fs::remove_dir_all(d).unwrap();
}
