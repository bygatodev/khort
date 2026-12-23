fn main() {
    // Сама програма вбудовується у вікно. Інший шлях можна задати через KHORT_EXE.
    let p = std::env::var("KHORT_EXE").unwrap_or_else(|_| format!("{}/../../target/x86_64-pc-windows-gnu/release/khort.exe", std::env::var("CARGO_MANIFEST_DIR").unwrap()));
    println!("cargo:rerun-if-env-changed=KHORT_EXE");
    println!("cargo:rerun-if-changed={p}");
    println!("cargo:rustc-env=KHORT_EXE_FILE={p}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("../../assets/icon.ico").set("ProductName", "khort").set("FileDescription", "khort Setup").set("CompanyName", "gato").set("LegalCopyright", "© 2026 gato");
        // Права адміністратора не потрібні: програма ставиться для поточного користувача.
        r.set_manifest(r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"><trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo><dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency></assembly>"#);
        if std::env::var("HOST").is_ok_and(|h| !h.contains("windows")) {
            r.set_toolkit_path("/usr/bin").set_windres_path("x86_64-w64-mingw32-windres").set_ar_path("x86_64-w64-mingw32-ar");
        }
        r.compile().expect("resources");
    }
}
