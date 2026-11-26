fn main() {
    println!("cargo:rerun-if-changed=../../desktop/cubes-icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../../desktop/cubes-icon.ico");
        resource.set("FileDescription", "CUBES Editor");
        resource.set("ProductName", "CUBES");
        resource.set("OriginalFilename", "vela-editor.exe");
        resource
            .compile()
            .expect("Windows resources could not be compiled");
    }
}
