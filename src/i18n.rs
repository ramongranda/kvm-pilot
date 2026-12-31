use adw::{gtk, prelude::*};
use std::{fs, path::Path, sync::OnceLock};

static ENGLISH: OnceLock<bool> = OnceLock::new();
const CHOICES: [&str; 3] = ["system", "es", "en"];

fn preference(dir: &Path) -> usize {
    fs::read_to_string(dir.join("language"))
        .ok()
        .and_then(|v| CHOICES.iter().position(|code| *code == v.trim()))
        .unwrap_or(0)
}

fn resolve(choice: usize, system: &str) -> bool {
    match CHOICES[choice] {
        "en" => true,
        "es" => false,
        _ => !system
            .split(['_', '-', '.', ':', '@'])
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("es")),
    }
}

pub fn initialize(dir: &Path) {
    let system = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|s| !s.is_empty() && !matches!(s.as_str(), "C" | "C.UTF-8" | "POSIX"))
        .unwrap_or_default();
    let en = resolve(preference(dir), &system);
    ENGLISH.set(en).unwrap();
    // Native GTK and libadwaita strings use gettext. Set the language before GTK starts.
    let code = if en { "en" } else { "es" };
    let c_locale =
        std::env::var("LC_ALL").is_ok_and(|s| matches!(s.as_str(), "C" | "C.UTF-8" | "POSIX"));
    if std::env::var("LANGUAGE").as_deref() != Ok(code) || (!en && c_locale) {
        use std::os::unix::process::CommandExt;
        if let Ok(exe) = std::env::current_exe() {
            let mut command = std::process::Command::new(exe);
            command
                .args(std::env::args_os().skip(1))
                .env("LANGUAGE", code);
            // gettext ignores LANGUAGE under the C locale.
            if !en && c_locale {
                command
                    .env_remove("LC_ALL")
                    .env("LC_MESSAGES", "es_ES.UTF-8");
            }
            eprintln!("{}", command.exec());
        }
    }
}

#[cfg(test)]
pub fn test_language() {
    ENGLISH
        .set(std::env::var("PILOT_TEST_LANG").as_deref() == Ok("en"))
        .unwrap();
}

pub fn english() -> bool {
    ENGLISH.get().copied().unwrap_or(false)
}
pub fn route(value: &str) -> &str {
    if value == crate::routes::AUTO {
        tr!(automatic)
    } else {
        value
    }
}

fn save(dir: &Path, index: usize) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("language-{}.tmp", std::process::id()));
    fs::write(&tmp, CHOICES[index])?;
    fs::rename(tmp, dir.join("language"))
}

pub fn button(
    win: &gtk::ApplicationWindow,
    dir: &Path,
    sidebar: &adw::OverlaySplitView,
) -> gtk::Button {
    let b = gtk::Button::with_label(if english() { "EN" } else { "ES" });
    b.add_css_class("flat");
    b.set_tooltip_text(Some("Idioma / Language"));
    b.update_property(&[gtk::accessible::Property::Label("Idioma / Language")]);
    let parent = win.downgrade();
    let sidebar = sidebar.downgrade();
    let dir = dir.to_owned();
    b.connect_clicked(move |_| {
        if let Some(sidebar) = sidebar.upgrade() {
            sidebar.set_show_sidebar(false);
        }
        let Some(win) = parent.upgrade() else { return };
        let dialog = gtk::Dialog::builder()
            .transient_for(&win)
            .modal(true)
            .destroy_with_parent(true)
            .title(tr!(language))
            .build();
        let body = dialog.content_area();
        body.set_spacing(12);
        body.set_margin_start(20);
        body.set_margin_end(20);
        body.set_margin_top(20);
        body.set_margin_bottom(20);
        let select = gtk::DropDown::from_strings(&[tr!(system), "Español", "English"]);
        select.set_selected(preference(&dir) as u32);
        select.update_property(&[gtk::accessible::Property::Label(tr!(language))]);
        body.append(&select);
        let hint = gtk::Label::builder()
            .wrap(true)
            .max_width_chars(38)
            .label(tr!(language_hint))
            .build();
        body.append(&hint);
        dialog.add_button(tr!(cancel), gtk::ResponseType::Cancel);
        dialog.add_button(tr!(save), gtk::ResponseType::Accept);
        let dir = dir.clone();
        dialog.connect_response(move |d, r| {
            if r == gtk::ResponseType::Accept && save(&dir, select.selected() as usize).is_err() {
                hint.set_text(tr!(preference_error));
                return;
            }
            d.close();
        });
        dialog.present();
    });
    b
}

#[test]
fn preference_survives_restart() {
    let dir = std::env::temp_dir().join(adw::glib::uuid_string_random().as_str());
    assert!(!resolve(preference(&dir), "es_ES.UTF-8"));
    save(&dir, 2).unwrap();
    assert!(resolve(preference(&dir), "es"));
    save(&dir, 1).unwrap();
    assert!(!resolve(preference(&dir), "en_US"));
    save(&dir, 0).unwrap();
    assert!(resolve(preference(&dir), "en_GB"));
    fs::remove_dir_all(dir).unwrap();
}
