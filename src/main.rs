include!(concat!(env!("OUT_DIR"), "/messages.rs"));
mod access;
mod config;
mod dashboard;
mod help;
mod i18n;
mod motion;
mod preferences;
mod routes;
mod vault;
mod view;

use adw::{glib, gtk, prelude::*};
use routes::{AUTO, Results, best, scan, summary};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    process::Command,
    rc::Rc,
};
use webkit6::prelude::*;

const APP_ID: &str = "io.github.ramongranda.KvmPilot";

fn main() {
    let dir = PathBuf::from(std::env::var_os("HOME").unwrap()).join(".config/kvm-pilot");
    i18n::initialize(&dir);
    if std::env::args().nth(1).as_deref() == Some("--check") {
        let h = config::Profiles::read(&dir).unwrap_or_else(|e| {
            eprintln!("{e}");
            std::process::exit(2)
        });
        let r = scan(h.active().hosts.clone(), 3);
        println!("{}", summary(&r));
        std::process::exit(if best(&r).is_some() { 0 } else { 1 });
    }
    let start = std::time::Instant::now();
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_startup(|_| gtk::Window::set_default_icon_name(APP_ID));
    app.connect_activate(move |app| {
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        let win = gtk::ApplicationWindow::builder()
            .application(app)
            .icon_name(APP_ID)
            .title("KVM Pilot")
            .default_width(640)
            .default_height(560)
            .build();
        if std::env::var_os("KVM_PILOT_TIMING").is_some() {
            win.connect_map(move |_| eprintln!("map {:?}", start.elapsed()));
        }
        match config::Profiles::read(&dir) {
            Ok(h) => {
                let pilot = setup(&win, dir.clone(), h);
                let profile = pilot.profile();
                pilot.measure(
                    if profile.start {
                        profile.mode
                    } else {
                        String::new()
                    },
                    false,
                );
            }
            Err(e) => dashboard::missing(&win, &e),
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
    let body = serde_json::json!({"model":"qwen2.5:3b","stream":false,"prompt":tr!(prompt, metrics=metrics)});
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
        .unwrap_or_else(|| tr!(ai_unavailable).into())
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
    profiles: Rc<RefCell<config::Profiles>>,
    sidebar: adw::OverlaySplitView,
    profile_list: gtk::Box,
    dir: PathBuf,
    state: RefCell<State>,
    win: glib::WeakRef<gtk::ApplicationWindow>,
    stack: gtk::Stack,
    keep: gtk::CheckButton,
    status: gtk::Label,
    dashboard: dashboard::Dashboard,
    menu: gtk::ToggleButton,
    ai: gtk::Button,
    motion: motion::Motion,
    fullscreen: gtk::Button,
    video_fullscreen: Cell<bool>,
}

fn panel_button(text: &str, icon: &str) -> gtk::Button {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let image = gtk::Image::from_icon_name(icon);
    image.add_css_class("dim-label");
    row.append(&image);
    let label = gtk::Label::builder()
        .label(text)
        .xalign(0.)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    row.append(&label);
    let button = gtk::Button::builder().child(&row).build();
    button.add_css_class("flat");
    button.update_property(&[gtk::accessible::Property::Label(text)]);
    button
}

impl Pilot {
    fn profile(&self) -> config::Profile {
        self.profiles.borrow().active().clone()
    }
    fn profile_menu(self: &Rc<Self>) {
        while let Some(w) = self.profile_list.first_child() {
            self.profile_list.remove(&w);
        }
        let book = self.profiles.borrow();
        for (i, item) in book.items.iter().enumerate() {
            let b = panel_button(
                &item.name,
                if i == book.selected {
                    "object-select-symbolic"
                } else {
                    "avatar-default-symbolic"
                },
            );
            if i == book.selected {
                b.add_css_class("accent");
            }
            self.profile_list.append(&b);
            let weak = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(p) = weak.upgrade() {
                    p.sidebar.set_show_sidebar(false);
                    let result = p.profiles.borrow_mut().switch(&p.dir, i);
                    match result {
                        Ok(()) => p.apply_profile(),
                        Err(e) => p.status.set_text(&e),
                    }
                }
            });
        }
        self.profile_list
            .append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        for (label, new) in [(tr!(edit_menu), false), (tr!(new_menu), true)] {
            let b = panel_button(
                label,
                if new {
                    "list-add-symbolic"
                } else {
                    "document-edit-symbolic"
                },
            );
            self.profile_list.append(&b);
            let weak = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(p) = weak.upgrade() {
                    p.sidebar.set_show_sidebar(false);
                    preferences::edit(&p, new);
                }
            });
        }
        let quick = panel_button(tr!(quick_menu), "dialog-password-symbolic");
        self.profile_list.append(&quick);
        let weak = Rc::downgrade(self);
        quick.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.sidebar.set_show_sidebar(false);
                access::dialog(&p);
            }
        });
        let certs = panel_button(tr!(certificates_menu), "security-high-symbolic");
        self.profile_list.append(&certs);
        let weak = Rc::downgrade(self);
        certs.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.sidebar.set_show_sidebar(false);
                preferences::certificates(&p);
            }
        });
        let history = panel_button(tr!(history_menu), "document-open-recent-symbolic");
        self.profile_list.append(&history);
        let weak = Rc::downgrade(self);
        history.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.sidebar.set_show_sidebar(false);
                preferences::history(&p)
            }
        });
    }
    fn update_footer(&self) {
        let native = self.win.upgrade().is_some_and(|w| w.is_fullscreen());
        self.status
            .set_visible(!native && !self.video_fullscreen.get());
    }

    fn add_console(self: &Rc<Self>, web: &webkit6::WebView) {
        self.stack.add_named(web, Some("console"));
        self.video_fullscreen.set(false);
        self.update_footer();
        // Handle HTML fullscreen locally so WebKit never toggles the GTK window.
        let weak = Rc::downgrade(self);
        let set_video = move |web: &webkit6::WebView, expanded: bool| {
            if let Some(p) = weak.upgrade()
                && web.parent().as_ref() == Some(p.stack.upcast_ref())
            {
                p.video_fullscreen.set(expanded);
                p.update_footer();
            }
            true
        };
        let enter = set_video.clone();
        web.connect_enter_fullscreen(move |web| enter(web, true));
        let leave = set_video.clone();
        web.connect_leave_fullscreen(move |web| leave(web, false));
        web.connect_load_changed(move |web, event| {
            if event == webkit6::LoadEvent::Committed {
                set_video(web, false);
            }
        });
    }

    fn home(&self) {
        self.video_fullscreen.set(false);
        self.update_footer();
        self.motion.stop(tr!(closed));
        self.motion.menu.set_visible(false);
        let mut st = self.state.borrow_mut();
        if let Some(web) = st.web.take() {
            self.stack.remove(&web)
        }
        st.epoch += 1;
        st.busy = false;
        st.mode.clear();
        st.current.clear();
        st.failures = 0;
        self.stack.set_visible_child_name("home");
        self.fullscreen.set_visible(false);
        if let Some(w) = self.win.upgrade() {
            w.unfullscreen();
            w.unmaximize();
        }
    }
    fn apply_profile(self: &Rc<Self>) {
        self.home();
        let profile = self.profile();
        self.keep.set_active(profile.start);
        self.dashboard.update(&profile);
        self.dashboard.results(&Results::new());
        preferences::theme(profile.theme);
        self.profile_menu();
        self.measure(String::new(), false);
    }
    fn remember(&self, mode: Option<&str>) -> Result<(), String> {
        let mut profile = self.profile();
        let enabled = self.keep.is_active();
        if let Some(mode) = mode {
            profile.mode = mode.into()
        }
        profile.start = enabled;
        self.profiles
            .borrow_mut()
            .store(&self.dir, profile.clone(), false)?;
        self.dashboard.update(&profile);
        Ok(())
    }

    fn measure(self: &Rc<Self>, mode: String, watch: bool) {
        self.measure_route(mode, watch, None)
    }

    fn measure_route(self: &Rc<Self>, mode: String, watch: bool, reconnect: Option<String>) {
        let mut st = self.state.borrow_mut();
        if watch && st.busy {
            return;
        }
        st.busy = true;
        st.epoch += 1;
        let epoch = st.epoch;
        let mut h = self.profile().hosts;
        if let Some(route) = &reconnect {
            h.retain(|n, _| n == route)
        } else if watch && st.failures < 1 {
            h.retain(|n, _| n == &st.current)
        } else if h.contains_key(&mode) {
            h.retain(|n, _| n == &mode)
        }
        drop(st);
        if !watch {
            if !mode.is_empty() {
                self.motion.stop(tr!(motion_route));
                self.motion.menu.set_sensitive(false);
            }
            self.dashboard.busy(true);
            self.menu.set_sensitive(false);
            self.sidebar.set_enable_show_gesture(false);
            self.status.set_text(tr!(checking));
        }
        let this = self.clone();
        glib::spawn_future_local(async move {
            let requested = reconnect.unwrap_or_else(|| mode.clone());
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
    fn finish(self: &Rc<Self>, mode: String, watch: bool, result: Results) {
        self.motion.menu.set_sensitive(true);
        self.menu.set_sensitive(true);
        self.sidebar
            .set_enable_show_gesture(self.win.upgrade().is_some_and(|w| !w.is_fullscreen()));
        self.dashboard.busy(false);
        let mut st = self.state.borrow_mut();
        st.busy = false;
        let mut text = summary(&result);
        if !watch {
            self.dashboard.results(&result);
            if mode.is_empty() {
                text = match best(&result) {
                    Some(n) => tr!(
                        available,
                        result.values().filter(|v| !v.is_empty()).count(),
                        self.profile().hosts.len(),
                        n = n
                    ),
                    None => tr!(unreachable).into(),
                };
            } else if best(&result).is_none() {
                text = tr!(failed).into();
            }
            st.last = result.clone();
            self.ai.set_sensitive(true);
        }
        let resume = if mode == AUTO && !watch && st.web.is_none() {
            access::resume_route(&self.profiles.borrow(), &self.dir, &result)
        } else {
            None
        };
        if let Some(n) = resume.or_else(|| best(&result)) {
            if !mode.is_empty() && (!watch || st.failures > 0) {
                text = tr!(
                    connection_status,
                    routes::median(&result[n]) as f64 / 1000.,
                    n = n
                );
                st.mode = mode.clone();
                if st.current != n
                    && let Some(old) = st.web.take()
                {
                    self.stack.remove(&old);
                }
                st.current = n.into();
                if !watch && self.remember(Some(&mode)).is_err() {
                    text.push_str(tr!(save_failed))
                }
                let profile = self.profile();
                let web = st.web.get_or_insert_with(|| {
                    let web =
                        view::create(self.profiles.clone(), self.dir.clone(), profile.hosts[n]);
                    self.add_console(&web);
                    web
                });
                self.stack.set_visible_child_name("console");
                if !watch && let Some(win) = self.win.upgrade() {
                    match profile.window {
                        2 => win.fullscreen(),
                        1 => win.maximize(),
                        _ => {
                            win.unfullscreen();
                            win.unmaximize();
                        }
                    }
                    web.set_zoom_level(profile.zoom as f64 / 100.);
                }
                self.motion.prepare(profile.motion);
                self.fullscreen.set_visible(true);
                web.load_uri(&format!("https://{}/", profile.hosts[n]));
                web.grab_focus();
            }
            st.failures = 0;
        } else if watch {
            self.motion.stop(tr!(lost));
            st.failures = st.failures.saturating_add(1);
            text = tr!(retrying).into();
        }
        self.status.set_text(&text);
    }
    fn choose(self: &Rc<Self>, name: String) {
        self.sidebar.set_show_sidebar(false);
        self.measure(name, false);
    }
}
fn setup(win: &gtk::ApplicationWindow, dir: PathBuf, profiles: config::Profiles) -> Rc<Pilot> {
    dashboard::style(win);
    let profile = profiles.active().clone();
    preferences::theme(profile.theme);
    let hosts = &profile.hosts;
    let saved = profile.start.then(|| profile.mode.clone());
    let header = gtk::HeaderBar::new();
    let brand = gtk::Box::new(gtk::Orientation::Horizontal, 7);
    let mark = gtk::Image::from_icon_name(APP_ID);
    mark.set_pixel_size(22);
    brand.append(&mark);
    let title = gtk::Label::new(Some("KVM Pilot"));
    title.add_css_class("heading");
    brand.append(&title);
    header.set_title_widget(Some(&brand));
    header.set_decoration_layout(Some(":minimize,maximize,close"));
    win.set_titlebar(Some(&header));
    let menu = gtk::ToggleButton::builder()
        .icon_name("sidebar-show-symbolic")
        .tooltip_text(tr!(sidebar))
        .build();
    menu.update_property(&[gtk::accessible::Property::Label(tr!(sidebar))]);
    header.pack_start(&menu);
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 3);
    panel.add_css_class("pilot-panel");
    let options = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let profile_list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    for (title, list) in [(tr!(connections), &options), (tr!(profiles), &profile_list)] {
        let heading = gtk::Label::builder().label(title).xalign(0.).build();
        heading.add_css_class("heading");
        panel.append(&heading);
        panel.append(list);
    }
    let scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .child(&panel)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let drawer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    drawer.append(&scroll);
    drawer.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let sidebar = adw::OverlaySplitView::builder()
        .collapsed(true)
        .show_sidebar(false)
        .sidebar(&drawer)
        .content(&outer)
        .min_sidebar_width(250.)
        .max_sidebar_width(320.)
        .build();
    let footer = help::footer(win, &sidebar);
    footer.append(&i18n::button(win, &dir, &sidebar));
    drawer.append(&footer);
    menu.bind_property("active", &sidebar, "show-sidebar")
        .bidirectional()
        .sync_create()
        .build();
    win.set_child(Some(&sidebar));
    let stack = gtk::Stack::builder().vexpand(true).build();
    let viewer = gtk::Overlay::builder().child(&stack).vexpand(true).build();
    outer.append(&viewer);
    let restore = gtk::Button::builder()
        .icon_name("view-restore-symbolic")
        .tooltip_text(tr!(restore))
        .action_name("win.fullscreen")
        .halign(gtk::Align::Start)
        .margin_start(12)
        .valign(gtk::Align::Start)
        .margin_top(8)
        .visible(false)
        .css_classes(["restore"])
        .build();
    restore.update_property(&[gtk::accessible::Property::Label(tr!(exit_fullscreen))]);
    viewer.add_overlay(&restore);

    // Observe movement before WebKit handles it, without intercepting remote input.
    let edge = gtk::EventControllerMotion::new();
    edge.set_propagation_phase(gtk::PropagationPhase::Capture);
    let window = win.downgrade();
    let button = restore.clone();
    let on_move = move |_: &gtk::EventControllerMotion, _: f64, y: f64| {
        if window.upgrade().is_some_and(|w| w.is_fullscreen()) {
            // Keep the path from the edge to the button open while aiming.
            button.set_visible(y <= 5.0 || (button.is_visible() && y <= 64.0));
        }
    };
    edge.connect_enter(on_move.clone());
    edge.connect_motion(on_move);
    let button = restore.clone();
    edge.connect_leave(move |_| button.set_visible(false));
    viewer.add_controller(edge);
    let keep = gtk::CheckButton::with_label(tr!(startup));
    keep.set_tooltip_text(Some(tr!(startup_hint)));
    keep.set_active(saved.is_some());
    let status = gtk::Label::builder()
        .label(tr!(select_compare))
        .wrap(true)
        .css_classes(["foot"])
        .max_width_chars(65)
        .build();
    outer.append(&status);
    let fullscreen = gtk::Button::from_icon_name("view-fullscreen-symbolic");
    fullscreen.set_visible(false);
    fullscreen.set_tooltip_text(Some(tr!(fullscreen_hint)));
    header.pack_end(&fullscreen);
    let motion = motion::Motion::new();
    header.pack_end(&motion.menu);
    header.pack_end(&motion.clock);
    let ai = gtk::Button::with_label(tr!(ai));
    let dashboard = dashboard::Dashboard::new(hosts, &keep, &ai, &stack);
    ai.set_sensitive(false);
    let p = Rc::new(Pilot {
        profiles: Rc::new(RefCell::new(profiles)),
        sidebar,
        profile_list,
        dir,
        state: Default::default(),
        win: win.downgrade(),
        stack,
        keep,
        status,
        dashboard,
        menu,
        ai,
        motion,
        fullscreen,
        video_fullscreen: Cell::new(false),
    });
    p.motion.bind(&p);
    p.profile_menu();
    p.dashboard.update(&profile);
    for name in std::iter::once(AUTO).chain(hosts.keys().map(String::as_str)) {
        let item = panel_button(
            i18n::route(name),
            if name == AUTO {
                "network-transmit-receive-symbolic"
            } else {
                "network-vpn-symbolic"
            },
        );
        options.append(&item);
        for b in [p.dashboard.button(name), item] {
            let weak = Rc::downgrade(&p);
            let n = name.to_owned();
            b.connect_clicked(move |_| {
                if let Some(p) = weak.upgrade() {
                    p.choose(n.clone())
                }
            });
        }
    }
    options.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let check = &p.dashboard.check;
    let weak = Rc::downgrade(&p);
    check.connect_clicked(move |_| {
        if let Some(p) = weak.upgrade() {
            p.measure(String::new(), false)
        }
    });
    let weak = Rc::downgrade(&p);
    p.keep.connect_toggled(move |k| {
        if let Some(p) = weak.upgrade()
            && k.is_active() != p.profile().start
            && p.remember(None).is_err()
        {
            k.set_active(p.profile().start);
            p.status.set_text(tr!(preference_error))
        }
    });
    for (label, forget) in [(tr!(home), false), (tr!(forget_choice), true)] {
        let b = panel_button(
            label,
            if forget {
                "edit-clear-symbolic"
            } else {
                "go-home-symbolic"
            },
        );
        options.append(&b);
        let weak = Rc::downgrade(&p);
        b.connect_clicked(move |_| {
            if let Some(p) = weak.upgrade() {
                p.sidebar.set_show_sidebar(false);
                if forget {
                    p.keep.set_active(false)
                }
                p.home();
                if forget && let Err(e) = p.remember(Some(AUTO)) {
                    p.status.set_text(&e);
                    return;
                }
                p.status.set_text(tr!(select_route));
            }
        });
    }
    let weak = Rc::downgrade(&p);
    p.ai.connect_clicked(move |_| {
        if let Some(p) = weak.upgrade() {
            let r = p.state.borrow().last.clone();
            p.dashboard.busy(true);
            p.menu.set_sensitive(false);
            p.sidebar.set_enable_show_gesture(false);
            p.status.set_text(tr!(asking));
            glib::spawn_future_local(async move {
                let names = r.keys().cloned().collect::<Vec<_>>().join(" · ");
                let answer = gtk::gio::spawn_blocking(move || explain(r))
                    .await
                    .unwrap_or_default();
                p.status.set_text(&format!("{names}\n{answer}"));
                p.dashboard.busy(false);
                p.menu.set_sensitive(true);
                p.sidebar
                    .set_enable_show_gesture(p.win.upgrade().is_some_and(|w| !w.is_fullscreen()));
            });
        }
    });
    // Only the native window controls the Pilot overlay.
    let weak = Rc::downgrade(&p);
    win.connect_fullscreened_notify(move |window| {
        restore.set_visible(false);
        if window.is_fullscreen()
            && let Some(p) = weak.upgrade()
        {
            p.sidebar.set_show_sidebar(false);
        }
        let visible = !window.is_fullscreen();
        if let Some(p) = weak.upgrade() {
            p.update_footer();
            p.sidebar
                .set_enable_show_gesture(visible && p.menu.is_sensitive());
        }
        header.set_visible(visible);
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
    let weak = Rc::downgrade(&p);
    keys.connect_key_pressed(move |_, key, _, modifiers| {
        if matches!(key, gtk::gdk::Key::M | gtk::gdk::Key::m)
            && modifiers
                .contains(gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::SHIFT_MASK)
            && let Some(p) = weak.upgrade()
            && p.motion.active()
        {
            p.motion.stop(tr!(stopped));
            return glib::Propagation::Stop;
        }
        if key == gtk::gdk::Key::F11 {
            action.activate(None);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    win.add_controller(keys);

    let controller = p.clone();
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
    controller
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a graphical desktop"]
    fn selector_and_menu() {
        i18n::test_language();
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("io.github.ramongranda.KvmPilot.Test")
            .build();
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        let win = gtk::ApplicationWindow::builder().application(&app).build();
        let dir = std::env::temp_dir().join(format!("kvm-selector-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let hosts = routes::Hosts::from([
            ("NetBird".to_owned(), "192.0.2.1".parse().unwrap()),
            ("Tailscale".to_owned(), "192.0.2.2".parse().unwrap()),
            ("ZeroTier".to_owned(), "192.0.2.3".parse().unwrap()),
        ]);
        win.set_title(Some("KVM Pilot"));
        win.set_default_size(640, 560);
        let pilot = setup(&win, dir.clone(), config::Profiles::from_hosts(&dir, hosts));
        win.present();
        let header = win.titlebar().unwrap();
        fn find(w: &gtk::Widget, label: &str) -> Option<gtk::Button> {
            if let Some(b) = w.downcast_ref::<gtk::Button>()
                && (b.label().as_deref() == Some(label)
                    || b.child()
                        .and_downcast::<gtk::Box>()
                        .and_then(|row| row.last_child())
                        .and_downcast::<gtk::Label>()
                        .is_some_and(|l| l.text() == label))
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
        let home = pilot.sidebar.content().unwrap();
        let panel = pilot.sidebar.sidebar().unwrap();
        pilot.menu.set_active(true);
        assert!(pilot.sidebar.shows_sidebar());
        assert!(find(&home, tr!(auto_connect)).is_some());
        assert!(find(&panel, "NetBird").is_some());
        for name in [tr!(home), tr!(forget_choice), "NetBird"] {
            assert!(find(&panel, name).unwrap().has_css_class("flat"));
        }
        find(&panel, tr!(forget_choice)).unwrap().emit_clicked();
        assert!(!pilot.menu.is_active());
        let bar = header.downcast_ref::<gtk::HeaderBar>().unwrap();
        assert_eq!(
            bar.decoration_layout().as_deref(),
            Some(":minimize,maximize,close")
        );
        #[track_caller]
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
        let stack = pilot.stack.clone();
        let viewer = stack.parent().unwrap();
        let restore = viewer.last_child().and_downcast::<gtk::Button>().unwrap();
        assert_eq!(
            restore.icon_name().as_deref(),
            Some("view-restore-symbolic")
        );
        assert!(restore.label().is_none());
        let edge = viewer
            .observe_controllers()
            .iter::<glib::Object>()
            .filter_map(|obj| obj.ok()?.downcast::<gtk::EventControllerMotion>().ok())
            .next()
            .unwrap();
        let hover = |y: f64| edge.emit_by_name::<()>("motion", &[&100.0f64, &y]);
        hover(0.);
        assert!(!restore.is_visible());
        let mut results = Results::from([
            ("NetBird".into(), vec![20000, 21000, 23000]),
            ("Tailscale".into(), vec![21000, 24800, 25000]),
            ("ZeroTier".into(), vec![21000, 23100, 25000]),
        ]);
        pilot.finish(String::new(), false, results.clone());
        assert!(pilot.ai.is_sensitive());
        let open_info = |label: &str| {
            pilot.menu.set_active(true);
            find(&panel, label).unwrap().emit_clicked();
            assert!(!pilot.sidebar.shows_sidebar());
            let dialog = gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|w| w.downcast::<gtk::Window>().ok())
                .find(|w| w.is_visible() && w.transient_for().as_ref() == Some(win.upcast_ref()))
                .unwrap();
            if label == "EN" || label == "ES" {
                assert_eq!(dialog.title().as_deref(), Some(tr!(language)));
            } else if label == tr!(about) {
                assert_eq!(
                    dialog.downcast_ref::<adw::AboutWindow>().unwrap().version(),
                    env!("CARGO_PKG_VERSION")
                );
            } else {
                assert_eq!(dialog.title().as_deref(), Some(tr!(help_title)));
            }
            dialog
        };
        if std::env::var_os("PILOT_CAPTURE").is_some() {
            std::fs::create_dir_all("target/design").unwrap();
            let capture = |win: &gtk::Window, name: &str| {
                let ctx = glib::MainContext::default();
                let start = std::time::Instant::now();
                while start.elapsed().as_millis() < 420 {
                    while ctx.iteration(false) {}
                    std::thread::sleep(std::time::Duration::from_millis(4));
                }
                let paint = gtk::WidgetPaintable::new(Some(win));
                let snap = gtk::Snapshot::new();
                paint.snapshot(&snap, win.width() as f64, win.height() as f64);
                let node = snap.to_node().unwrap();
                win.renderer()
                    .unwrap()
                    .render_texture(&node, None)
                    .save_to_png(format!("target/design/{name}.png"))
                    .unwrap();
                println!("{name}: {}x{}", win.width(), win.height());
            };
            let style = adw::StyleManager::default();
            style.set_color_scheme(adw::ColorScheme::ForceDark);
            win.set_focus_visible(true);
            assert!(pilot.dashboard.auto.grab_focus());
            assert!(pilot.dashboard.auto.is_focus());
            capture(win.upcast_ref(), "dark");
            pilot.motion.menu.set_visible(true);
            pilot.motion.indicate(motion::Indicator::Running);
            pilot.fullscreen.set_visible(true);
            pilot.motion.clock.set_text("1:29:59");
            pilot.motion.clock.set_visible(true);
            capture(win.upcast_ref(), "mouse-dark");
            pilot.motion.clock.set_visible(false);
            pilot.fullscreen.set_visible(false);
            pilot.motion.indicate(motion::Indicator::Idle);
            pilot.motion.menu.set_visible(false);
            pilot.menu.set_active(true);
            capture(win.upcast_ref(), "drawer-dark");
            pilot.menu.set_active(false);
            win.set_default_size(450, 520);
            style.set_color_scheme(adw::ColorScheme::ForceLight);
            results.insert("ZeroTier".into(), vec![]);
            pilot.finish(String::new(), false, results.clone());
            capture(win.upcast_ref(), "light");
            pilot.motion.menu.set_visible(true);
            pilot.motion.indicate(motion::Indicator::Running);
            pilot.fullscreen.set_visible(true);
            pilot.motion.clock.set_text("29:59");
            pilot.motion.clock.set_visible(true);
            capture(win.upcast_ref(), "mouse-light");
            pilot.motion.clock.set_visible(false);
            pilot.fullscreen.set_visible(false);
            pilot.motion.indicate(motion::Indicator::Idle);
            pilot.motion.menu.set_visible(false);
            pilot.menu.set_active(true);
            capture(win.upcast_ref(), "drawer-light");
            let language = open_info(if i18n::english() { "EN" } else { "ES" });
            capture(&language, "language");
            language.close();
            let info = open_info(tr!(help));
            capture(&info, "help");
            info.close();
            pilot.menu.set_active(false);
            pilot.dashboard.busy(true);
            pilot.status.set_text(tr!(checking));
            capture(win.upcast_ref(), "loading");
            for v in results.values_mut() {
                v.clear()
            }
            pilot.finish(String::new(), false, results);
            capture(win.upcast_ref(), "offline");
            let empty = gtk::ApplicationWindow::builder()
                .application(&app)
                .title("KVM Pilot")
                .default_width(450)
                .default_height(520)
                .build();
            dashboard::missing(&empty, tr!(no_routes));
            empty.present();
            capture(empty.upcast_ref(), "empty");
            empty.close();
            style.set_color_scheme(adw::ColorScheme::ForceDark);
            let info = open_info(tr!(about));
            capture(&info, "about");
            info.close();
            preferences::edit(&pilot, false);
            let edit = gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|w| w.downcast::<gtk::Window>().ok())
                .find(|w| w.title().as_deref() == Some(tr!(edit_profile)))
                .unwrap();
            capture(&edit, "editor");
            edit.close();
        }
        pilot.keep.set_active(true);
        assert!(config::Profiles::read(&dir).unwrap().active().start);
        let mut alt = pilot.profile();
        alt.name = "Oficina".into();
        alt.mode = "NetBird".into();
        alt.start = false;
        alt.zoom = 130;
        pilot.profiles.borrow_mut().store(&dir, alt, true).unwrap();
        pilot.profile_menu();
        assert!(find(&panel, "Oficina").is_some());
        assert_eq!(pilot.profile().zoom, 130);
        pilot.profiles.borrow_mut().switch(&dir, 0).unwrap();
        let start = pilot.profile().start;
        pilot.keep.set_active(start);
        wait_for(|| !pilot.state.borrow().busy);
        assert!(pilot.keep.is_active());
        assert!(pilot.profile().start);
        let web = view::create(
            pilot.profiles.clone(),
            dir.clone(),
            "192.0.2.1".parse().unwrap(),
        );
        pilot.add_console(&web);
        stack.set_visible_child_name("console");
        win.maximize();
        wait_for(|| win.is_maximized());
        web.load_html(
            "<title>ready</title><div id='video'>Video</div>",
            Some("https://192.0.2.1/"),
        );
        wait_for(|| web.title().as_deref() == Some("ready") && !web.is_loading());
        let run = |js: &str| {
            glib::MainContext::default()
                .block_on(web.evaluate_javascript_future(js, None, None))
                .unwrap()
        };
        for label in [tr!(help), tr!(about)] {
            open_info(label).close();
            assert_eq!(stack.visible_child().as_ref(), Some(web.upcast_ref()));
        }
        let expand = || {
            run(
                "document.getElementById('video').requestFullscreen().then(()=>document.title='expanded',e=>document.title='failed');void 0",
            );
            wait_for(|| matches!(web.title().as_deref(), Some("expanded" | "failed")));
            assert_eq!(web.title().as_deref(), Some("expanded"));
            assert!(run("!!document.fullscreenElement").to_boolean());
        };
        expand();
        assert!(!win.is_fullscreen() && header.is_visible());
        assert!(!status.is_visible());
        hover(0.);
        assert!(!restore.is_visible());
        pilot.menu.set_active(true);
        assert!(pilot.sidebar.shows_sidebar());
        gtk::prelude::WidgetExt::activate_action(&win, "win.fullscreen", None).unwrap();
        wait_for(|| {
            win.is_fullscreen()
                && !pilot.sidebar.shows_sidebar()
                && !header.is_visible()
                && !status.is_visible()
                && web.height() == win.height()
                && web.width() == win.width()
                && web.width() > 0
        });
        assert_eq!(restore.halign(), gtk::Align::Start);
        run("document.exitFullscreen().then(()=>document.title='restored');void 0");
        wait_for(|| web.title().as_deref() == Some("restored"));
        assert!(win.is_fullscreen());
        assert!(!status.is_visible());
        expand();
        hover(1.);
        assert!(restore.is_visible());
        wait_for(|| {
            hover(1.);
            restore.is_mapped() && restore.width() > 0
        });
        hover(30.);
        assert!(restore.is_visible());
        assert_eq!(web.height(), win.height());
        assert_eq!(web.width(), win.width());
        hover(120.);
        assert!(!restore.is_visible());
        hover(0.);
        restore.emit_clicked();
        wait_for(|| !win.is_fullscreen() && header.is_visible());
        assert!(!status.is_visible());
        assert!(!restore.is_visible());
        assert!(run("!!document.fullscreenElement").to_boolean());
        run("document.exitFullscreen().then(()=>document.title='restored');void 0");
        wait_for(|| web.title().as_deref() == Some("restored"));
        assert!(!win.is_fullscreen());
        assert!(status.is_visible());
        web.load_html(r#"<div id="stream-box"><div id="video-wrapper" style="width:400px;height:200px"><canvas></canvas></div></div>
        <script>window.events=[];window.clicks=0;
        document.getElementById('stream-box').addEventListener('mousemove',e=>{if(!e.isTrusted){events.push(e.clientX);e.preventDefault()}});
        document.addEventListener('click',()=>clicks++);document.title='ready';</script>"#,Some("https://192.0.2.1/"));
        wait_for(|| web.title().as_deref() == Some("ready") && !web.is_loading());
        {
            let mut state = pilot.state.borrow_mut();
            state.web = Some(web.clone());
            state.current = "NetBird".into();
        }
        pilot.motion.prepare(pilot.profile().motion);
        pilot.motion.menu.popup();
        let start = find(pilot.motion.menu.upcast_ref(), tr!(start)).unwrap();
        start.emit_clicked();
        wait_for(|| {
            pilot.motion.menu.icon_name().as_deref() == Some("input-mouse-symbolic")
                && pilot.motion.menu.has_css_class("motion-on")
        });
        assert!(pilot.motion.menu.label().is_none());
        assert!(pilot.motion.active());
        let pop = pilot.motion.menu.popover().unwrap();
        wait_for(|| !pop.is_visible());
        assert!(pilot.motion.clock.is_visible());
        let initial = pilot.motion.clock.text();
        wait_for(|| pilot.motion.clock.text() != initial);
        pilot.motion.menu.popup();
        wait_for(|| pop.is_visible());
        find(pilot.motion.menu.upcast_ref(), tr!(stop))
            .unwrap()
            .emit_clicked();
        assert!(!pilot.motion.active());
        assert!(!pilot.motion.clock.is_visible());
        assert!(!pilot.motion.menu.has_css_class("motion-on"));
        pilot.motion.menu.popdown();
        // Keep real desktop pointer movement out of the synthetic motion test.
        web.set_can_target(false);
        glib::MainContext::default().block_on(motion::exercise(&web));
        web.set_can_target(true);
        glib::MainContext::default().block_on(access::exercise(&web, &dir));
        win.unmaximize();
        wait_for(|| !win.is_maximized());
        win.close();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
