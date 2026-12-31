use crate::{
    Pilot,
    config::Profiles,
    vault::{self, Operation},
    view,
};
use adw::{glib, gtk, prelude::*};
use std::{cell::RefCell, net::Ipv4Addr, os::unix::fs::DirBuilderExt, path::Path, rc::Rc};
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

pub fn attach(
    web: &WebView,
    ip: Ipv4Addr,
    access: Access,
    book: Rc<RefCell<Profiles>>,
    index: usize,
) {
    let Some(id) = access.password.clone() else {
        return;
    };
    web.connect_load_changed(move |web, event| {
        if event != webkit6::LoadEvent::Finished {
            return;
        }
        let book = book.clone();
        let access = access.clone();
        let trusted = move |web: &WebView| {
            let profiles = book.borrow();
            profiles.selected == index
                && profiles.access().get(&ip) == Some(&access)
                && view::verified(web, ip, &profiles).as_ref() == Some(&access.hash)
        };
        if !trusted(web) {
            return;
        }
        let id = id.clone();
        let web = web.downgrade();
        glib::spawn_future_local(async move {
            if let Ok(password) = vault::run(id, Operation::Read).await
                && let Some(web) = web.upgrade()
                && trusted(&web)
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
        .title("Acceso rápido")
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
            note(
                "El certificado ha cambiado. Olvida el acceso anterior antes de configurar uno nuevo.",
            );
        } else {
            let keep = gtk::CheckButton::with_label("Recordar sesión en este equipo");
            keep.set_active(old.as_ref().is_some_and(|a| a.storage.is_some()));
            panel.append(&keep);
            note("Guarda datos del sitio en disco hasta que los borres. El KVM decide cuándo vuelve a pedir identificación.").add_css_class("dim-label");
            let save = gtk::CheckButton::with_label("Autorrellenar desde el llavero de GNOME");
            let saved = old.as_ref().is_some_and(|a| a.password.is_some());
            save.set_active(saved);
            panel.append(&save);
            let pass = gtk::PasswordEntry::builder()
                .placeholder_text(if saved {
                    "En blanco para conservar la contraseña"
                } else {
                    "Contraseña del KVM"
                })
                .build();
            save.bind_property("active", &pass, "visible")
                .sync_create()
                .build();
            panel.append(&pass);
            note(
                "Introduce el segundo factor en el KVM cuando lo solicite. Nunca escribas aquí un código de Authenticator. Guardar vuelve a conectar con el modo elegido.",
            );
            let apply = gtk::Button::with_label("Guardar y reconectar");
            apply.add_css_class("suggested-action");
            panel.append(&apply);
            let p = p.clone();
            let dialog = d.downgrade();
            let feedback = feedback.clone();
            apply.connect_clicked(move |_| {
                if current(&p) != Some((ip, hash.clone())) {
                    feedback.set_text("La conexión cambió. Vuelve a abrir Acceso rápido.");
                    return;
                }
                let password = save
                    .is_active()
                    .then(|| pass.text().to_string())
                    .filter(|s| !s.is_empty());
                if save.is_active() && !saved && password.is_none() {
                    feedback.set_text("Escribe la contraseña del KVM.");
                    return;
                }
                let id = || glib::uuid_string_random().to_string();
                let next = (save.is_active() || keep.is_active()).then(|| Access {
                    hash: hash.clone(),
                    password: save.is_active().then(|| {
                        old.as_ref()
                            .and_then(|a| a.password.clone())
                            .unwrap_or_else(id)
                    }),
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
        note(
            "Conecta primero al KVM. Si usa un certificado propio, verifica su huella y elige «Aceptar y recordar».",
        );
    }
    for ip in entries.keys().copied() {
        let forget = gtk::Button::with_label(&format!("Olvidar acceso de {ip}"));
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
    d.add_button("Cerrar", gtk::ResponseType::Close);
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
                        p.choose(mode)
                    }
                }
            }
        }
    });
}

async fn save_access(
    p: &Pilot,
    ip: Ipv4Addr,
    next: Option<Access>,
    password: Option<String>,
) -> Result<(), String> {
    let old = p.profiles.borrow().access().remove(&ip);
    let new_id = next.as_ref().and_then(|a| a.password.clone());
    if let (Some(id), Some(password)) = (new_id.clone(), password) {
        vault::run(id, Operation::Write(password)).await?;
    }
    if let Some(id) = old.as_ref().and_then(|a| a.password.clone())
        && Some(&id) != new_id.as_ref()
    {
        vault::run(id, Operation::Delete).await?;
    }
    let storage = next.as_ref().and_then(|a| a.storage.clone());
    let result = p.profiles.borrow_mut().set_access(&p.dir, ip, next);
    if let Err(e) = result {
        if let Some(id) = new_id
            && old.as_ref().and_then(|a| a.password.as_ref()) != Some(&id)
        {
            let _ = vault::run(id, Operation::Delete).await;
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
            return Err("Acceso desactivado. No se pudieron borrar los datos del sitio.".into());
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
    assert!(
        profiles
            .set_access(dir, other, Some(access.clone()))
            .is_err()
    );
    profiles.set_access(dir, ip, Some(access.clone())).unwrap();
    let mut profiles = Profiles::read(dir).unwrap();
    assert!(profiles.access().get(&ip) == Some(&access));
    let mut copy = profiles.active().clone();
    copy.name = "other".into();
    profiles.store(dir, copy, true).unwrap();
    assert!(profiles.access().is_empty());
    let site = "https://192.0.2.1/";
    {
        let saved = session(dir, Some(&access));
        assert!(!saved.is_ephemeral());
        let manager = saved.cookie_manager().unwrap();
        let cookie = webkit6::soup::Cookie::new("test", "temporary", "192.0.2.1", "/", 3600);
        manager.add_cookie_future(&cookie).await.unwrap();
        assert_eq!(manager.cookies_future(site).await.unwrap().len(), 1);
    }
    let fresh = session(dir, Some(&access));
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
