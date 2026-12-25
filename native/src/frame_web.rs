//! Di browser, jendelanya milik browser: besar isi dan tombol tutupnya diatur dari sana.
pub fn zoom(_: i32) {}
pub fn close() {}
/// Mesin tidak mengirim perintah ke halaman di browser.
pub fn obey(_: nsh_core::element::desktop::WindowRef) {}
