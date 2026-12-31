use std::env::var;

fn main() {
    println!("cargo:rerun-if-changed=assets/adrenaline.ico");
    println!("cargo:rerun-if-changed=packaging/windows/adrenaline.manifest");
    if var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    if var("CARGO_CFG_TARGET_ARCH").is_ok_and(|processor| processor == "aarch64") {
        resource
            .set_windres_path("aarch64-w64-mingw32-windres")
            .set_ar_path("aarch64-w64-mingw32-ar");
    }
    resource
        .set_icon("assets/adrenaline.ico")
        .set("ProductName", "Adrenaline")
        .set("FileDescription", "Adrenaline")
        .set("CompanyName", "Alixsep")
        .set_manifest_file("packaging/windows/adrenaline.manifest")
        .compile()
        .expect("the icon should be added to the program");
}
