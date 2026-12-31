mod config;
mod routes;
mod view;

use adw::{glib, gtk, prelude::*};
use routes::{AUTO, Hosts, Results, best, scan, summary};
use std::{cell::RefCell, path::PathBuf, process::Command, rc::Rc};
use webkit6::prelude::*;

fn main() {
    let dir = PathBuf::from(std::env::var_os("HOME").unwrap()).join(".config/kvm-pilot");
    if std::env::args().nth(1).as_deref() == Some("--check") {
        let h = config::load(&dir).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(2)
        });
        let r = scan(h, 3);
        println!("{}", summary(&r));
        std::process::exit(if best(&r).is_some() { 0 } else { 1 });
    }
    let start = std::time::Instant::now();
    let app = adw::Application::builder()
        .application_id("io.github.ramongranda.KvmPilot.Native")
        .build();
    app.connect_activate(move |app| {
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        let win = gtk::ApplicationWindow::builder()
            .application(app)
            .title("KVM Pilot")
            .default_width(620)
            .default_height(400)
            .build();
        if std::env::var_os("KVM_PILOT_TIMING").is_some() {
            win.connect_map(move |_| eprintln!("map {:?}", start.elapsed()));
        }
        match config::load(&dir) {
            Ok(h) => setup(&win, dir.clone(), h),
            Err(e) => win.set_child(Some(&gtk::Label::new(Some(&e)))),
        }
        win.present();
    });
    app.run();
}

fn service(name: &str) {
    let unit = match name {
        "ZeroTier" => "zerotier-one",
        "Tailscale" => "tailscaled",
        "NetBird" => "netbird",
        _ => return,
    };
    if !Command::new("systemctl")
        .args(["is-active", "--quiet", unit])
        .status()
        .is_ok_and(|s| s.success())
    {
        let _ = Command::new("timeout")
            .args(["60", "systemctl", "start", unit])
            .status();
    }
}
fn explain(r: Results) -> String {
    let metrics: Vec<_> = r.values().map(|v| (v.len(), v)).collect();
    let body = serde_json::json!({"model":"qwen2.5:3b","stream":false,"prompt":format!("En dos frases en español recomienda una ruta por número desde 1. Éxitos y tiempos HTTPS en microsegundos: {metrics:?}. Prioriza disponibilidad.")});
    let out = Command::new("curl")
        .args([
            "-q",
            "--noproxy",
            "*",
            "-fsS",
            "--max-time",
            "60",
            "--json",
            &body.to_string(),
            "http://127.0.0.1:11434/api/generate",
        ])
        .output();
    out.ok()
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
        .and_then(|j| j["response"].as_str().map(str::to_owned))
        .unwrap_or_else(|| "Comprueba Ollama y el modelo qwen2.5:3b.".into())
}
#[derive(Default)]
struct State {
    mode: String,
    current: String,
    failures: u8,
    busy: bool,
    epoch: u64,
    last: Results,
    web: Option<webkit6::WebView>,
}
struct Pilot {
    hosts: Hosts,
    dir: PathBuf,
    state: RefCell<State>,
    win: glib::WeakRef<gtk::ApplicationWindow>,
    stack: gtk::Stack,
    keep: gtk::CheckButton,
    status: gtk::Label,
    controls: gtk::Box,
    menu: gtk::MenuButton,
    ai: gtk::Button,
    fullscreen: gtk::Button,
}

