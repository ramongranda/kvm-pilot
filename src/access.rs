use crate::{
    Pilot,
    config::Profiles,
    vault::{self, Operation},
    view,
};
use adw::{glib, gtk, prelude::*};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    net::Ipv4Addr,
    os::unix::fs::DirBuilderExt,
    path::Path,
    rc::Rc,
};
use webkit6::{NetworkSession, WebView, prelude::*};

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Access {
    pub hash: String,
    password: Option<String>,
    storage: Option<String>,
}

impl Access {
    pub fn valid(&self) -> bool {
        self.hash.len() == 64
            && self.hash.bytes().all(|b| b.is_ascii_hexdigit())
            && self
                .password
                .iter()
                .chain(self.storage.iter())
                .all(|id| glib::uuid_string_is_valid(id))
    }
}
// A route switch changes the HTTPS origin. Prefer a reachable, previously used
// persistent store when reopening, without copying cookies between addresses.
pub fn resume_route<'a>(
    book: &Profiles,
    dir: &Path,
    results: &'a crate::routes::Results,
) -> Option<&'a str> {
    let entries = book.access();
    results
        .iter()
        .filter(|(_, samples)| !samples.is_empty())
        .filter_map(|(name, samples)| {
            let ip = book.active().hosts.get(name)?;
            let id = entries.get(ip)?.storage.as_ref()?;
            let path = dir.join("sessions").join(id);
            if !path.is_dir() {
                return None;
            }
            let last = path
                .join("last-used")
                .metadata()
                .and_then(|m| m.modified())
                .ok();
            Some((name.as_str(), last, samples))
        })
        .max_by_key(|(_, last, samples)| {
            (
                *last,
                samples.len(),
                std::cmp::Reverse(crate::routes::median(samples)),
            )
        })
        .map(|(name, _, _)| name)
}

pub fn session(dir: &Path, access: Option<&Access>) -> NetworkSession {
    let Some(id) = access.and_then(|a| a.storage.as_ref()) else {
        return NetworkSession::new_ephemeral();
    };
    let path = dir.join("sessions").join(id);
    if std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&path)
        .is_err()
    {
        return NetworkSession::new_ephemeral();
    }
    let data = path.join("data");
    let cache = path.join("cache");
    let cookies = path.join("cookies.sqlite");
    let (Some(data), Some(cache), Some(cookies)) =
        (data.to_str(), cache.to_str(), cookies.to_str())
    else {
        return NetworkSession::new_ephemeral();
    };
    let session = NetworkSession::new(Some(data), Some(cache));
    if let Some(manager) = session.cookie_manager() {
        manager.set_persistent_storage(cookies, webkit6::CookiePersistentStorage::Sqlite);
    }
    session
}

async fn fill(web: &WebView, ip: Ipv4Addr, password: String) -> bool {
    let args = glib::VariantDict::new(None);
    args.insert("expected", format!("https://{ip}"));
    args.insert("password", password);
    web.call_async_javascript_function_future(
        include_str!("login.js"),
        Some(&args.end()),
        Some("pilot.login"),
        None,
    )
    .await
    .is_ok_and(|v| v.to_boolean())
}

type Entries = BTreeMap<Ipv4Addr, Access>;

fn password_id(book: &Profiles, ip: Ipv4Addr, hash: &str) -> Option<String> {
    if !book.active().hosts.values().any(|addr| *addr == ip) {
        return None;
    }
    let entries = book.access();
    if let Some(local) = entries.get(&ip) {
        if local.hash != hash {
            return None;
        }
        if local.password.is_some() {
            return local.password.clone();
        }
    }
    // Older profiles may have separate passwords. Never guess between them.
    let mut ids = entries
        .values()
        .filter(|a| a.hash == hash)
        .filter_map(|a| a.password.as_ref());
    let first = ids.next()?;
    ids.all(|id| id == first).then(|| first.clone())
}

fn credential(
    web: &WebView,
    ip: Ipv4Addr,
    book: &Profiles,
    index: usize,
) -> Option<(String, String)> {
    if book.selected != index {
        return None;
    }
    let hash = view::verified(web, ip, book)?;
    Some((password_id(book, ip, &hash)?, hash))
}

