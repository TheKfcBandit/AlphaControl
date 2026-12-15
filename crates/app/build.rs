fn main() {
    // Give the Windows exe its icon and version details.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("assets/icon.ico")
            .set("ProductName", "AlphaControl")
            .set("FileDescription", "AlphaControl");
        if let Err(e) = resource.compile() {
            // Cross-checking from another system has no resource compiler;
            // the icon only matters for the real Windows build.
            println!("cargo:warning=no Windows resources: {e}");
        }
    }
}
