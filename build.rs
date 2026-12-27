//! Ikon dan keterangan versi untuk tilik.exe, dan daftar fungsi Apple saat merangkai versi macOS dari sistem lain.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/tilik.ico");
    // Halaman untuk browser dan jendela Linux dirangkai lebih dulu oleh tools/kemas/halaman.sh.
    let page = std::path::Path::new("native/page/dist");
    println!("cargo:rerun-if-changed={}", page.display());
    std::fs::create_dir_all(page).expect("could not create the folder for the page");
    if std::env::var("PROFILE").as_deref() == Ok("release") && !page.join("tilik.wasm.gz").is_file() {
        panic!("the page is not built yet, run tools/kemas/halaman.sh first");
    }
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    println!("cargo:rustc-check-cfg=cfg(web_window)");
    if target == "linux" && std::env::var_os("CARGO_FEATURE_NSH").is_none() {
        println!("cargo:rustc-cfg=web_window");
    }
    println!("cargo:rustc-check-cfg=cfg(mac_from_afar)");
    if target == "macos" && !cfg!(target_os = "macos") {
        println!("cargo:rustc-cfg=mac_from_afar");
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap() + "/tools/kemas/macos/kerangka";
        println!("cargo:rerun-if-changed={dir}");
        println!("cargo:rustc-link-search=framework={dir}");
        println!("cargo:rustc-link-search=native={dir}/lib");
        println!("cargo:rustc-link-arg-bins=-Wl,-undefined,dynamic_lookup");
    }
    if target != "windows" {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        single_file();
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

/// DuckDB ditulis dengan C++. Pustaka C++ dari mingw ditaruh di folder tersendiri tanpa versi DLL-nya,
/// supaya ikut masuk ke tilik.exe dan pengguna tidak butuh berkas tambahan.
fn single_file() {
    println!("cargo:rerun-if-env-changed=CXX_x86_64_pc_windows_gnu");
    let host = std::env::var("HOST").unwrap_or_default();
    let cxx = std::env::var("CXX_x86_64_pc_windows_gnu").unwrap_or_else(|_| if host.contains("windows") { "g++" } else { "x86_64-w64-mingw32-g++" }.into());
    let to = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("static");
    std::fs::create_dir_all(&to).expect("could not create the folder for static libraries");
    for lib in ["libstdc++.a", "libpthread.a", "libwinpthread.a"] {
        let found = std::process::Command::new(&cxx).arg(format!("-print-file-name={lib}")).output().ok().map(|o| std::path::PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()));
        match found.filter(|p| p.is_file()) {
            Some(p) => {
                std::fs::copy(p, to.join(lib)).expect("could not copy a static library");
            }
            None => println!("cargo:warning={lib} was not found, so tilik.exe may need extra DLL files"),
        }
    }
    println!("cargo:rustc-link-search=native={}", to.display());
}
