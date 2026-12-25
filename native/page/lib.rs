//! Jendela Tilik sebagai halaman di browser. Isinya sama persis dengan jendela aslinya.
#![cfg(target_arch = "wasm32")]

nsh_platform_web::rust_app!(vec![nsh_base::registry_of([])], tilik_native::page());

/// Yang diberi tahu halamannya sebelum mulai: port mesin Tilik, apakah berada di jendelanya sendiri, dan apakah papan ketiknya buatan Apple.
#[unsafe(no_mangle)]
pub extern "C" fn tilik_start(port: u32, framed: bool, apple: bool) {
    tilik_native::connect(port as u16);
    tilik_native::start(framed, apple);
}
