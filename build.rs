fn main() {
    #[cfg(windows)]
    {
        let res_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("adb-deck.res");
        println!("cargo:rerun-if-changed={}", res_path.display());
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
    }
}
