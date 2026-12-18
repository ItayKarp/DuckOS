fn main() {
    // Embed the font and any images in the binary: the player has no
    // guarantee the source tree's paths exist at run time.
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/app.slint", config).expect("ui/app.slint compiles");
}
