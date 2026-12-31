use crate::Pilot;
use adw::{glib, gtk, prelude::*};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use webkit6::{WebView, prelude::*};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub seconds: u32,
    pub minutes: u32,
    pub sweep: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            seconds: 30,
            minutes: 30,
            sweep: false,
        }
    }
}
impl Settings {
    pub fn valid(self) -> bool {
        (5..=300).contains(&self.seconds)
            && (1..=480).contains(&self.minutes)
            && self.seconds < self.minutes * 60
    }
    pub fn description(self) -> String {
        let mode = if self.sweep { "Recorrido" } else { "Mínimo" };
        format!("{mode} · cada {} s · {} min", self.seconds, self.minutes)
    }
}
const WORLD: &str = "io.github.ramongranda.KvmPilot.Motion";
pub fn register(web: &WebView) {
    // Retain the isolated world between polls for the lifetime of this document.
    if let Some(manager) = web.user_content_manager() {
        manager.add_script(&webkit6::UserScript::for_world(
            "globalThis.pilotMotion = null;",
            webkit6::UserContentInjectedFrames::TopFrame,
            webkit6::UserScriptInjectionTime::Start,
            WORLD,
            &[],
            &[],
        ));
    }
}
fn millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub struct Motion {
    pub menu: gtk::MenuButton,
    interval: gtk::SpinButton,
    duration: gtk::SpinButton,
    mode: gtk::DropDown,
    toggle: gtk::Button,
    feedback: gtk::Label,
    running: Cell<bool>,
    generation: Cell<u64>,
    fields: gtk::Grid,
    view: glib::WeakRef<WebView>,
}
pub(crate) enum Indicator {
    Idle,
    Starting,
    Running,
    Paused,
}

impl Motion {
    pub(crate) fn indicate(&self, state: Indicator) {
        let (icon, description) = match state {
            Indicator::Idle => (
                "input-mouse-symbolic",
                "Movimiento automático del ratón remoto",
            ),
            Indicator::Starting => (
                "content-loading-symbolic",
                "Iniciando movimiento del ratón…",
            ),
            Indicator::Running => (
                "input-mouse-symbolic",
                "Ratón activo · Ctrl + Mayús + M para detener",
            ),
            Indicator::Paused => (
                "media-playback-pause-symbolic",
                "Ratón en pausa · Ctrl + Mayús + M para detener",
            ),
        };
        if self.menu.tooltip_text().as_deref() == Some(description) {
            return;
        }
        self.menu.set_icon_name(icon);
        self.menu.set_tooltip_text(Some(description));
        self.menu
            .update_property(&[gtk::accessible::Property::Label(description)]);
        if matches!(state, Indicator::Idle) {
            self.menu.remove_css_class("motion-on");
        } else {
            self.menu.add_css_class("motion-on");
        }
    }

