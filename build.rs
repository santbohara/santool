use std::process::Command;
fn main() {
    println!("cargo::rerun-if-changed=data");
    let out = std::env::var("OUT_DIR").unwrap();
    let ok = Command::new("glib-compile-resources")
        .args([
            "--sourcedir=data",
            "data/resources.xml",
            &format!("--target={out}/app.gresource"),
        ])
        .status()
        .expect("glib-compile-resources is needed (package glib2-devel)")
        .success();
    assert!(ok, "compiling the resources failed");
}
