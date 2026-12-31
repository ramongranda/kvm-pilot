use crate::config::{Certificate, Profiles};
use adw::{glib, gtk, prelude::*};
use gtk::gio::TlsCertificateFlags as Flags;
use std::{cell::RefCell, net::Ipv4Addr, path::PathBuf, rc::Rc};
use webkit6::{WebView, prelude::*};

#[derive(Clone)]
struct Trust {
    profiles: Rc<RefCell<Profiles>>,
    dir: PathBuf,
    index: usize,
    session: Rc<RefCell<std::collections::BTreeMap<Ipv4Addr, Certificate>>>,
}

pub fn create(profiles: Rc<RefCell<Profiles>>, dir: PathBuf, ip: Ipv4Addr) -> WebView {
    let index = profiles.borrow().selected;
    let access = profiles.borrow().access().remove(&ip);
    let session = crate::access::session(&dir, access.as_ref());
    let trust = Trust {
        profiles,
        dir,
        index,
        session: Default::default(),
    };
    let web = WebView::builder()
        .network_session(&session)
        .hexpand(true)
        .vexpand(true)
        .build();
    // Keep HTML fullscreen inside the viewer. GTK fullscreen belongs to Pilot.
    web.connect_enter_fullscreen(|_| true);
    web.connect_leave_fullscreen(|_| true);
    crate::motion::register(&web);
    if let Some(settings) = WebViewExt::settings(&web) {
        settings.set_enable_media_stream(true);
        settings.set_enable_webrtc(true);
        settings.set_hardware_acceleration_policy(webkit6::HardwareAccelerationPolicy::Always);
    }
    // WebKit can reuse TLS exceptions across ephemeral sessions in one process.
    // Recheck the actual certificate before showing a newly committed KVM page.
    let guard = trust.clone();
    web.connect_load_changed(move |view, event| {
        if event != webkit6::LoadEvent::Committed {
            return;
        }
        let Some((cert, errors)) = view.tls_info() else {
            return;
        };
        if errors.is_empty() {
            return;
        }
        if let Some(uri) = view.uri() {
            guard.confirm(view, &uri, &cert, errors, true);
        }
    });
    if let Some(access) = access {
        crate::access::attach(&web, ip, access, trust.profiles.clone(), index);
    }
    web.connect_load_failed_with_tls_errors(move |web, uri, cert, errors| {
        trust.confirm(web, uri, cert, errors, false)
    });
    web
}

