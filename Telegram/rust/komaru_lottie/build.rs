use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=rlottie");
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    // Own threads, a cache and modules of the library are turned off by the empty file.
    std::fs::write(out.join("config.h"), "").unwrap();
    let mut build = cc::Build::new();
    build.cpp(true).std("c++17").opt_level(2).warnings(false).cpp_link_stdlib(None).include(&out).include("rlottie/inc");
    for part in ["binding/c", "lottie", "vector", "vector/freetype", "vector/pixman", "vector/stb"] {
        let folder = PathBuf::from("rlottie/src").join(part);
        build.include(&folder);
        let mut files: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().path()).collect();
        files.retain(|path| path.extension().is_some_and(|own| own == "cpp") && !path.ends_with("vdrawhelper_neon.cpp"));
        files.sort();
        build.files(files);
    }
    for name in ["NDEBUG", "LOT_BUILD", "RLOTTIE_BUILD", "LOTTIE_THREAD_SAFE"] {
        build.define(name, None);
    }
    for flag in ["-fno-exceptions", "-fno-rtti", "-w"] {
        build.flag_if_supported(flag);
    }
    build.compile("rlottie");
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "gnu") {
        // Nothing has to lie near the client.
        let compiler = build.get_compiler();
        for name in ["stdc++", "winpthread"] {
            let file = format!("-print-file-name=lib{name}.a");
            let found = Command::new(compiler.path()).arg(file).output().unwrap().stdout;
            let found = PathBuf::from(String::from_utf8(found).unwrap().trim());
            if let Some(folder) = found.parent().filter(|folder| folder.is_dir()) {
                println!("cargo:rustc-link-search=native={}", folder.display());
            }
            println!("cargo:rustc-link-lib=static={name}");
        }
    }
}
