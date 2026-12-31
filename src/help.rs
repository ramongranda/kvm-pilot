use crate::{APP_ID, panel_button};
use adw::{gtk, prelude::*};

pub fn footer(win: &gtk::ApplicationWindow, sidebar: &adw::OverlaySplitView) -> gtk::Box {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    bar.add_css_class("pilot-panel");
    for (name, icon, show_about) in [
        ("Ayuda", "help-browser-symbolic", false),
        ("Acerca de", "help-about-symbolic", true),
    ] {
        let button = panel_button(name, icon);
        button.set_hexpand(true);
        bar.append(&button);
        let win = win.downgrade();
        let sidebar = sidebar.downgrade();
        button.connect_clicked(move |_| {
            if let (Some(win), Some(sidebar)) = (win.upgrade(), sidebar.upgrade()) {
                sidebar.set_show_sidebar(false);
                if show_about {
                    adw::AboutWindow::builder()
                        .transient_for(&win)
                        .modal(true)
                        .destroy_with_parent(true)
                        .application_icon(APP_ID)
                        .application_name("KVM Pilot")
                        .version(env!("CARGO_PKG_VERSION"))
                        .developer_name("Ramón Granda García")
                        .comments("Cliente independiente de escritorio para GL-KVM.")
                        .license_type(gtk::License::MitX11)
                        .copyright("© 2026 Ramón Granda García")
                        .build()
                        .present();
                } else {
                    guide(&win);
                }
            }
        });
    }
    bar
}

fn guide(parent: &gtk::ApplicationWindow) {
    let win = gtk::Window::builder()
        .title("Ayuda de KVM Pilot")
        .transient_for(parent)
        .modal(true)
        .destroy_with_parent(true)
        .default_width(430)
        .default_height(490)
        .build();
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .margin_top(16)
        .margin_bottom(16)
        .margin_start(16)
        .margin_end(16)
        .valign(gtk::Align::Start)
        .css_classes(["boxed-list"])
        .build();
    for (title, icon, text) in [
        (
            "Conectar al KVM",
            "network-vpn-symbolic",
            "Pulsa «Conexión automática» para elegir la mejor ruta disponible. Si prefieres una red concreta, selecciona NetBird, Tailscale o ZeroTier. Activa «Conectar al iniciar» para repetir tu elección.",
        ),
        (
            "Perfiles y rutas",
            "avatar-default-symbolic",
            "Abre el panel superior izquierdo para cambiar de ruta o perfil. «Nuevo perfil» copia los ajustes actuales. Cambiar de perfil cierra el visor. En «Historial del perfil» puedes recuperar ajustes anteriores.",
        ),
        (
            "Contraseña y segundo factor",
            "dialog-password-symbolic",
            "Conecta y abre «Acceso rápido» en el panel lateral. El llavero comparte la contraseña entre rutas del mismo perfil con idéntica huella TLS. La sesión se recuerda por IP. Si se solicita un código, introdúcelo desde tu autenticador.",
        ),
        (
            "Pantalla completa",
            "view-fullscreen-symbolic",
            "F11 alterna la pantalla completa de KVM Pilot. También puedes salir acercando el puntero al borde superior y pulsando el icono de la izquierda. El botón de GL-KVM amplía solo el vídeo. El pie vuelve al cerrar ambos modos.",
        ),
        (
            "Movimiento del ratón",
            "input-mouse-symbolic",
            "Elige el modo absoluto en GL-KVM. Pulsa el icono del ratón en la cabecera y elige «Guardar e iniciar». El color turquesa indica actividad. Para detenerla pulsa Ctrl + Mayús + M, incluso en pantalla completa.",
        ),
        (
            "Si no conecta",
            "dialog-information-symbolic",
            "Comprueba que la VPN esté conectada y revisa la IP en «Editar perfil». Vuelve a comprobar las rutas. Si cambia un certificado, verifica su huella con el administrador del KVM antes de aceptarlo.",
        ),
    ] {
        let row = adw::ExpanderRow::builder().title(title).build();
        row.add_prefix(&gtk::Image::from_icon_name(icon));
        let body = gtk::Label::builder()
            .label(text)
            .wrap(true)
            .xalign(0.)
            .margin_start(16)
            .margin_end(16)
            .margin_top(12)
            .margin_bottom(12)
            .build();
        row.add_row(&body);
        list.append(&row);
        if row.index() == 0 {
            row.set_expanded(true);
        }
    }
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&list)
        .build();
    win.set_child(Some(&scroll));
    win.present();
}
