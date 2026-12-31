use crate::{APP_ID, panel_button};
use adw::{gtk, prelude::*};

pub fn footer(win: &gtk::ApplicationWindow, sidebar: &adw::OverlaySplitView) -> gtk::Box {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    bar.add_css_class("pilot-panel");
    for (name, icon, show_about) in [
        (tr!(help), "help-browser-symbolic", false),
        (tr!(about), "help-about-symbolic", true),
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
                        .comments(tr!(description))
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
        .title(tr!(help_title))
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
            tr!(connecting),
            "network-vpn-symbolic",
            tr!(connecting_help),
        ),
        (
            tr!(profiles_routes),
            "avatar-default-symbolic",
            tr!(profiles_help),
        ),
        (
            tr!(password_factor),
            "dialog-password-symbolic",
            tr!(password_help),
        ),
        (
            tr!(fullscreen),
            "view-fullscreen-symbolic",
            tr!(fullscreen_help),
        ),
        (tr!(mouse), "input-mouse-symbolic", tr!(mouse_help)),
        (
            tr!(troubleshooting),
            "dialog-information-symbolic",
            tr!(troubleshoot_help),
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
