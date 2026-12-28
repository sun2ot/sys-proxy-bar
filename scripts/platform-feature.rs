// Build scripts run on the host, so use Cargo's target OS rather than cfg!(target_os).
fn require_platform(supported: &[&str]) {
    println!("cargo:rerun-if-changed=build.rs");
    let target = std::env::var("CARGO_CFG_TARGET_OS").expect("Cargo target OS");
    let selected: Vec<_> = ["windows", "linux", "android"]
        .into_iter()
        .filter(|name| {
            std::env::var_os(format!("CARGO_FEATURE_{}", name.to_uppercase())).is_some()
        })
        .collect();
    assert!(
        supported.contains(&target.as_str()) && selected == [target.as_str()],
        "Relay requires exactly one matching target feature: target_os={target}, selected={selected:?}, supported={supported:?}. Use --no-default-features --features <target_os> and the matching --target triple."
    );
}