pub fn fingerprint(hash: &str) -> String {
    hash.as_bytes()
        .chunks(16)
        .map(|row| {
            row.chunks(2)
                .map(|pair| String::from_utf8_lossy(pair).to_ascii_uppercase())
                .collect::<Vec<_>>()
                .join(":")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn digest(cert: &gtk::gio::TlsCertificate) -> Option<String> {
    let der = cert.certificate()?;
    let mut c = glib::Checksum::new(glib::ChecksumType::Sha256)?;
    c.update(&der);
    Some(c.string()?.to_string())
}

pub fn verified(web: &WebView, ip: Ipv4Addr, book: &Profiles) -> Option<String> {
    if web.is_loading()
        || web.root().is_none()
        || !web.uri()?.starts_with(&format!("https://{ip}/"))
    {
        return None;
    }
    let (cert, errors) = web.tls_info()?;
    let hash = digest(&cert)?;
    (errors.is_empty()
        || book
            .certificates()
            .get(&ip)
            .is_some_and(|pin| matches(pin, &hash, errors)))
    .then_some(hash)
}
fn can_remember(errors: Flags) -> bool {
    let allowed = Flags::BAD_IDENTITY | Flags::UNKNOWN_CA | Flags::EXPIRED | Flags::NOT_ACTIVATED;
    !errors.is_empty() && allowed.contains(errors)
}
fn matches(pin: &Certificate, hash: &str, errors: Flags) -> bool {
    can_remember(errors) && pin.sha256 == hash && errors.bits() & !pin.errors == 0
}
fn allow(view: &WebView, cert: &gtk::gio::TlsCertificate, host: Ipv4Addr, uri: &str) {
    if let Some(session) = view.network_session() {
        session.allow_tls_certificate_for_host(cert, &host.to_string());
        view.load_uri(uri);
    }
}
impl Trust {
    fn active(&self, host: Ipv4Addr) -> bool {
        let profiles = self.profiles.borrow();
        profiles.selected == self.index && profiles.active().hosts.values().any(|ip| *ip == host)
    }
    fn confirm(
        &self,
        web: &WebView,
        uri: &str,
        cert: &gtk::gio::TlsCertificate,
        errors: Flags,
        committed: bool,
    ) -> bool {
        let Some(win) = web.root().and_downcast::<gtk::Window>() else {
            return false;
        };
        let Some(host) = uri
            .strip_prefix("https://")
            .and_then(|s| s.split_once('/').map(|(authority, _)| authority))
            .and_then(|s| s.parse::<Ipv4Addr>().ok())
        else {
            return false;
        };
        if !self.active(host) {
            return false;
        }
        let Some(hash) = digest(cert) else {
            return false;
        };
        if !web
            .network_session()
            .is_none_or(|session| session.is_ephemeral())
            && let Some(access) = self.profiles.borrow().access().get(&host)
            && (access.hash != hash
                || !self
                    .profiles
                    .borrow()
                    .certificates()
                    .get(&host)
                    .is_some_and(|pin| matches(pin, &hash, errors)))
        {
            web.stop_loading();
            web.load_plain_text("Certificado distinto o sin confianza guardada. Olvida el acceso rápido de esta dirección y verifica su certificado antes de continuar.");
            return true;
        }
        let pin = Certificate {
            sha256: hash.to_string(),
            errors: errors.bits(),
        };
        if committed && self.session.borrow().get(&host) == Some(&pin) {
            return true;
        }
        let pins = self.profiles.borrow().certificates();
        let saved = pins.get(&host);
        if saved.is_some_and(|pin| matches(pin, &hash, errors)) {
            self.session.borrow_mut().insert(host, pin);
            if !committed {
                allow(web, cert, host, uri);
            }
            return true;
        }
        if committed {
            web.stop_loading();
            web.load_uri("about:blank");
        }
        let title = if saved.is_some() {
            "El certificado o sus errores han cambiado"
        } else {
            "Comprueba el certificado del KVM"
        };
        let mut reasons = Vec::new();
        for (flag, reason) in [
            (Flags::EXPIRED, "caducado"),
            (Flags::NOT_ACTIVATED, "aún no válido"),
            (Flags::BAD_IDENTITY, "el nombre no coincide"),
            (Flags::UNKNOWN_CA, "emisor desconocido"),
            (Flags::REVOKED, "revocado"),
            (Flags::INSECURE, "algoritmo inseguro"),
            (Flags::GENERIC_ERROR, "error de validación"),
        ] {
            if errors.contains(flag) {
                reasons.push(reason)
            }
        }
        let message = format!(
            "{host} · {}\n\nSHA-256\n{}\n\nVerifica la huella en el dispositivo antes de aceptar. La excepción solo se aplica a esta IP y perfil.",
            reasons.join(", "),
            fingerprint(&hash)
        );
        let dialog = gtk::MessageDialog::builder()
            .transient_for(&win)
            .modal(true)
            .destroy_with_parent(true)
            .text(title)
            .secondary_text(message)
            .build();
        dialog.add_button("Cancelar", gtk::ResponseType::Cancel);
        dialog.set_default_response(gtk::ResponseType::Cancel);
        if !errors.contains(Flags::REVOKED) {
            dialog.add_button("Solo esta sesión", gtk::ResponseType::Accept);
            if can_remember(errors) {
                dialog.add_button("Aceptar y recordar", gtk::ResponseType::Yes);
            }
        }
        let cert = cert.clone();
        let weak = web.downgrade();
        let uri = uri.to_owned();
        let trust = self.clone();

        dialog.connect_response(move |d, r| {
            d.close();
            if !matches!(r, gtk::ResponseType::Accept | gtk::ResponseType::Yes) {
                return;
            }
            let Some(view) = weak.upgrade() else { return };
            if view.root().is_none() || !trust.active(host) {
                return;
            }
            if r == gtk::ResponseType::Yes
                && let Err(e) = trust
                    .profiles
                    .borrow_mut()
                    .trust(&trust.dir, host, pin.clone())
            {
                let warning = gtk::MessageDialog::builder()
                    .transient_for(&win)
                    .modal(true)
                    .text("Solo se aceptará durante esta sesión")
                    .secondary_text(e)
                    .buttons(gtk::ButtonsType::Close)
                    .build();
                warning.connect_response(|d, _| d.close());
                warning.present();
            }
            trust.session.borrow_mut().insert(host, pin.clone());
            allow(&view, &cert, host, &uri);
        });
        dialog.present();
        true
    }
}
#[test]
fn pin_requires_same_certificate_and_no_new_failures() {
    let pin = Certificate {
        sha256: "a".into(),
        errors: (Flags::BAD_IDENTITY | Flags::UNKNOWN_CA).bits(),
    };
    assert!(matches(&pin, "a", Flags::BAD_IDENTITY));
    assert!(!matches(&pin, "b", Flags::BAD_IDENTITY));
    assert!(!matches(&pin, "a", Flags::BAD_IDENTITY | Flags::EXPIRED));
    assert!(!can_remember(Flags::REVOKED | Flags::UNKNOWN_CA));
    assert!(!can_remember(Flags::GENERIC_ERROR));
}
