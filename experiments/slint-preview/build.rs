fn main() -> Result<(), Box<dyn std::error::Error>> {
    let configuration = slint_build::CompilerConfiguration::new()
        .with_bundled_translations("translations")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/main.slint", configuration)?;
    println!("cargo:rerun-if-changed=translations/pt_PT/LC_MESSAGES/obdium-slint-preview.po");
    Ok(())
}
