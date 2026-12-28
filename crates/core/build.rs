include!("../../scripts/platform-feature.rs");

fn main() {
    require_platform(&["windows", "linux", "android"]);
}
