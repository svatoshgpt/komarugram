fn main() {
    #[cfg(windows)]
    if std::env::var_os("CARGO_FEATURE_UI").is_some() {
        let art = "../../Resources/art";
        println!("cargo:rerun-if-changed=icon.rc");
        println!("cargo:rerun-if-changed={art}/icon256.ico");
        embed_resource::compile_for(
            "icon.rc",
            ["komaru_desktop"],
            embed_resource::ParamsIncludeDirs([art]),
        )
        .manifest_required()
        .expect("Could not embed the KomaruGram icon");
    }
}
