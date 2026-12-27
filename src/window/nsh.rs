//! Jendela yang digambar langsung oleh sistem, tanpa mesin web. Isinya ada di folder native/.
use super::{Cmd, Plan};
use tilik_native::{Order, tell};

pub fn run(plan: Plan) -> Result<(), String> {
    plan.remote.link(Some(Box::new(|c| match c {
        Cmd::Focus => tell(Order::Focus),
        Cmd::Dark(d) => tell(Order::Dark(d)),
        Cmd::Full(on) => tell(Order::Full(Some(on))),
        Cmd::Exit => tell(Order::Exit),
        _ => {}
    })));
    let out = tilik_native::open(plan.door.port(), plan.door.key(), Some(plan.dir.join("window")));
    plan.remote.link(None);
    out
}

/// nsh menulis fungsi ini dalam C dengan berkas Apple, yang tidak ada saat merangkai versi macOS dari sistem lain.
/// Tanpa penggantinya, macOS menolak menyalakan Tilik karena ada fungsi yang tidak ditemukan.
#[cfg(mac_from_afar)]
#[unsafe(no_mangle)]
extern "C" fn platform_apple_os_log(_log: *mut std::ffi::c_void, _kind: u8, message: *const std::ffi::c_char) {
    if !message.is_null() {
        // SAFETY: nsh selalu mengirim tulisan yang diakhiri nol.
        eprintln!("{}", unsafe { std::ffi::CStr::from_ptr(message) }.to_string_lossy());
    }
}
