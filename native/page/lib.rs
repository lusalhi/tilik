//! Jendela Tilik sebagai halaman di browser. Isinya sama persis dengan jendela aslinya.
#![cfg(target_arch = "wasm32")]

nsh_platform_web::rust_app!(vec![nsh_base::registry_of([])], tilik_native::page());

/// Kunci dari mesinnya, satu huruf setiap kali. Nol memulai kunci yang baru.
#[unsafe(no_mangle)]
pub extern "C" fn tilik_key(letter: u32) {
    tilik_native::spell(letter);
}

/// Asal halaman ini, misalnya http://localhost:7373, dengan cara yang sama.
#[unsafe(no_mangle)]
pub extern "C" fn tilik_from(letter: u32) {
    tilik_native::from(letter);
}

/// Yang diberi tahu halamannya sebelum mulai: apakah papan ketiknya buatan Apple, apakah dibuka lewat tautan dari komputer lain, dan apakah tautannya bisa dibuka di jendela Tilik.
#[unsafe(no_mangle)]
pub extern "C" fn tilik_start(apple: bool, guest: bool, desk: bool) {
    tilik_native::start(apple, guest, desk);
}