pub fn attach(web: &WebView, ip: Ipv4Addr, book: Rc<RefCell<Profiles>>, index: usize, dir: &Path) {
    let dir = dir.to_owned();
    web.connect_load_changed(move |web, event| {
        if event != webkit6::LoadEvent::Finished {
            return;
        }
        {
            let profiles = book.borrow();
            if profiles.selected == index
                && let Some(access) = profiles.access().get(&ip)
                && let Some(id) = &access.storage
                && view::verified(web, ip, &profiles).as_ref() == Some(&access.hash)
                && web.network_session().is_some_and(|s| !s.is_ephemeral())
            {
                let _ = std::fs::write(dir.join("sessions").join(id).join("last-used"), b"");
            }
        }
        let Some(key) = credential(web, ip, &book.borrow(), index) else {
            return;
        };
        let id = key.0.clone();
        let book = book.clone();
        let web = web.downgrade();
        glib::spawn_future_local(async move {
            if let Ok(password) = vault::run(id, Operation::Read).await
                && let Some(web) = web.upgrade()
                && credential(&web, ip, &book.borrow(), index).as_ref() == Some(&key)
            {
                fill(&web, ip, password).await;
            }
        });
    });
}

fn current(p: &Pilot) -> Option<(Ipv4Addr, String)> {
    let state = p.state.borrow();
    let ip = *p.profile().hosts.get(&state.current)?;
    Some((
        ip,
        view::verified(state.web.as_ref()?, ip, &p.profiles.borrow())?,
    ))
}

pub fn dialog(p: &Rc<Pilot>) {
    let Some(win) = p.win.upgrade() else { return };
    let active = current(p);
    let entries = p.profiles.borrow().access();
    let d = gtk::Dialog::builder()
        .title(tr!(quick_access))
        .modal(true)
        .transient_for(&win)
        .destroy_with_parent(true)
        .default_width(420)
        .build();
    let panel = d.content_area();
    panel.set_spacing(12);
    panel.set_margin_top(16);
    panel.set_margin_bottom(16);
    panel.set_margin_start(20);
    panel.set_margin_end(20);
    let note = |text: &str| {
        let l = gtk::Label::builder()
            .label(text)
            .wrap(true)
            .max_width_chars(46)
            .xalign(0.)
            .build();
        panel.append(&l);
        l
    };
    let feedback = gtk::Label::builder().wrap(true).max_width_chars(45).build();
    if let Some((ip, hash)) = active {
        let old = entries.get(&ip).cloned();
        note(&format!("{}  ·  {ip}", p.profile().name)).add_css_class("heading");
        if old.as_ref().is_some_and(|a| a.hash != hash) {
            note(tr!(cert_changed_reset));
        } else {
            let keep = gtk::CheckButton::with_label(tr!(remember_session));
            keep.set_active(old.as_ref().is_some_and(|a| a.storage.is_some()));
            panel.append(&keep);
            note(tr!(session_hint)).add_css_class("dim-label");
            let save = gtk::CheckButton::with_label(tr!(share_password));
            let shared = password_id(&p.profiles.borrow(), ip, &hash);
            let saved = shared.is_some();
            save.set_active(saved);
            panel.append(&save);
            note(tr!(share_hint)).add_css_class("dim-label");
            let pass = gtk::PasswordEntry::builder()
                .placeholder_text(if saved {
                    tr!(keep_password)
                } else {
                    tr!(password)
                })
                .build();
            save.bind_property("active", &pass, "visible")
                .sync_create()
                .build();
            panel.append(&pass);
            note(tr!(factor_hint));
            let apply = gtk::Button::with_label(tr!(reconnect));
            apply.add_css_class("suggested-action");
            panel.append(&apply);
            let p = p.clone();
            let dialog = d.downgrade();
            let feedback = feedback.clone();
            apply.connect_clicked(move |_| {
                if current(&p) != Some((ip, hash.clone())) {
                    feedback.set_text(tr!(connection_changed));
                    return;
                }
                let password = save
                    .is_active()
                    .then(|| pass.text().to_string())
                    .filter(|s| !s.is_empty());
                if save.is_active() && !saved && password.is_none() {
                    feedback.set_text(tr!(enter_password));
                    return;
                }
                let id = || glib::uuid_string_random().to_string();
                let next = Some(Access {
                    hash: hash.clone(),
                    password: save.is_active().then(|| shared.clone().unwrap_or_else(id)),
                    storage: keep.is_active().then(|| {
                        old.as_ref()
                            .and_then(|a| a.storage.clone())
                            .unwrap_or_else(id)
                    }),
                });
                pass.set_text("");
                if let Some(d) = dialog.upgrade() {
                    update(&d, &feedback, &p, ip, next, password);
                }
            });
        }
    } else {
        note(tr!(connect_first));
    }
    for ip in entries.keys().copied() {
        let label = match (
            entries[&ip].password.is_some(),
            entries[&ip].storage.is_some(),
        ) {
            (true, true) => tr!(forget_both, ip = ip),
            (true, false) => tr!(forget_password, ip = ip),
            _ => tr!(forget_session, ip = ip),
        };
        let forget = gtk::Button::with_label(&label);
        forget.add_css_class("flat");
        panel.append(&forget);
        let dialog = d.downgrade();
        let p = p.clone();
        let feedback = feedback.clone();
        forget.connect_clicked(move |_| {
            if let Some(d) = dialog.upgrade() {
                update(&d, &feedback, &p, ip, None, None)
            }
        });
    }
    panel.append(&feedback);
    d.add_button(tr!(close), gtk::ResponseType::Close);
    d.connect_response(|d, _| d.close());
    d.present();
}

