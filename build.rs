//! Embed the SnapRS icon and version info into the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "SnapRS");
        res.set("FileDescription", "SnapRS screen capture");
        if let Err(e) = res.compile() {
            // Do not fail the build if the resource compiler is missing.
            println!("cargo:warning=could not embed exe icon: {e}");
        }
    }
}
