use adw::{glib, gtk, prelude::*};
use std::{net::Ipv4Addr, process::Command};
use webkit6::{WebView, prelude::*};

pub fn external(ip: Ipv4Addr) -> bool {
    ["chromium", "google-chrome"].iter().any(|b| {
        Command::new(b)
            .arg(format!("--app=https://{ip}/"))
            .spawn()
            .is_ok()
    })
}

pub fn create() -> WebView {
    let web = WebView::builder()
        .network_session(&webkit6::NetworkSession::new_ephemeral())
        .hexpand(true)
        .vexpand(true)
        .build();
    if let Some(settings) = WebViewExt::settings(&web) {
        settings.set_enable_media_stream(true);
        settings.set_enable_webrtc(true);
        settings.set_hardware_acceleration_policy(webkit6::HardwareAccelerationPolicy::Always);
    }
    web.connect_load_failed_with_tls_errors(confirm_certificate);
    web
}

fn confirm_certificate(
    web: &WebView,
    uri: &str,
    cert: &gtk::gio::TlsCertificate,
    errors: gtk::gio::TlsCertificateFlags,
) -> bool {
    let Some(win) = web.root().and_downcast::<gtk::Window>() else {
        return false;
    };
    let Some(host) = uri
        .strip_prefix("https://")
        .and_then(|s| s.strip_suffix('/'))
        .and_then(|s| s.parse::<Ipv4Addr>().ok())
    else {
        return false;
    };
    let Some(der) = cert.certificate() else {
        return false;
    };
    let Some(hash) = glib::Checksum::new(glib::ChecksumType::Sha256).and_then(|mut c| {
        c.update(&der);
        c.string()
    }) else {
        return false;
    };
    let dialog = gtk::MessageDialog::builder()
 .transient_for(&win)
 .modal(true)
 .text("Comprueba el certificado del KVM")
 .secondary_text(format!("{host} · {errors:?}\nSHA-256\n{hash}\nAcepta solo si has verificado la huella del dispositivo."))
 .build();
    dialog.add_button("Cancelar", gtk::ResponseType::Cancel);
    dialog.add_button("Aceptar esta sesión", gtk::ResponseType::Accept);
    let cert = cert.clone();
    let weak = web.downgrade();
    let uri = uri.to_owned();
    dialog.connect_response(move |d, r| {
        d.close();
        if r == gtk::ResponseType::Accept
            && let Some(view) = weak.upgrade()
            && let Some(session) = view.network_session()
        {
            session.allow_tls_certificate_for_host(&cert, &host.to_string());
            view.load_uri(&uri);
        }
    });
    dialog.present();
    true
}
