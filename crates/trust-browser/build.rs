fn main() {
    // The UI lives in /ui so it can be edited and previewed without Rust.
    let config = slint_build::CompilerConfiguration::new().with_edition((1, 19));
    slint_build::compile_with_config("../../ui/browser.slint", config).expect("ui/browser.slint");
}
