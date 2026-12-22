//! Ikon dan keterangan versi untuk tilik.exe, dan daftar fungsi Apple saat merangkai versi macOS dari sistem lain.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/tilik.ico");
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target == "macos" && !cfg!(target_os = "macos") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap() + "/tools/kemas/macos/kerangka";
        println!("cargo:rerun-if-changed={dir}");
        println!("cargo:rustc-link-search=framework={dir}");
        println!("cargo:rustc-link-search=native={dir}/lib");
        println!("cargo:rustc-link-arg-bins=-Wl,-undefined,dynamic_lookup");
    }
    if target != "windows" {
        return;
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/tilik.ico")
        .set("ProductName", "Tilik")
        .set("FileDescription", "Tilik")
        .set("OriginalFilename", "Tilik.exe")
        .set("InternalName", "tilik")
        .set("LegalCopyright", "MIT OR Apache-2.0")
        .set_manifest(
            r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    <activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
  </windowsSettings></application>
</assembly>"#,
        );
    r.compile().expect("could not embed the Windows icon, make sure windres is installed");
}
