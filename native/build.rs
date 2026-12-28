//! nsh meminta pustaka ini dengan namanya saat dirangkai. Di Linux yang diberikan hanya penggantinya yang kosong, karena yang asli
//! baru dicari saat jendelanya dibuka: lihat src/gtk.rs. Pustaka lainnya diurus .cargo/config.toml.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|t| t == "linux") {
        let dir = std::env::var("OUT_DIR").unwrap();
        for name in ["harfbuzz", "fontconfig", "pangoft2-1.0"] {
            // Isinya dibaca sebagai perintah untuk perangkainya. Zig hanya mencari yang berakhiran .so.
            std::fs::write(format!("{dir}/lib{name}.so"), "/* kosong */\n").expect("could not write a stand-in library");
        }
        println!("cargo:rustc-link-search=native={dir}");
    }
}
