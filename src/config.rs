use crate::routes::{AUTO, Hosts};
use std::{collections::BTreeMap, fs, net::Ipv4Addr, path::Path};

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
#[cfg(test)]
fn save(dir: &Path, name: Option<&str>) -> std::io::Result<()> {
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
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Profile {
    pub name: String,
    pub hosts: Hosts,
    pub mode: String,
    pub start: bool,
    pub theme: u32,
    pub window: u32,
    pub zoom: u32,
    #[serde(default)]
    pub motion: crate::motion::Settings,
}
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Certificate {
    pub sha256: String,
    pub errors: u32,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Profiles {
    #[serde(default)]
    access: BTreeMap<usize, BTreeMap<Ipv4Addr, crate::access::Access>>,
    pub selected: usize,
    // Outside preference history so restoring an old profile never restores trust.
    #[serde(default)]
    trusted: BTreeMap<usize, BTreeMap<Ipv4Addr, Certificate>>,
    #[serde(default)]
    history: std::collections::BTreeMap<usize, Vec<Profile>>,
    pub items: Vec<Profile>,
}
impl Profiles {
    pub fn from_hosts(dir: &Path, hosts: Hosts) -> Self {
        let mode = recall(dir, &hosts);
        Self {
            selected: 0,
            access: Default::default(),
            trusted: Default::default(),
            history: Default::default(),
            items: vec![Profile {
                name: "GL-KVM".into(),
                hosts,
                start: mode.is_some(),
                mode: mode.unwrap_or(AUTO.into()),
                theme: 0,
                window: 1,
                zoom: 100,
                motion: Default::default(),
            }],
        }
    }
    pub fn read(dir: &Path) -> Result<Self, String> {
        let path = dir.join("profiles.json");
        if !path.exists() {
            return Ok(Self::from_hosts(dir, load(dir)?));
        }
        let raw = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let book: Self = serde_json::from_str(&raw).map_err(|e| format!("profiles.json · {e}"))?;
        book.validate()?;
        Ok(book)
    }
    fn validate(&self) -> Result<(), String> {
        if self
            .access
            .iter()
            .any(|(i, map)| *i >= self.items.len() || map.values().any(|a| !a.valid()))
        {
            return Err("Acceso rápido no válido".into());
        }
        if self.selected >= self.items.len() {
            return Err("Selección de perfil incorrecta".into());
        }
        let mut names = std::collections::BTreeSet::new();
        for p in &self.items {
            if p.name.trim().is_empty() || !names.insert(p.name.trim().to_lowercase()) {
                return Err("Escribe un nombre de perfil nuevo y único.".into());
            }
        }
        for p in self.items.iter().chain(self.history.values().flatten()) {
            if p.hosts.is_empty()
                || p.hosts.keys().ne(self.items[0].hosts.keys())
                || p.hosts.contains_key(AUTO)
                || p.hosts.contains_key("")
                || (p.mode != AUTO && !p.hosts.contains_key(&p.mode))
                || p.theme > 2
                || !p.motion.valid()
                || p.window > 2
                || !(50..=200).contains(&p.zoom)
            {
                return Err(
                    "Revisa las rutas, el zoom y las preferencias de ventana y ratón.".into(),
                );
            }
        }
        Ok(())
    }
    pub fn access(&self) -> BTreeMap<Ipv4Addr, crate::access::Access> {
        self.access.get(&self.selected).cloned().unwrap_or_default()
    }
    pub fn set_access(
        &mut self,
        dir: &Path,
        ip: Ipv4Addr,
        value: Option<crate::access::Access>,
    ) -> Result<(), String> {
        let mut next = self.clone();
        let entries = next.access.entry(self.selected).or_default();
        if let Some(value) = value {
            if !self.active().hosts.values().any(|addr| *addr == ip) {
                return Err("Dirección ajena al perfil".into());
            }
            entries.insert(ip, value);
        } else {
            entries.remove(&ip);
        }
        self.commit(dir, next)
    }
    pub fn certificates(&self) -> BTreeMap<Ipv4Addr, Certificate> {
        self.trusted
            .get(&self.selected)
            .cloned()
            .unwrap_or_default()
    }
    pub fn trust(&mut self, dir: &Path, ip: Ipv4Addr, pin: Certificate) -> Result<(), String> {
        if !self.active().hosts.values().any(|addr| *addr == ip) {
            return Err("La dirección no pertenece al perfil activo".into());
        }
        let mut next = self.clone();
        next.trusted
            .entry(next.selected)
            .or_default()
            .insert(ip, pin);
        self.commit(dir, next)
    }
    pub fn forget_certs(&mut self, dir: &Path) -> Result<(), String> {
        let mut next = self.clone();
        next.trusted.remove(&next.selected);
        self.commit(dir, next)
    }
    pub fn previous(&self) -> &[Profile] {
        self.history.get(&self.selected).map_or(&[], Vec::as_slice)
    }
    pub fn active(&self) -> &Profile {
        &self.items[self.selected]
    }
    fn commit(&mut self, dir: &Path, next: Self) -> Result<(), String> {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        next.validate()?;
        let tmp = dir.join(format!("profiles-{}.tmp", std::process::id()));
        let write = || -> std::io::Result<()> {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)?;
            file.write_all(&serde_json::to_vec_pretty(&next)?)?;
            file.sync_all()?;
            fs::rename(&tmp, dir.join("profiles.json"))
        };
        write().map_err(|e| format!("No se pudo guardar el perfil · {e}"))?;
        *self = next;
        Ok(())
    }
    pub fn switch(&mut self, dir: &Path, index: usize) -> Result<(), String> {
        let mut next = self.clone();
        next.selected = index;
        self.commit(dir, next)
    }
    pub fn store(&mut self, dir: &Path, profile: Profile, new: bool) -> Result<(), String> {
        let mut next = self.clone();
        if new {
            next.selected = next.items.len();
            next.trusted.remove(&next.selected);
            next.items.push(profile)
        } else {
            if &profile != self.active() {
                let history = next.history.entry(next.selected).or_default();
                history.retain(|p| p != &profile && p != self.active());
                history.push(self.active().clone());
            }
            if let Some(pins) = next.trusted.get_mut(&next.selected) {
                pins.retain(|ip, _| profile.hosts.values().any(|addr| addr == ip));
            }
            next.items[next.selected] = profile;
        }
        self.commit(dir, next)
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

#[test]
fn profiles_round_trip_without_overwriting_other_choices() {
    let dir = std::env::temp_dir().join(format!("pilot-config-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("hosts.toml"), "NetBird = '192.0.2.1'").unwrap();
    let mut book = Profiles::read(&dir).unwrap();
    let mut second = book.active().clone();
    second.name = "Trabajo".into();
    second.zoom = 125;
    second.mode = "NetBird".into();
    second.start = true;
    book.store(&dir, second.clone(), true).unwrap();
    assert!(book.store(&dir, second, true).is_err());
    let mut book = Profiles::read(&dir).unwrap();
    assert_eq!(book.active().zoom, 125);
    assert!(book.active().start);
    let mut revision = book.active().clone();
    revision.zoom = 80;
    revision.theme = 2;
    revision.window = 2;
    book.store(&dir, revision, false).unwrap();
    let mut book = Profiles::read(&dir).unwrap();
    assert_eq!(book.previous().len(), 1);
    let original = book.previous()[0].clone();
    book.store(&dir, original, false).unwrap();
    assert_eq!(book.active().zoom, 125);
    assert_eq!(book.previous()[0].window, 2);
    assert_eq!(book.previous()[0].theme, 2);
    book.switch(&dir, 0).unwrap();
    assert_eq!(Profiles::read(&dir).unwrap().active().zoom, 100);
    assert!(book.switch(&dir, 99).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn remembered_certificates_are_scoped_and_revocable() {
    let dir = std::env::temp_dir().join(format!("pilot-tls-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let ip = "192.0.2.1".parse().unwrap();
    let other = "192.0.2.2".parse().unwrap();
    let mut book = Profiles::from_hosts(&dir, Hosts::from([("A".into(), ip), ("B".into(), other)]));
    let pin = Certificate {
        sha256: "a".repeat(64),
        errors: 3,
    };
    book.trust(&dir, ip, pin.clone()).unwrap();
    let mut book = Profiles::read(&dir).unwrap();
    assert_eq!(book.certificates().get(&ip), Some(&pin));
    assert!(!book.certificates().contains_key(&other));
    let mut second = book.active().clone();
    second.name = "Otro".into();
    book.store(&dir, second, true).unwrap();
    assert!(book.certificates().is_empty());
    book.switch(&dir, 0).unwrap();
    let original = book.active().clone();
    let mut changed = original.clone();
    changed
        .hosts
        .insert("A".into(), "192.0.2.3".parse().unwrap());
    book.store(&dir, changed, false).unwrap();
    book.store(&dir, original, false).unwrap();
    assert!(book.certificates().is_empty());
    book.trust(&dir, ip, pin).unwrap();
    book.forget_certs(&dir).unwrap();
    assert!(Profiles::read(&dir).unwrap().certificates().is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn motion_settings_are_per_profile_and_restore_from_history() {
    let dir = std::env::temp_dir().join(format!("pilot-motion-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut book = Profiles::from_hosts(
        &dir,
        Hosts::from([("A".into(), "192.0.2.1".parse().unwrap())]),
    );
    let mut old = serde_json::to_value(&book).unwrap();
    old["items"][0].as_object_mut().unwrap().remove("motion");
    fs::write(dir.join("profiles.json"), old.to_string()).unwrap();
    let mut second = Profiles::read(&dir).unwrap().active().clone();
    assert_eq!(second.motion, crate::motion::Settings::default());
    second.name = "B".into();
    second.motion.seconds = 10;
    second.motion.sweep = true;
    book.store(&dir, second.clone(), true).unwrap();
    second.motion.minutes = 60;
    book.store(&dir, second.clone(), false).unwrap();
    let mut book = Profiles::read(&dir).unwrap();
    assert_eq!(book.active().motion.minutes, 60);
    assert_eq!(book.previous()[0].motion.seconds, 10);
    second.motion.seconds = 0;
    assert!(book.store(&dir, second, false).is_err());
    book.switch(&dir, 0).unwrap();
    assert!(!book.active().motion.sweep);
    fs::remove_dir_all(dir).unwrap();
}