impl Pilot {
    fn measure(self: &Rc<Self>, mode: String, watch: bool) {
        let mut st = self.state.borrow_mut();
        if watch && st.busy {
            return;
        }
        st.busy = true;
        st.epoch += 1;
        let epoch = st.epoch;
        let mut h = self.hosts.clone();
        if watch && st.failures < 1 {
            h.retain(|n, _| n == &st.current)
        } else if self.hosts.contains_key(&mode) {
            h.retain(|n, _| n == &mode)
        }
        drop(st);
        if !watch {
            self.controls.set_sensitive(false);
            self.menu.set_sensitive(false);
            self.status.set_text("Comprobando GL-KVM…");
        }
        let this = self.clone();
        glib::spawn_future_local(async move {
            let requested = mode.clone();
            let result = gtk::gio::spawn_blocking(move || {
                if !watch {
                    service(&requested)
                }
                scan(h, if watch { 1 } else { 3 })
            })
            .await
            .unwrap_or_default();
            if this.state.borrow().epoch == epoch {
                this.finish(mode, watch, result);
            }
        });
    }
    fn finish(&self, mode: String, watch: bool, result: Results) {
        self.menu.set_sensitive(true);
        self.controls.set_sensitive(true);
        let mut st = self.state.borrow_mut();
        st.busy = false;
        let mut text = summary(&result);
        if !watch {
            st.last = result.clone();
            self.ai.set_sensitive(true);
        }
        if let Some(n) = best(&result) {
            if !mode.is_empty() && (!watch || st.failures > 0) {
                text = format!("Ruta · {n}\n{text}");
                st.mode = mode.clone();
                st.current = n.into();
                if !watch && self.keep.is_active() && config::save(&self.dir, Some(&mode)).is_err()
                {
                    text.push_str(" · No se pudo guardar")
                }
                let web = st.web.get_or_insert_with(|| {
                    let web = view::create();
                    self.stack.add_named(&web, Some("console"));
                    web
                });
                self.stack.set_visible_child_name("console");
                if !watch && let Some(win) = self.win.upgrade() {
                    win.maximize();
                }
                self.fullscreen.set_visible(true);
                web.load_uri(&format!("https://{}/", self.hosts[n]));
                web.grab_focus();
            }
            st.failures = 0;
        } else if watch {
            st.failures = st.failures.saturating_add(1);
            text = "Sin respuesta · Reintentando…".into();
        }
        self.status.set_text(&text);
    }
    fn choose(self: &Rc<Self>, name: String) {
        self.menu.popdown();
        self.measure(name, false);
    }
}
fn setup(win: &gtk::ApplicationWindow, dir: PathBuf, hosts: Hosts) {
    let saved = config::recall(&dir, &hosts);
    let header = gtk::HeaderBar::new();
    header.set_decoration_layout(Some(":minimize,maximize,close"));
    win.set_titlebar(Some(&header));
    let menu = gtk::MenuButton::builder().label("Cambiar conexión").build();
    header.pack_start(&menu);
    let pop = gtk::Popover::new();
    menu.set_popover(Some(&pop));
    let options = gtk::Box::new(gtk::Orientation::Vertical, 4);
    pop.set_child(Some(&options));
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    win.set_child(Some(&outer));
    let stack = gtk::Stack::builder().vexpand(true).build();
    outer.append(&stack);
    let controls = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Center)
        .width_request(380)
        .build();
    stack.add_named(&controls, Some("home"));
    let title = gtk::Label::new(Some("¿Por qué VPN quieres conectarte?"));
    title.add_css_class("title-2");
    controls.append(&title);
    let keep = gtk::CheckButton::with_label("Recordar mi elección y conectar al iniciar");
    keep.set_active(saved.is_some());
    let status = gtk::Label::builder()
        .label("Selecciona una ruta o compara las disponibles")
        .wrap(true)
        .margin_top(8)
        .margin_bottom(8)
        .build();
    outer.append(&status);
    let fullscreen = gtk::Button::from_icon_name("view-fullscreen-symbolic");
    fullscreen.set_visible(false);
    fullscreen.set_tooltip_text(Some("Pantalla completa · F11 para salir"));
    header.pack_end(&fullscreen);
    let ai = gtk::Button::with_label("IA local");
    ai.set_sensitive(false);
    let p = Rc::new(Pilot {
        hosts,
        dir,
        state: Default::default(),
        win: win.downgrade(),
        stack,
        keep,
        status,
        controls,
        menu,
        ai,
        fullscreen,
    });
    for name in std::iter::once(AUTO).chain(p.hosts.keys().map(String::as_str)) {
        for parent in [&p.controls, &options] {
            let b = gtk::Button::with_label(name);
            parent.append(&b);
            if name == AUTO {
                b.add_css_class("suggested-action")
            }
            let weak = Rc::downgrade(&p);
            let n = name.to_owned();
            b.connect_clicked(move |_| {
                if let Some(p) = weak.upgrade() {
                    p.choose(n.clone())
                }
            });
        }
    }
    p.controls.append(&p.keep);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_homogeneous(true);
    let check = gtk::Button::with_label("Solo medir");
    row.append(&check);
    row.append(&p.ai);
    p.controls.append(&row);
    let weak = Rc::downgrade(&p);
    check.connect_clicked(move |_| {
        if let Some(p) = weak.upgrade() {
            p.measure(String::new(), false)
        }
    });
    let weak = Rc::downgrade(&p);
    p.keep.connect_toggled(move |k| {
        if let Some(p) = weak.upgrade()
            && !k.is_active()
            && config::save(&p.dir, None).is_err()
        {
            p.status.set_text("No se pudo borrar la elección")
        }
    });
    for (label, forget) in [("Volver al inicio", false), ("Olvidar elección", true)] {
        let b = gtk::Button::with_label(label);
        options.append(&b);
        let weak = Rc::downgrade(&p);
        b.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.menu.popdown();
                if forget {
                    p.keep.set_active(false)
                }
                let mut st = p.state.borrow_mut();
                if let Some(web) = st.web.take() {
                    p.stack.remove(&web)
                }
                st.epoch += 1;
                st.busy = false;
                st.mode.clear();
                st.current.clear();
                st.failures = 0;
                p.stack.set_visible_child_name("home");
                p.fullscreen.set_visible(false);
                p.status.set_text("Selecciona una ruta");
            }
        });
    }
    let weak = Rc::downgrade(&p);
    p.ai.connect_clicked(move |_| {
        if let Some(p) = weak.upgrade() {
            let r = p.state.borrow().last.clone();
            p.controls.set_sensitive(false);
            p.menu.set_sensitive(false);
            p.status.set_text("Consultando Ollama…");
            glib::spawn_future_local(async move {
                let names = r.keys().cloned().collect::<Vec<_>>().join(" · ");
                let answer = gtk::gio::spawn_blocking(move || explain(r))
                    .await
                    .unwrap_or_default();
                p.status.set_text(&format!("{names}\n{answer}"));
                p.controls.set_sensitive(true);
                p.menu.set_sensitive(true);
            });
        }
    });
    // Follow the compositor, including fullscreen changes requested by WebKit.
    let status = p.status.clone();
    win.connect_fullscreened_notify(move |window| {
        let visible = !window.is_fullscreen();
        header.set_visible(visible);
        status.set_visible(visible);
    });
    let action = gtk::gio::SimpleAction::new("fullscreen", None);
    win.add_action(&action);
    let weak = Rc::downgrade(&p);
    action.connect_activate(move |_, _| {
        if let Some(p) = weak.upgrade()
            && let Some(w) = p.win.upgrade()
        {
            if w.is_fullscreen() {
                w.unfullscreen();
            } else if p.stack.visible_child_name().as_deref() == Some("console") {
                w.fullscreen();
                if let Some(child) = p.stack.visible_child() {
                    child.grab_focus();
                }
            }
        }
    });
    p.fullscreen.set_action_name(Some("win.fullscreen"));
    // Reserve F11 locally even when the KVM web page captures keyboard input.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::F11 {
            action.activate(None);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    win.add_controller(keys);
    if let Some(n) = saved {
        p.choose(n)
    }
    glib::timeout_add_seconds_local(10, move || {
        if p.win.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        let mode = p.state.borrow().mode.clone();
        if !mode.is_empty() {
            p.measure(mode, true)
        }
        glib::ControlFlow::Continue
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a graphical desktop"]
    fn selector_and_menu() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("io.github.ramongranda.KvmPilot.Test")
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        let win = gtk::ApplicationWindow::builder().application(&app).build();
        let dir = std::env::temp_dir().join(format!("kvm-selector-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let hosts = Hosts::from([("Test".to_owned(), "192.0.2.1".parse().unwrap())]);
        setup(&win, dir.clone(), hosts);
        win.present();
        let header = win.titlebar().unwrap();
        fn find(w: &gtk::Widget, label: &str) -> Option<gtk::Button> {
            if let Some(b) = w.downcast_ref::<gtk::Button>()
                && b.label().as_deref() == Some(label)
            {
                return Some(b.clone());
            }
            let mut child = w.first_child();
            while let Some(c) = child {
                if let Some(b) = find(&c, label) {
                    return Some(b);
                }
                child = c.next_sibling();
            }
            None
        }
        let home = win.child().unwrap();
        assert!(find(&home, AUTO).is_some());
        assert!(find(&home, "Test").is_some());
        find(&header, "Olvidar elección").unwrap().emit_clicked();
        let bar = header.downcast_ref::<gtk::HeaderBar>().unwrap();
        assert_eq!(
            bar.decoration_layout().as_deref(),
            Some(":minimize,maximize,close")
        );
        fn wait_for(condition: impl Fn() -> bool) {
            let start = std::time::Instant::now();
            let context = glib::MainContext::default();
            while !condition() && start.elapsed().as_secs() < 4 {
                context.iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(condition());
        }
        let status = home.last_child().unwrap();
        let stack = home
            .first_child()
            .unwrap()
            .downcast::<gtk::Stack>()
            .unwrap();
        let web = view::create();
        stack.add_named(&web, Some("console"));
        stack.set_visible_child_name("console");
        win.maximize();
        wait_for(|| win.is_maximized());
        gtk::prelude::WidgetExt::activate_action(&win, "win.fullscreen", None).unwrap();
        wait_for(|| {
            win.is_fullscreen()
                && !header.is_visible()
                && !status.is_visible()
                && web.height() == win.height()
                && web.width() == win.width()
                && web.width() > 0
        });
        gtk::prelude::WidgetExt::activate_action(&win, "win.fullscreen", None).unwrap();
        wait_for(|| !win.is_fullscreen() && header.is_visible() && status.is_visible());
        win.unmaximize();
        wait_for(|| !win.is_maximized());
        win.close();
        std::fs::remove_dir(dir).unwrap();
    }
}