fn update(
    d: &gtk::Dialog,
    feedback: &gtk::Label,
    p: &Rc<Pilot>,
    ip: Ipv4Addr,
    next: Option<Access>,
    password: Option<String>,
) {
    let d = d.clone();
    let feedback = feedback.clone();
    let p = p.clone();
    let route = p.state.borrow().current.clone();
    let mode = p.state.borrow().mode.clone();
    d.set_sensitive(false);
    d.set_deletable(false);
    glib::spawn_future_local(async move {
        let reconnect = next.is_some();
        let result = save_access(&p, ip, next, password).await;
        d.set_sensitive(true);
        d.set_deletable(true);
        match result {
            Err(message) => feedback.set_text(&message),
            Ok(()) => {
                d.close();
                if p.profile().hosts.get(&route) == Some(&ip)
                    && (p.state.borrow().current == route || p.state.borrow().current.is_empty())
                {
                    p.home();
                    if reconnect {
                        p.measure_route(mode, false, Some(route))
                    }
                }
            }
        }
    });
}

// Keep one vault reference per device. Other routes retain their own storage.
fn updated(mut entries: Entries, ip: Ipv4Addr, next: Option<Access>) -> Entries {
    let old = entries.remove(&ip);
    if let Some(device) = next.as_ref().or(old.as_ref())
        && (next.is_some() || device.password.is_some())
    {
        entries.retain(|_, a| {
            if a.hash == device.hash {
                a.password = None;
            }
            a.storage.is_some() || a.password.is_some()
        });
    }
    if let Some(a) = next
        && (a.password.is_some() || a.storage.is_some())
    {
        entries.insert(ip, a);
    }
    entries
}
fn ids(entries: &Entries) -> BTreeSet<String> {
    entries
        .values()
        .filter_map(|a| a.password.clone())
        .collect()
}

