use std::{env, fs, path::PathBuf};

const ROOT_MODULES: &[&str] = &[
    "rect",
    "border",
    "ellipse",
    "ellipse_border",
    "arc",
    "shadow",
];

fn main() {
    for entry in fs::read_dir("src/shaders").unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            println!("cargo::rerun-if-changed={}", path.display());
        }
    }

    let compiler = wesl::Compiler::new(wesl::CompileOptions::default());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    for module in ROOT_MODULES {
        let main_path = format!("package::{module}").parse().unwrap();
        let mut compiled = compiler
            .compile_module("src/shaders", &main_path)
            .unwrap_or_else(|e| panic!("failed to build WESL shader `{module}`.\n{e}"));
        // wesl 0.6.0 emits imported modules in hash order; canonicalize until upstream releases the deterministic fix
        compiled
            .syntax
            .global_declarations
            .sort_by_key(|decl| module_group(&decl_name(decl)));
        fs::write(out_dir.join(format!("{module}.wgsl")), compiled.to_string())
            .expect("failed to write output shader");
    }
}

fn module_group(name: &str) -> u8 {
    if name.starts_with("package_common") {
        1
    } else if name.starts_with("package__1ellipse_sdf") {
        2
    } else {
        0
    }
}

fn decl_name(decl: &wesl::syntax::GlobalDeclarationNode) -> String {
    use wesl::syntax::GlobalDeclaration;
    match decl.node() {
        GlobalDeclaration::Declaration(decl) => (*decl.ident.name()).clone(),
        GlobalDeclaration::TypeAlias(decl) => (*decl.ident.name()).clone(),
        GlobalDeclaration::Struct(decl) => (*decl.ident.name()).clone(),
        GlobalDeclaration::Function(decl) => (*decl.ident.name()).clone(),
        GlobalDeclaration::Void
        | GlobalDeclaration::ConstAssert(_)
        | GlobalDeclaration::Compound(_) => String::new(),
    }
}
