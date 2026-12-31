use crate::{Pilot, config::Profile, routes::AUTO};
use adw::{gtk, prelude::*};
use std::rc::Rc;

pub fn theme(index: u32) {
    let scheme = match index {
        1 => adw::ColorScheme::ForceLight,
        2 => adw::ColorScheme::ForceDark,
        _ => adw::ColorScheme::Default,
    };
    adw::StyleManager::default().set_color_scheme(scheme);
}
pub(crate) fn field(grid: &gtk::Grid, index: i32, label: &str, widget: &impl IsA<gtk::Widget>) {
    let title = gtk::Label::new(Some(label));
    title.set_xalign(0.);
    widget.set_hexpand(true);
    widget
        .as_ref()
        .update_property(&[gtk::accessible::Property::Label(label)]);
    grid.attach(&title, 0, index, 1, 1);
    grid.attach(widget, 1, index, 1, 1);
}
fn select(list: &[&str], selected: u32) -> gtk::DropDown {
    let drop = gtk::DropDown::from_strings(list);
    drop.set_selected(selected);
    drop
}
pub fn edit(p: &Rc<Pilot>, new: bool) {
    editor(p, new, p.profile())
}
fn editor(p: &Rc<Pilot>, new: bool, current: Profile) {
    let Some(win) = p.win.upgrade() else { return };

    let dialog = gtk::Window::builder()
        .transient_for(&win)
        .modal(true)
        .destroy_with_parent(true)
        .default_width(430)
        .default_height(590)
        .title(if new { "Nuevo perfil" } else { "Editar perfil" })
        .build();
    let grid = gtk::Grid::builder()
        .column_spacing(14)
        .row_spacing(12)
        .margin_start(22)
        .margin_end(22)
        .margin_top(20)
        .margin_bottom(18)
        .build();
    let scroll = gtk::ScrolledWindow::builder().child(&grid).build();
    dialog.set_child(Some(&scroll));
    let name = gtk::Entry::builder()
        .max_length(48)
        .placeholder_text("Nombre del perfil")
        .build();
    if !new {
        name.set_text(&current.name)
    }
    field(&grid, 0, "Perfil", &name);
    let mut fields = Vec::new();
    for (i, (route, ip)) in current.hosts.iter().enumerate() {
        let addr = gtk::Entry::builder()
            .text(ip.to_string())
            .input_purpose(gtk::InputPurpose::Url)
            .build();
        field(&grid, 1 + i as i32, route, &addr);
        fields.push((route.clone(), addr));
    }
    let i = 1 + fields.len() as i32;
    let modes: Vec<String> = std::iter::once(AUTO.to_owned())
        .chain(current.hosts.keys().cloned())
        .collect();
    let route = select(
        &modes.iter().map(String::as_str).collect::<Vec<_>>(),
        modes.iter().position(|m| *m == current.mode).unwrap_or(0) as u32,
    );
    field(&grid, i, "Conexión", &route);
    let start = gtk::CheckButton::with_label("Conectar al iniciar");
    start.set_active(current.start);
    grid.attach(&start, 1, i + 1, 1, 1);
    let theme = select(&["Sistema", "Claro", "Oscuro"], current.theme);
    field(&grid, i + 2, "Apariencia", &theme);
    let window = select(
        &["Ventana", "Maximizada", "Pantalla completa"],
        current.window,
    );
    field(&grid, i + 3, "Al conectar", &window);
    let zoom = gtk::SpinButton::with_range(50., 200., 5.);
    zoom.set_value(current.zoom as f64);
    field(&grid, i + 4, "Zoom (%)", &zoom);
    let message = gtk::Label::builder()
        .wrap(true)
        .max_width_chars(40)
        .xalign(0.)
        .build();
    message.set_text("Al guardar se activará el perfil y se volverán a medir sus rutas.");
    grid.attach(&message, 0, i + 5, 2, 1);
    let cancel = gtk::Button::with_label("Cancelar");
    let save = gtk::Button::with_label("Guardar y activar");
    save.add_css_class("suggested-action");
    grid.attach(&cancel, 0, i + 6, 1, 1);
    grid.attach(&save, 1, i + 6, 1, 1);
    let weak = dialog.downgrade();
    cancel.connect_clicked(move |_| {
        if let Some(d) = weak.upgrade() {
            d.close()
        }
    });
    let weak = dialog.downgrade();
    let controller = Rc::downgrade(p);
    save.connect_clicked(move |_| {
        let Some(p) = controller.upgrade() else {
            return;
        };
        let mut hosts = crate::routes::Hosts::new();
        for (n, entry) in &fields {
            let Ok(ip) = entry.text().trim().parse() else {
                message.set_text(&format!("IPv4 no válida para {n}."));
                entry.grab_focus();
                return;
            };
            hosts.insert(n.clone(), ip);
        }
        let profile = Profile {
            name: name.text().trim().into(),
            hosts,
            mode: modes[route.selected() as usize].clone(),
            start: start.is_active(),
            theme: theme.selected(),
            window: window.selected(),
            zoom: zoom.value_as_int() as u32,
            motion: current.motion,
        };
        let result = p.profiles.borrow_mut().store(&p.dir, profile, new);
        if let Err(e) = result {
            message.set_text(&e);
            return;
        }
        if let Some(d) = weak.upgrade() {
            d.close()
        }
        p.apply_profile();
    });
    dialog.present();
}