async fn save_access(
    p: &Pilot,
    ip: Ipv4Addr,
    next: Option<Access>,
    password: Option<String>,
) -> Result<(), String> {
    let entries = p.profiles.borrow().access();
    let before = ids(&entries);
    let old = entries.get(&ip).cloned();
    let storage = next.as_ref().and_then(|a| a.storage.clone());
    let new_id = next.as_ref().and_then(|a| a.password.clone());
    let entries = updated(entries, ip, next);
    let after = ids(&entries);
    if let (Some(id), Some(password)) = (new_id, password) {
        vault::run(id, Operation::Write(password)).await?;
    }
    for id in before.difference(&after) {
        vault::run(id.clone(), Operation::Delete).await?;
    }
    let result = p.profiles.borrow_mut().set_access(&p.dir, entries);
    if let Err(e) = result {
        for id in after.difference(&before) {
            let _ = vault::run(id.clone(), Operation::Delete).await;
        }
        return Err(e);
    }
    if let Some(id) = old.and_then(|a| a.storage)
        && Some(&id) != storage.as_ref()
    {
        if p.profile().hosts.get(&p.state.borrow().current) == Some(&ip) {
            p.home();
        }
        let path = p.dir.join("sessions").join(id);
        if let Err(e) = std::fs::remove_dir_all(path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(tr!(clear_error).into());
        }
    }
    Ok(())
}

