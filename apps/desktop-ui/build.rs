include!("../../scripts/platform-feature.rs");

fn main() {
    require_platform(&["windows", "linux"]);
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let resource = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap())
            .join("../../assets/icons/relay.res");
        println!("cargo:rerun-if-changed={}", resource.display());
        println!("cargo:rustc-link-arg={}", resource.display());
    }
}
