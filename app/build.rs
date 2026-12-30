fn main() {
    println!("cargo::rustc-check-cfg=cfg(mobile)");
    if std::env::var("CARGO_FEATURE_MOBILE").is_ok() || std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") { println!("cargo::rustc-cfg=mobile"); }
    // Звичайний комп'ютер не з Windows: Linux або macOS.
    println!("cargo::rustc-check-cfg=cfg(desk)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if (os == "linux" || os == "macos") && std::env::var("CARGO_FEATURE_MOBILE").is_err() { println!("cargo::rustc-cfg=desk"); }
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("../assets/icon.ico").set("ProductName", "khort").set("FileDescription", "khort").set("CompanyName", "gato").set("LegalCopyright", "© 2026 gato");
        if std::env::var("HOST").is_ok_and(|h| !h.contains("windows")) {
            r.set_toolkit_path("/usr/bin").set_windres_path("x86_64-w64-mingw32-windres").set_ar_path("x86_64-w64-mingw32-ar");
        }
        r.compile().expect("resources");
    }
}