pub fn history(p: &Rc<Pilot>) {
    let Some(win) = p.win.upgrade() else { return };
    let dialog = gtk::Window::builder()
        .transient_for(&win)
        .destroy_with_parent(true)
        .modal(true)
        .default_width(430)
        .default_height(380)
        .title("Historial del perfil")
        .build();
    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .margin_start(16)
        .margin_end(16)
        .margin_top(16)
        .margin_bottom(16)
        .spacing(8)
        .build();
    dialog.set_child(Some(&gtk::ScrolledWindow::builder().child(&list).build()));
    let book = p.profiles.borrow();
    let versions = book.previous();
    let title = if versions.is_empty() {
        "Aún no hay configuraciones anteriores."
    } else {
        "Elige una versión para revisarla antes de guardar."
    };
    list.append(
        &gtk::Label::builder()
            .label(title)
            .wrap(true)
            .margin_bottom(8)
            .build(),
    );
    for (i, past) in versions.iter().enumerate().rev() {
        let theme = ["Sistema", "Claro", "Oscuro"][past.theme as usize];
        let window = ["Ventana", "Maximizada", "Pantalla completa"][past.window as usize];
        let startup = if past.start {
            "Inicio automático"
        } else {
            "Inicio manual"
        };
        let label = format!(
            "{} · {} · {}\n{theme} · {window} · {} % · {startup}\nRatón · {}",
            i + 1,
            past.name,
            past.mode,
            past.zoom,
            past.motion.description()
        );
        let b = gtk::Button::with_label(&label);
        list.append(&b);
        let weak = dialog.downgrade();
        let controller = Rc::downgrade(p);
        let snapshot = past.clone();
        b.connect_clicked(move |_| {
            if let Some(w) = weak.upgrade() {
                w.close()
            }
            if let Some(p) = controller.upgrade() {
                editor(&p, false, snapshot.clone())
            }
        });
    }
    dialog.present();
}

pub fn certificates(p: &Rc<Pilot>) {
    let Some(win) = p.win.upgrade() else { return };
    let pins = p.profiles.borrow().certificates();
    let message = if pins.is_empty() {
        "No hay excepciones guardadas. Si un certificado no es válido, verifica su huella y elige «Aceptar y recordar» al conectar.".to_string()
    } else {
        let lines = pins
            .iter()
            .map(|(ip, c)| format!("{ip}\n{}", crate::view::fingerprint(&c.sha256)))
            .collect::<Vec<_>>()
            .join("\n\n");
        format!(
            "Huellas SHA-256 aceptadas para este perfil\n\n{lines}\n\nOlvidarlas cerrará el visor de este perfil."
        )
    };
    let dialog = gtk::MessageDialog::builder()
        .transient_for(&win)
        .modal(true)
        .destroy_with_parent(true)
        .text("Certificados del perfil")
        .secondary_text(message)
        .build();
    dialog.add_button("Cerrar", gtk::ResponseType::Cancel);
    if !pins.is_empty() {
        dialog.add_button("Olvidar certificados", gtk::ResponseType::Accept);
    }
    let weak = Rc::downgrade(p);
    dialog.connect_response(move |d, r| {
        d.close();
        if r == gtk::ResponseType::Accept
            && let Some(p) = weak.upgrade()
        {
            let result = p.profiles.borrow_mut().forget_certs(&p.dir);
            match result {
                Ok(()) => {
                    p.home();
                    p.status
                        .set_text("Certificados olvidados. Se comprobarán al conectar.")
                }
                Err(e) => p.status.set_text(&e),
            }
        }
    });
    dialog.present();
}
