use std::{fmt::Write, path::Path};

fn main() {
    let debug = std::env::var("PROFILE").is_ok_and(|profile| profile == "debug");
    let config = slint_build::CompilerConfiguration::new()
        .with_debug_info(debug)
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        .with_bundled_translations("translations");
    slint_build::compile_with_config("ui/app.slint", config).expect("could not compile Slint UI");

    // Rust also needs explicit-language lookups for the tray, configuration and bilingual log.
    // Generate static strings from the same catalog as Slint.
    let catalog_path = Path::new("translations/ru/LC_MESSAGES/desktop-widgets.po");
    println!("cargo:rerun-if-changed={}", catalog_path.display());
    let catalog = rspolib::pofile(catalog_path).expect("could not read Russian translations");
    let mut translations = String::from(
        "fn russian_translation(source: &'static str) -> &'static str { match source {\n",
    );
    for entry in catalog.translated_entries() {
        if entry.msgctxt.is_none() && entry.msgid_plural.is_none() {
            if let Some(translation) = &entry.msgstr {
                writeln!(translations, "    {:?} => {:?},", entry.msgid, translation).unwrap();
            }
        }
    }
    translations.push_str("    _ => source,\n} }\n");
    let output = Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("translations.rs");
    std::fs::write(output, translations).expect("could not generate Rust translations");
}
