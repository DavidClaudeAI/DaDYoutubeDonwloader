fn main() {
    // Thème sombre des composants standard (champs, cases à cocher), comme la maquette.
    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("src/ui/fenetres.slint", config).expect("les fenêtres Slint doivent compiler");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("ytd.rc", embed_resource::NONE).manifest_required().expect("icône du programme");
    }
}
