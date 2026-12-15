use std::{env, fs, path::PathBuf};

const ROOT_MODULES: &[&str] = &["rect", "border", "ellipse", "ellipse_border", "arc"];

fn main() {
    for entry in fs::read_dir("src/shaders").unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            println!("cargo::rerun-if-changed={}", path.display());
        }
    }

    // imported helpers in these shaders predate visibility annotations
    let options = wesl::CompileOptions {
        visibility: false,
        ..Default::default()
    };
    let compiler = wesl::Compiler::new(options);
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    for module in ROOT_MODULES {
        let main_path = format!("package::{module}").parse().unwrap();
        let compiled = compiler
            .compile_module("src/shaders", &main_path)
            .unwrap_or_else(|e| panic!("failed to build WESL shader `{module}`.\n{e}"));
        fs::write(out_dir.join(format!("{module}.wgsl")), compiled.to_string())
            .expect("failed to write output shader");
    }
}
