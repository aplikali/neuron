fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/input/stick.m");
        println!("cargo:rustc-link-lib=framework=IOUSBHost");
        cc::Build::new().file("src/input/stick.m").flag("-fobjc-arc").flag("-fblocks").compile("neuron_stick");
    }
}
