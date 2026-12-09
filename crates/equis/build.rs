use std::env;
use std::fs::File;
use std::path::Path;

use gl_generator::{Api, Fallbacks, Profile, Registry, StructGenerator};

fn main() {
    // GL extension bindings for zero-copy texture sharing (src/webview/rendering_context).
    // From Slint's examples/servo build.rs (MIT, SixtyFPS GmbH).
    let out = env::var("OUT_DIR").unwrap();
    let mut file = File::create(Path::new(&out).join("gl_bindings.rs")).unwrap();
    Registry::new(
        Api::Gles2,
        (3, 0),
        Profile::Core,
        Fallbacks::All,
        [
            "GL_EXT_memory_object",
            "GL_EXT_memory_object_fd",
            "GL_EXT_memory_object_win32",
            "GL_EXT_semaphore",
            "GL_EXT_semaphore_fd",
            "GL_EXT_semaphore_win32",
        ],
    )
    .write_bindings(StructGenerator, &mut file)
    .unwrap();

    println!("cargo:rerun-if-changed=build.rs");

    // The UI lives in /ui so it can be edited and previewed without Rust.
    // No `with_edition`: the pinned Slint revision predates editions.
    slint_build::compile("../../ui/browser.slint").expect("ui/browser.slint");
}
