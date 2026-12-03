// Embed the app icon (and version info) into accessnow.exe on Windows,
// so Explorer, the taskbar and the Start menu show the AccessNow logo.
fn main() {
    println!("cargo:rerun-if-changed=assets/accessnow.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/accessnow.ico");
        res.set("FileDescription", "AccessNow");
        res.set("ProductName", "AccessNow");
        if let Err(e) = res.compile() {
            // never fail the build just because the icon could not be embedded
            println!("cargo:warning=could not embed the Windows icon: {e}");
        }
    }
}
