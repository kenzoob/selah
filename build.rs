fn main() {
    println!("cargo::rerun-if-changed=vendor/signalsmith");
    println!("cargo::rerun-if-changed=build.rs");
    cc::Build::new()
        .file("vendor/signalsmith/wrapper.cpp")
        .include("vendor/signalsmith/signalsmith-stretch")
        .include("vendor/signalsmith")
        .cpp(true)
        .std("c++14")
        .opt_level(3)
        .warnings(false)
        .compile("signalsmith-stretch");
}