#[cfg(test)]
pub async fn exercise(web: &WebView, dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let ip = "192.0.2.1".parse().unwrap();
    let other = "192.0.2.2".parse().unwrap();
    let id = glib::uuid_string_random().to_string();
    let access = Access {
        hash: "a".repeat(64),
        password: Some(glib::uuid_string_random().to_string()),
        storage: Some(id.clone()),
    };
    let mut profiles = Profiles::from_hosts(dir, crate::routes::Hosts::from([("VPN".into(), ip)]));
    assert!(session(dir, None).is_ephemeral());
    assert!(password_id(&profiles, other, &access.hash).is_none());
    profiles
        .set_access(dir, Entries::from([(ip, access.clone())]))
        .unwrap();
    let mut profiles = Profiles::read(dir).unwrap();
    assert!(profiles.access().get(&ip) == Some(&access));
    let mut copy = profiles.active().clone();
    copy.name = "other".into();
    profiles.store(dir, copy, true).unwrap();
    assert!(profiles.access().is_empty());
    async fn stored_value(session: &NetworkSession, site: &str, write: bool) -> String {
        let web = WebView::builder().network_session(session).build();
        web.load_html("<title>session-store</title>", Some(site));
        for _ in 0..100 {
            if web.title().as_deref() == Some("session-store") && !web.is_loading() {
                break;
            }
            glib::timeout_future(std::time::Duration::from_millis(30)).await;
        }
        let js = if write {
            "localStorage.setItem('test','persisted');localStorage.getItem('test')"
        } else {
            "localStorage.getItem('test') || 'empty'"
        };
        web.evaluate_javascript_future(js, None, None)
            .await
            .unwrap()
            .to_string()
    }
    let site = "https://192.0.2.1/";
    {
        let saved = session(dir, Some(&access));
        assert!(!saved.is_ephemeral());
        assert_eq!(stored_value(&saved, site, true).await, "persisted");
        let manager = saved.cookie_manager().unwrap();
        let cookie = webkit6::soup::Cookie::new("test", "temporary", "192.0.2.1", "/", 3600);
        manager.add_cookie_future(&cookie).await.unwrap();
        assert_eq!(manager.cookies_future(site).await.unwrap().len(), 1);
    }
    let fresh = session(dir, Some(&access));
    assert_eq!(stored_value(&fresh, site, false).await, "persisted");
    assert_eq!(
        stored_value(&fresh, "https://192.0.2.2/", false).await,
        "empty"
    );
    assert_eq!(
        fresh
            .cookie_manager()
            .unwrap()
            .cookies_future(site)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(
        session(dir, None)
            .cookie_manager()
            .unwrap()
            .cookies_future(site)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        dir.join("sessions")
            .join(id)
            .metadata()
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert!(view::verified(web, ip, &profiles).is_none());
    let js = |s: &str| web.evaluate_javascript_future(s, None, None);
    js("document.body.innerHTML='<form><input type=password name=password><input autocomplete=one-time-code></form>';").await.unwrap();
    let password = "test-'\\-ñ";
    assert!(!fill(web, other, password.into()).await);
    assert!(fill(web, ip, password.into()).await);
    assert!(
        js("document.querySelectorAll('input')[1].value===''")
            .await
            .unwrap()
            .to_boolean()
    );
    assert!(!fill(web, ip, "overwrite".into()).await);
    for form in [
        "<input type=password name=otp>",
        "<input type=password autocomplete=one-time-code>",
        "<input type=password name=password><input type=password>",
        "<form action=https://example.com><input type=password name=password></form>",
        "<input type=password autocomplete=new-password>",
        "<input type=password maxlength=6>",
    ] {
        js(&format!("document.body.innerHTML='{form}'"))
            .await
            .unwrap();
        assert!(!fill(web, ip, password.into()).await);
    }
}

#[test]
fn shared_password_is_scoped_to_profile_and_verified_device() {
    let dir = std::env::temp_dir().join(glib::uuid_string_random().as_str());
    std::fs::create_dir(&dir).unwrap();
    let [a, b, c] = [1, 2, 3].map(|n| Ipv4Addr::new(192, 0, 2, n));
    let hosts = crate::routes::Hosts::from([
        ("NetBird".into(), a),
        ("Tailscale".into(), b),
        ("ZeroTier".into(), c),
    ]);
    let mut book = Profiles::from_hosts(&dir, hosts);
    let id = || glib::uuid_string_random().to_string();
    let first = Access {
        hash: "a".repeat(64),
        password: Some(id()),
        storage: Some(id()),
    };
    let hash = &first.hash;
    let mut second = Access {
        hash: hash.clone(),
        password: None,
        storage: Some(id()),
    };
    book.set_access(
        &dir,
        Entries::from([(a, first.clone()), (b, second.clone())]),
    )
    .unwrap();
    let mut measurements = crate::routes::Results::from([
        ("NetBird".into(), vec![30]),
        ("Tailscale".into(), vec![20]),
        ("ZeroTier".into(), vec![5]),
    ]);
    assert!(resume_route(&book, &dir, &measurements).is_none());
    let saved = dir.join("sessions").join(first.storage.as_ref().unwrap());
    std::fs::create_dir_all(&saved).unwrap();
    assert_eq!(resume_route(&book, &dir, &measurements), Some("NetBird"));
    std::fs::create_dir_all(dir.join("sessions").join(second.storage.as_ref().unwrap())).unwrap();
    std::fs::write(saved.join("last-used"), b"").unwrap();
    assert_eq!(resume_route(&book, &dir, &measurements), Some("NetBird"));
    measurements.get_mut("NetBird").unwrap().clear();
    assert_eq!(resume_route(&book, &dir, &measurements), Some("Tailscale"));
    measurements.get_mut("Tailscale").unwrap().clear();
    assert!(resume_route(&book, &dir, &measurements).is_none());
    let mut book = Profiles::read(&dir).unwrap();
    for ip in [a, b, c] {
        assert_eq!(password_id(&book, ip, hash), first.password);
        assert!(password_id(&book, ip, &"b".repeat(64)).is_none());
    }
    assert!(password_id(&book, Ipv4Addr::LOCALHOST, hash).is_none());
    let mut copy = book.active().clone();
    copy.name = "Office".into();
    book.store(&dir, copy, true).unwrap();
    assert!(password_id(&book, a, hash).is_none());
    book.switch(&dir, 0).unwrap();
    second.password = Some(id());
    let mut legacy = book.access();
    legacy.insert(b, second.clone());
    book.set_access(&dir, legacy).unwrap();
    assert!(password_id(&book, c, hash).is_none());
    let merged = updated(book.access(), b, Some(second.clone()));
    assert_eq!(merged[&a].storage, first.storage);
    assert_eq!(ids(&merged).len(), 1);
    book.set_access(&dir, merged).unwrap();
    assert_eq!(password_id(&book, a, hash), second.password);
    let removed = updated(
        book.access(),
        c,
        Some(Access {
            hash: hash.clone(),
            password: None,
            storage: None,
        }),
    );
    assert!(ids(&removed).is_empty());
    assert_eq!(removed[&b].storage, second.storage);
    assert_eq!(removed[&a].storage, first.storage);
    std::fs::remove_dir_all(dir).unwrap();
}
