fn main() {
    println!("cargo::rerun-if-changed=../Cargo.toml");
    println!("cargo::rerun-if-changed=selah.ico");
    // La version affichée est celle de Selah.
    let toml = std::fs::read_to_string("../Cargo.toml").unwrap();
    let v = toml.lines().find_map(|l| l.strip_prefix("version = \"")).unwrap().trim_end_matches('"');
    println!("cargo::rustc-env=SELAH_VERSION={v}");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("selah.ico").set("FileDescription", "Installer Selah").set("ProductName", "Selah").set("ProductVersion", v);
    r.compile().unwrap();
}
