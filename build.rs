use std::{collections::BTreeMap, env, fs, path::PathBuf};

fn catalog(locale: &str) -> BTreeMap<String, String> {
    let file = format!("locales/{locale}.json");
    println!("cargo:rerun-if-changed={file}");
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

fn fields(text: &str) -> Vec<&str> {
    let mut fields: Vec<_> = text
        .split('{')
        .skip(1)
        .map(|s| s.split_once('}').expect("unclosed placeholder").0)
        .collect();
    fields.sort_unstable();
    fields
}

fn main() {
    let es = catalog("es");
    let en = catalog("en");
    assert!(es.keys().eq(en.keys()), "Spanish and English keys differ");
    // Literal format strings let Rust check argument types for both languages.
    let mut code = String::from("macro_rules! tr {\n");
    for (key, spanish) in es {
        let english = &en[&key];
        assert!(
            !spanish.trim().is_empty() && !english.trim().is_empty(),
            "empty translation: {key}"
        );
        assert_eq!(
            fields(&spanish),
            fields(english),
            "placeholders differ: {key}"
        );
        let (args, es, en) = if spanish.contains('{') {
            (
                ", $($args:tt)+",
                format!("format!({spanish:?}, $($args)+)"),
                format!("format!({english:?}, $($args)+)"),
            )
        } else {
            ("", format!("{spanish:?}"), format!("{english:?}"))
        };
        code.push_str(&format!(
            "({key}{args}) => {{ if $crate::i18n::english() {{ {en} }} else {{ {es} }} }};\n"
        ));
    }
    code.push_str("}\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("messages.rs"),
        code,
    )
    .unwrap();
}