    pub fn new() -> Self {
        let menu = gtk::MenuButton::builder().visible(false).build();
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_start(12)
            .margin_end(12)
            .margin_top(12)
            .margin_bottom(12)
            .build();
        let pop = gtk::Popover::builder().child(&body).build();
        menu.set_popover(Some(&pop));
        let title = gtk::Label::builder()
            .label("Movimiento automático")
            .xalign(0.)
            .css_classes(["heading"])
            .build();
        body.append(&title);
        let fields = gtk::Grid::builder()
            .column_spacing(12)
            .row_spacing(10)
            .build();
        let mode = gtk::DropDown::from_strings(&["Mínimo", "Recorrido"]);
        let interval = gtk::SpinButton::with_range(5., 300., 1.);
        let duration = gtk::SpinButton::with_range(1., 480., 1.);
        crate::preferences::field(&fields, 0, "Modo", &mode);
        crate::preferences::field(&fields, 1, "Intervalo (s)", &interval);
        crate::preferences::field(&fields, 2, "Duración (min)", &duration);
        body.append(&fields);
        let feedback = gtk::Label::builder()
            .wrap(true)
            .max_width_chars(32)
            .xalign(0.)
            .build();
        body.append(&feedback);
        let toggle = gtk::Button::with_label("Guardar e iniciar");
        toggle.add_css_class("suggested-action");
        body.append(&toggle);
        let motion = Self {
            menu,
            fields,
            view: glib::WeakRef::new(),
            mode,
            interval,
            duration,
            feedback,
            toggle,
            running: Cell::new(false),
            generation: Cell::new(0),
        };
        motion.indicate(Indicator::Idle);
        motion
    }
    pub fn bind(&self, p: &Rc<Pilot>) {
        let weak = Rc::downgrade(p);
        self.toggle.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                if p.motion.running.get() {
                    p.motion.stop("Movimiento detenido.");
                } else {
                    p.motion.start(&p)
                }
            }
        });
    }
    pub fn prepare(&self, settings: Settings) {
        self.stop("Solo en modo absoluto. La entrada manual pausa el movimiento. Ctrl + Mayús + M para detener.");
        self.interval.set_value(settings.seconds as f64);
        self.duration.set_value(settings.minutes as f64);
        self.mode.set_selected(settings.sweep as u32);
        self.menu.set_visible(true);
    }
    pub fn stop(&self, text: &str) {
        self.generation.set(self.generation.get().wrapping_add(1));
        if let Some(web) = self.view.upgrade() {
            web.evaluate_javascript(
                "globalThis.pilotMotion?.listeners.abort();delete globalThis.pilotMotion",
                Some(WORLD),
                None,
                None::<&gtk::gio::Cancellable>,
                |_| {},
            );
            self.view.set(None);
        }
        self.running.set(false);
        self.indicate(Indicator::Idle);
        self.fields.set_sensitive(true);
        self.toggle.set_label("Guardar e iniciar");
        self.toggle.remove_css_class("destructive-action");
        self.toggle.add_css_class("suggested-action");
        self.feedback.set_text(text);
    }
    pub fn active(&self) -> bool {
        self.running.get()
    }
    fn start(&self, p: &Rc<Pilot>) {
        let settings = Settings {
            seconds: self.interval.value_as_int() as u32,
            minutes: self.duration.value_as_int() as u32,
            sweep: self.mode.selected() == 1,
        };
        if !settings.valid() {
            self.feedback
                .set_text("El intervalo debe ser menor que la duración.");
            return;
        }
        let mut profile = p.profile();
        let state = p.state.borrow();
        let Some(web) = state.web.clone() else { return };
        let Some(ip) = profile.hosts.get(&state.current) else {
            return;
        };
        let origin = format!("https://{ip}");
        if state.busy || state.failures > 0 || web.is_loading() {
            self.feedback.set_text("Espera a que termine la conexión.");
            return;
        }
        drop(state);
        if profile.motion != settings {
            profile.motion = settings;
            if let Err(e) = p.profiles.borrow_mut().store(&p.dir, profile, false) {
                self.feedback.set_text(&e);
                return;
            }
        }
        self.view.set(Some(&web));
        self.running.set(true);
        self.fields.set_sensitive(false);
        self.indicate(Indicator::Starting);
        self.toggle.set_label("Detener");
        self.toggle.remove_css_class("suggested-action");
        self.toggle.add_css_class("destructive-action");
        let run = self.generation.get();
        let weak = Rc::downgrade(p);
        let until = millis() + u64::from(settings.minutes) * 60_000;
        glib::spawn_future_local(async move {
            let mut first = true;
            loop {
                let Some(p) = weak.upgrade() else { break };
                let m = &p.motion;
                if m.generation.get() != run || web.root().is_none() {
                    break;
                }
                if millis() >= until {
                    m.stop("Tiempo finalizado.");
                    break;
                }
                let options = serde_json::json!({"origin":origin,"run":run,"start":first,"until":until,"interval":settings.seconds*1000,"sweep":settings.sweep});
                let result = poll(&web, options).await;
                if m.generation.get() != run {
                    break;
                }
                match result.as_str() {
                    "active" | "sent" | "pause" => {
                        let (label, state) = if result == "pause" {
                            ("En pausa", Indicator::Paused)
                        } else {
                            ("Ratón activo", Indicator::Running)
                        };
                        m.indicate(state);
                        m.feedback.set_text(&format!(
                            "{label} · quedan {} min.\nCtrl + Mayús + M para detener.",
                            until.saturating_sub(millis()).div_ceil(60_000)
                        ));
                    }
                    _ => {
                        m.stop("No hay una consola compatible. Inicia sesión y comprueba el modo absoluto.");
                        break;
                    }
                }
                first = false;
                drop(p);
                glib::timeout_future(Duration::from_secs(1)).await;
            }
        });
    }
}
async fn poll(web: &WebView, options: serde_json::Value) -> String {
    let code = format!("({})({options})", include_str!("motion.js"));
    web.evaluate_javascript_future(&code, Some(WORLD), None)
        .await
        .map(|v| v.to_string())
        .unwrap_or_default()
}

#[cfg(test)]
pub async fn exercise(web: &WebView) {
    let eval = async |code: &str| {
        web.evaluate_javascript_future(code, None, None)
            .await
            .unwrap()
            .to_string()
    };
    let mut options = serde_json::json!({"origin":"https://192.0.2.1","run":1,"start":true,"until":millis()+30000,"interval":60,"sweep":false});
    assert_eq!(poll(web, options.clone()).await, "active");
    options["start"] = false.into();
    glib::timeout_future(Duration::from_millis(100)).await;
    assert_eq!(poll(web, options.clone()).await, "sent");
    glib::timeout_future(Duration::from_millis(100)).await;
    assert_eq!(poll(web, options.clone()).await, "sent");
    assert_eq!(
        eval("events.length===2 && Math.abs(events[0]-events[1])===2 && !clicks").await,
        "true"
    );
    options["sweep"] = true.into();
    glib::timeout_future(Duration::from_millis(100)).await;
    assert_eq!(poll(web, options.clone()).await, "sent");
    glib::timeout_future(Duration::from_millis(100)).await;
    assert_eq!(poll(web, options.clone()).await, "sent");
    assert_eq!(
        eval("Math.abs(events[2]-events[3])>30 && !clicks").await,
        "true"
    );
    options["until"] = 0.into();
    assert_eq!(poll(web, options.clone()).await, "stop");
    options["until"] = (millis() + 30000).into();
    options["origin"] = "https://192.0.2.2".into();
    assert_eq!(poll(web, options.clone()).await, "stop");
    options["origin"] = "https://192.0.2.1".into();
    eval("document.getElementById('stream-box').remove();true").await;
    assert_eq!(poll(web, options).await, "missing");
    assert_eq!(eval("events.length===4 && clicks===0").await, "true");
}
