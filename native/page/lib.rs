//! Jendela Tilik sebagai halaman di browser. Isinya sama persis dengan jendela aslinya.
#![cfg(target_arch = "wasm32")]

nsh_platform_web::rust_app!(vec![nsh_base::registry_of([])], tilik_native::page());

/// Port mesin Tilik, diberi tahu halamannya sebelum mulai.
#[unsafe(no_mangle)]
pub extern "C" fn tilik_port(port: u32) {
    tilik_native::connect(port as u16);
}
