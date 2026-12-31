use crate::routes::{AUTO, Hosts, Results, best, median};
use adw::{gtk, prelude::*};
use std::collections::BTreeMap;

pub fn style(win: &gtk::ApplicationWindow) {
    let provider = gtk::CssProvider::new();
    provider.load_from_data(include_str!("pilot.css"));
    gtk::style_context_add_provider_for_display(
        &WidgetExt::display(win),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    win.add_css_class("pilot");
}

fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class(class);
    l.set_xalign(0.0);
    l
}
fn line(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, spacing)
}
fn column(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}
fn inset(w: &impl IsA<gtk::Widget>, n: i32) {
    w.set_margin_start(n);
    w.set_margin_end(n);
    w.set_margin_top(n);
    w.set_margin_bottom(n);
}
struct Row {
    addr: gtk::Label,
    button: gtk::Button,
    time: gtk::Label,
    detail: gtk::Label,
    recommended: gtk::Label,
}
pub struct Dashboard {
    controls: gtk::Box,
    name: gtk::Label,
    mode: gtk::Label,
    pub check: gtk::Button,
    pub auto: gtk::Button,
    spinner: gtk::Spinner,
    rows: BTreeMap<String, Row>,
}
impl Dashboard {
    pub fn new(
        hosts: &Hosts,
        keep: &gtk::CheckButton,
        ai: &gtk::Button,
        stack: &gtk::Stack,
    ) -> Self {
        let controls = column(14);
        inset(&controls, 22);
        controls.set_valign(gtk::Align::Center);
        let clamp = adw::Clamp::builder()
            .maximum_size(630)
            .tightening_threshold(510)
            .child(&controls)
            .build();
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&clamp)
            .build();
        stack.add_named(&scroll, Some("home"));
        let hero = line(12);
        let icon = gtk::Image::from_icon_name("io.github.ramongranda.KvmPilot");
        icon.set_pixel_size(54);
        hero.append(&icon);
        let heading = column(1);
        heading.set_hexpand(true);
        let name = label("GL-KVM", "device");
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        name.set_max_width_chars(20);
        let mode = label("", "muted");
        mode.set_ellipsize(gtk::pango::EllipsizeMode::End);
        mode.set_max_width_chars(25);
        heading.append(&name);
        heading.append(&mode);
        hero.append(&heading);
        let auto = gtk::Button::with_label("Conexión automática");
        auto.add_css_class("connect");
        auto.set_valign(gtk::Align::Center);
        auto.set_tooltip_text(Some("Conectar por la ruta más fiable y rápida"));
        hero.append(&auto);
        controls.append(&hero);
        let tools = line(8);
        tools.set_margin_top(6);
        let title = label("Rutas VPN", "heading");
        title.set_hexpand(true);
        tools.append(&title);
        let spinner = gtk::Spinner::new();
        tools.append(&spinner);
        let check = gtk::Button::from_icon_name("view-refresh-symbolic");
        check.set_tooltip_text(Some("Volver a medir las rutas"));
        check.add_css_class("flat");
        check.update_property(&[gtk::accessible::Property::Label("Volver a medir las rutas")]);
        tools.append(&check);
        let group = column(5);
        group.append(&tools);
        let list = column(0);
        list.add_css_class("routes");
        let mut rows = BTreeMap::new();
        for (name, ip) in hosts {
            if !rows.is_empty() {
                let sep = gtk::Separator::new(gtk::Orientation::Horizontal);
                sep.set_margin_start(68);
                sep.set_margin_end(18);
                list.append(&sep);
            }
            let button = gtk::Button::new();
            button.add_css_class("flat");
            button.add_css_class("route");
            inset(&button, 4);
            let line = line(12);
            let badge = label(&name.chars().take(1).collect::<String>(), "badge");
            badge.set_xalign(0.5);
            badge.set_valign(gtk::Align::Center);
            badge.add_css_class(match name.as_str() {
                "NetBird" => "bird",
                "Tailscale" => "scale",
                "ZeroTier" => "zero",
                _ => "custom",
            });
            line.append(&badge);
            let info = column(3);
            info.set_hexpand(true);
            let title = label(name, "route-name");
            title.set_ellipsize(gtk::pango::EllipsizeMode::End);
            title.set_max_width_chars(24);
            info.append(&title);
            let addr = label(&ip.to_string(), "muted");
            addr.add_css_class("detail");
            info.append(&addr);
            line.append(&info);
            let recommended = label("Mejor ruta", "best");
            recommended.set_valign(gtk::Align::Center);
            recommended.set_visible(false);
            line.append(&recommended);
            let metrics = column(3);
            let time = label("—", "metric");
            time.set_xalign(1.);
            let detail = label("Sin medir", "muted");
            detail.add_css_class("detail");
            detail.set_xalign(1.);
            metrics.append(&time);
            metrics.append(&detail);
            line.append(&metrics);
            line.append(&gtk::Image::from_icon_name("go-next-symbolic"));
            button.set_child(Some(&line));
            button.set_tooltip_text(Some(&format!("Conectar por {name}")));
            button.update_property(&[gtk::accessible::Property::Label(&format!(
                "Conectar por {name}"
            ))]);
            list.append(&button);
            rows.insert(
                name.clone(),
                Row {
                    addr,
                    button,
                    time,
                    detail,
                    recommended,
                },
            );
        }
        group.append(&list);
        controls.append(&group);
        let bottom = line(8);
        keep.set_hexpand(true);
        bottom.append(keep);
        ai.set_tooltip_text(Some("Consultar Ollama local con los tiempos medidos"));
        bottom.append(ai);
        controls.append(&bottom);
        Self {
            name,
            mode,
            controls,
            check,
            auto,
            spinner,
            rows,
        }
    }
    pub fn update(&self, p: &crate::config::Profile) {
        self.name.set_text(&p.name);
        self.name.set_tooltip_text(Some(&p.name));
        let mode = format!("Preferida · {}", p.mode);
        self.mode.set_text(&mode);
        self.mode.set_tooltip_text(Some(&mode));
        for (n, row) in &self.rows {
            row.addr.set_text(&p.hosts[n].to_string());
        }
    }
    pub fn button(&self, n: &str) -> gtk::Button {
        if n == AUTO {
            self.auto.clone()
        } else {
            self.rows[n].button.clone()
        }
    }
    pub fn busy(&self, busy: bool) {
        self.controls.set_sensitive(!busy);
        self.spinner.set_spinning(busy);
    }
    pub fn results(&self, r: &Results) {
        let winner = best(r);
        for (n, row) in &self.rows {
            row.recommended
                .set_visible(r.len() > 1 && winner == Some(n));
            let (time, detail) = match r.get(n) {
                Some(v) if !v.is_empty() => (
                    format!("{:.1} ms", median(v) as f64 / 1000.),
                    format!("{}/3 respuestas", v.len()),
                ),
                Some(_) => ("Sin respuesta".into(), "Reintentar".into()),
                None => ("—".into(), "Sin medir".into()),
            };
            row.time.set_text(&time);
            row.detail.set_text(&detail);
            row.button
                .update_property(&[gtk::accessible::Property::Description(&format!(
                    "{time}, {detail}"
                ))]);
        }
    }
}

pub fn missing(win: &gtk::ApplicationWindow, error: &str) {
    let page=adw::StatusPage::builder().icon_name("network-offline-symbolic").title("Revisa la configuración").description(gtk::glib::markup_escape_text(&format!("{error}\nComprueba las direcciones en ~/.config/kvm-pilot y vuelve a abrir la aplicación."))).build();
    win.set_child(Some(&page));
}
