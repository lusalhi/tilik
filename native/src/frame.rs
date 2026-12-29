//! Membuka jendelanya, menunggu sampai ditutup, dan mengatur besar isinya.
//! `run_app` milik nsh tidak dipakai, karena besar isinya hanya bisa diganti lewat `AppView`, yang tidak diberikannya.
use crate::Order;
use crate::platform::{AppOptions, AppView, Root};
use nsh_core::desktop::WindowMode;
use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{LazyLock, Mutex};

/// Tingkat perbesaran.
const ZOOMS: [f32; 11] = [0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
/// Besar isi yang sekarang, dan berkas tempat mengingatnya.
static NOW: Mutex<(f32, Option<PathBuf>)> = Mutex::new((1.0, None));

/// by: 1 membesar, -1 mengecil, 0 kembali ke ukuran semula.
fn step(now: f32, by: i32) -> f32 {
    match by {
        0 => 1.0,
        1 => ZOOMS.into_iter().find(|z| *z > now + 0.001).unwrap_or(2.0),
        _ => ZOOMS.into_iter().rev().find(|z| *z < now - 0.001).unwrap_or(0.5),
    }
}
pub fn zoom(by: i32) {
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    let to = step(now.0, by);
    if to == now.0 {
        return;
    }
    now.0 = to;
    if let Some(f) = &now.1 {
        let _ = f.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(f, to.to_string());
    }
    resize(to);
}
fn kept(file: &Path) -> f32 {
    std::fs::read_to_string(file).ok().and_then(|t| t.trim().parse::<f32>().ok()).filter(|z| z.is_finite()).map_or(1.0, |z| z.clamp(0.5, 2.0))
}

/// Galat berarti jendelanya tidak sempat muncul.
pub fn run(root: Root, mut options: AppOptions) -> Result<(), String> {
    let file = options.data_dir.as_ref().map(|d| d.join("zoom"));
    let zoom = file.as_deref().map_or(1.0, kept);
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = (zoom, file);
    options.notifications = true;
    stay(move || {
        let view = open(options)?;
        view.set_ui_scale(zoom);
        view.load(root.into());
        Ok(view)
    })
}

/// Perintah dari mesin dan dari jendelanya. Ditunggu di utas lain, jadi jendela yang diam tidak bekerja apa-apa.
static ORDERS: LazyLock<(Sender<Order>, Mutex<Receiver<Order>>)> = LazyLock::new(|| {
    let (to, from) = channel();
    (to, Mutex::new(from))
});
pub fn tell(o: Order) {
    let _ = ORDERS.0.send(o);
}
fn next() -> Option<Order> {
    ORDERS.1.lock().unwrap_or_else(|e| e.into_inner()).recv().ok()
}
/// Jendela ini mengurus jejaknya sendiri, tanpa riwayat browser.
pub const OWN: bool = true;
pub fn turn(_: isize) {}
pub use crate::gone::{quit, updating};
/// Jendela ini ikut tertutup bersama mesinnya, jadi tidak perlu penutup. Kecuali kalau mesinnya di komputer lain.
pub fn veil(sh: crate::app::Shell) -> AnyElement {
    if guest() { crate::gone::veil(sh) } else { dynamic(|| None::<View>) }
}
/// Mesin di komputer lain sudah berganti versi, jadi diperiksa lagi apakah masih cocok.
pub fn reload(sh: crate::app::Shell) {
    sh.start();
}
/// Ada yang belum disimpan. Dibaca utas jendela saat macOS bertanya apakah Tilik boleh berhenti.
static HELD: AtomicBool = AtomicBool::new(false);
pub fn hold(on: bool) {
    HELD.store(on, Ordering::Relaxed);
}
thread_local! {
    /// Keadaan jendelanya sebelum memenuhi layar, misalnya dimaksimalkan.
    static BEFORE: std::cell::Cell<WindowMode> = const { std::cell::Cell::new(WindowMode::Normal) };
}
/// Penuhi layar, atau kembali seperti semula.
fn cover(me: &WindowRef, on: bool) {
    let now = untracked(|| me.state()).map(|s| s.mode).unwrap_or_default();
    if on && now != WindowMode::FullScreen {
        BEFORE.set(now);
        me.set_mode(WindowMode::FullScreen);
    } else if !on && now == WindowMode::FullScreen {
        me.set_mode(BEFORE.get());
    }
}
pub fn fill(on: bool) {
    cover(&nsh_core::element::desktop::current_window(), on);
}
/// Tilik tampil di jendelanya sendiri, bukan di tab browser.
pub fn framed() -> bool {
    true
}
/// Yang dibuka sebuah tautan dari komputer lain, bukan Tilik sendiri.
pub fn guest() -> bool {
    crate::net::came().is_some()
}
/// Sudah di jendelanya.
pub fn desk() -> bool {
    false
}
pub fn to_desk() {}
pub fn obey(sh: crate::app::Shell, me: WindowRef) {
    #[cfg(target_os = "macos")]
    menu();
    spawn(async move {
        while let Ok(Some(o)) = blocking(next).await {
            match o {
                Order::Focus => me.focus(),
                Order::Dark(on) => set_color_scheme(on.map_or(Appearance::default(), |d| if d { Appearance::Dark } else { Appearance::Light })),
                Order::Full(on) => cover(&me, on.unwrap_or_else(|| untracked(|| me.state()).is_none_or(|s| s.mode != WindowMode::FullScreen))),
                Order::Ask => {
                    me.focus();
                    sh.leave(|_| close());
                }
                Order::Exit => close(),
            }
        }
    });
}

#[cfg(windows)]
pub use win::*;
#[cfg(windows)]
mod win {
    use super::*;
    use crate::Order;
    use crate::platform::windows::Win32::Foundation::{LPARAM, WPARAM};
    use crate::platform::windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
    use crate::platform::windows::Win32::System::Threading::GetCurrentThreadId;
    use crate::platform::windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    use crate::platform::windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, MSG, PostThreadMessageW, TranslateMessage, WM_APP, WM_KEYDOWN};
    use std::rc::Rc;
    use std::sync::atomic::AtomicU32;

    const F11: usize = 0x7A;
    /// Utas yang memegang jendelanya. Hanya dia yang boleh mengubah besar isinya.
    static THREAD: AtomicU32 = AtomicU32::new(0);

    pub use nsh_core::element::desktop::quit as close;

    pub(super) fn resize(to: f32) {
        // SAFETY: hanya mengirim angka ke antrean utas kita sendiri. Kalau utasnya sudah selesai, pesannya ditolak.
        let _ = unsafe { PostThreadMessageW(THREAD.load(Ordering::Relaxed), WM_APP, WPARAM(to.to_bits() as usize), LPARAM(0)) };
    }
    pub(super) fn open(options: AppOptions) -> Result<Rc<AppView>, String> {
        AppView::new(None, options).map_err(|e| e.message())
    }
    /// Jendelanya punya utas sendiri, karena menggambar susunan yang dalam butuh tumpukan yang besar.
    pub(super) fn stay(make: impl FnOnce() -> Result<Rc<AppView>, String>) -> Result<(), String> {
        struct Move<T>(T);
        // SAFETY: isinya pindah utuh ke utas jendela. Utas ini hanya menunggu dan tidak menyentuhnya lagi.
        unsafe impl<T> Send for Move<T> {}
        std::thread::scope(|s| {
            let make = Move(make);
            let run = move || {
                let all = make;
                turn(all.0)
            };
            let ui = std::thread::Builder::new().name("window".into()).stack_size(8 << 20).spawn_scoped(s, run).map_err(|e| e.to_string())?;
            ui.join().unwrap_or_else(|_| Err("the window stopped unexpectedly".into()))
        })
    }
    fn turn(make: impl FnOnce() -> Result<Rc<AppView>, String>) -> Result<(), String> {
        // SAFETY: persiapan sebelum ada jendela: ketajaman per layar, dan OLE untuk papan klip serta berkas yang diseret.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = OleInitialize(None);
        }
        THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
        let view = make()?;
        let mut m = MSG::default();
        // SAFETY: putaran pesan yang biasa. Berakhir setelah jendela terakhir ditutup.
        while unsafe { GetMessageW(&mut m, None, 0, 0) }.0 > 0 {
            if m.hwnd.is_invalid() && m.message == WM_APP {
                view.set_ui_scale(f32::from_bits(m.wParam.0 as u32));
                continue;
            }
            // Bit 30: tombolnya sudah tertekan sejak tadi.
            if m.message == WM_KEYDOWN && m.wParam.0 == F11 && m.lParam.0 & (1 << 30) == 0 {
                crate::tell(Order::Full(None));
            }
            unsafe {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        view.stop();
        drop(view);
        // SAFETY: pasangan OleInitialize di atas.
        unsafe { OleUninitialize() };
        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::platform::objc2::rc::Retained;
    use crate::platform::objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
    use crate::platform::objc2::{MainThreadMarker, MainThreadOnly, class, define_class, msg_send, sel};
    use crate::platform::objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSApplicationTerminateReply, NSEvent, NSEventModifierFlags, NSEventType, NSWindow, NSWindowWillCloseNotification};
    use crate::platform::objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSPoint, NSURL};
    use dispatch2::DispatchQueue;
    use nsh_core::desktop::MenuRole;
    use nsh_core::element::desktop::{MenuItem, set_application_menu};
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::OnceLock;

    thread_local! { static VIEW: RefCell<Option<Rc<AppView>>> = const { RefCell::new(None) }; }
    static LINK: OnceLock<fn(&str)> = OnceLock::new();
    /// Yang dikerjakan saat sebuah tautan `tilik://` dibuka. macOS memberikannya ke Tilik yang sudah berjalan, bukan lewat argumen program.
    pub fn on_link(f: fn(&str)) {
        _ = LINK.set(f);
    }

    pub fn close() {
        DispatchQueue::main().exec_async(end);
    }
    /// Hentikan putaran utamanya. `stop` baru berlaku setelah ada kejadian berikutnya, jadi satu kejadian kosong dikirim.
    fn end() {
        let Some(app) = MainThreadMarker::new().map(NSApplication::sharedApplication) else { return };
        app.stop(None);
        let wake = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(NSEventType::ApplicationDefined, NSPoint::new(0.0, 0.0), NSEventModifierFlags::empty(), 0.0, 0, None, 0, 0, 0);
        if let Some(e) = wake {
            app.postEvent_atStart(&e, true);
        }
    }
    pub(super) fn resize(to: f32) {
        DispatchQueue::main().exec_async(move || {
            // Salinannya diambil dulu, supaya VIEW tidak sedang dipinjam saat isinya digambar ulang.
            if let Some(view) = VIEW.with(|v| v.borrow().clone()) {
                view.set_ui_scale(to);
            }
        });
    }
    pub(super) fn open(options: AppOptions) -> Result<Rc<AppView>, String> {
        Ok(AppView::new(MainThreadMarker::new().ok_or("the window must be opened from the main thread")?, options))
    }

    /// Bilah menu. Menu Edit dan Window yang baku ditambahkan nsh.
    pub(super) fn menu() {
        let role = MenuItem::role;
        let line = MenuItem::separator;
        // Tombol perbesarannya sudah didengar halaman, tapi menu didahulukan macOS, jadi hanya salah satu yang bekerja.
        let size = |name: &str, key: &str, by: i32| MenuItem::new(name).shortcut(key).on_select(move || zoom(by));
        set_application_menu(vec![
            MenuItem::submenu("Tilik", [role(MenuRole::About), line(), role(MenuRole::Hide), role(MenuRole::HideOthers), role(MenuRole::ShowAll), line(), role(MenuRole::Quit)]),
            MenuItem::submenu("Edit", [role(MenuRole::Undo), role(MenuRole::Redo), line(), role(MenuRole::Cut), role(MenuRole::Copy), role(MenuRole::Paste), role(MenuRole::SelectAll)]),
            MenuItem::submenu("View", [size("Zoom In", "mod+=", 1), size("Zoom Out", "mod+-", -1), size("Actual Size", "mod+0", 0), line(), role(MenuRole::ToggleFullScreen)]),
            MenuItem::submenu("Window", [role(MenuRole::Minimize), role(MenuRole::Zoom), line(), role(MenuRole::Close)]),
        ]);
    }

    /// Jendela yang bisa dipakai, bukan keterangan atau pilihan yang melayang.
    fn real(w: &NSWindow) -> bool {
        w.canBecomeMainWindow()
    }

    define_class!(
        // SAFETY: NSObject tidak punya syarat untuk turunannya, dan kelas ini tidak punya Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "TilikDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl NSApplicationDelegate for Delegate {
            /// Quit di menu, di Dock, atau saat komputernya dimatikan.
            #[unsafe(method(applicationShouldTerminate:))]
            fn should_terminate(&self, _app: &NSApplication) -> NSApplicationTerminateReply {
                if HELD.load(Ordering::Relaxed) {
                    crate::tell(Order::Ask);
                } else {
                    allow();
                    end();
                }
                // Prosesnya berakhir sendiri setelah mesin Tilik beres-beres, bukan dihentikan AppKit di tengah jalan.
                NSApplicationTerminateReply::TerminateCancel
            }

            #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
            fn after_last_window(&self, _app: &NSApplication) -> bool {
                false
            }

            #[unsafe(method(application:openURLs:))]
            fn open_urls(&self, _app: &NSApplication, urls: &NSArray<NSURL>) {
                for link in urls.iter().filter_map(|u| u.absoluteString()) {
                    if let Some(f) = LINK.get() {
                        f(&link.to_string());
                    }
                }
            }
        }

        impl Delegate {
            #[unsafe(method(windowClosed:))]
            fn window_closed(&self, n: &NSNotification) {
                if !n.object().and_then(|w| w.downcast::<NSWindow>().ok()).is_some_and(|w| real(&w)) {
                    return;
                }
                // Jendelanya baru benar-benar hilang setelah pemberitahuan ini selesai.
                DispatchQueue::main().exec_async(|| {
                    let Some(app) = MainThreadMarker::new().map(NSApplication::sharedApplication) else { return };
                    if !app.windows().iter().any(|w| real(&w) && (w.isVisible() || w.isMiniaturized() || app.isHidden())) {
                        end();
                    }
                });
            }
        }
    );

    /// Jawab permintaan berhenti dari sistem bahwa Tilik setuju. Tanpa ini `TerminateCancel` membatalkan logout.
    fn allow() {
        // SAFETY: fungsi baku Foundation di utas utama. Nomor penundaannya dipakai tepat sekali, dan hanya kalau ada.
        unsafe {
            let events: Option<Retained<AnyObject>> = msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
            let Some(events) = events else { return };
            let now: Option<Retained<AnyObject>> = msg_send![&*events, currentAppleEvent];
            if now.is_some() {
                let id: *const Suspended = msg_send![&*events, suspendCurrentAppleEvent];
                if !id.is_null() {
                    let _: () = msg_send![&*events, resumeWithSuspensionID: id];
                }
            }
        }
    }
    /// `struct __NSAppleEventManagerSuspension` milik Foundation. Isinya tidak pernah dibaca.
    #[repr(C)]
    struct Suspended([u8; 0]);
    // SAFETY: bentuknya sama dengan yang tertulis di NSAppleEventManager.h.
    unsafe impl crate::platform::objc2::RefEncode for Suspended {
        const ENCODING_REF: crate::platform::objc2::Encoding = crate::platform::objc2::Encoding::Pointer(&crate::platform::objc2::Encoding::Struct("__NSAppleEventManagerSuspension", &[]));
    }

    /// Jendelanya harus di utas utama, dan utas itu dipakai sampai jendela terakhir ditutup.
    pub(super) fn stay(make: impl FnOnce() -> Result<Rc<AppView>, String>) -> Result<(), String> {
        let main = MainThreadMarker::new().ok_or("the window must be opened from the main thread")?;
        let app = NSApplication::sharedApplication(main);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        // SAFETY: init milik NSObject.
        let ours: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(main), init] };
        app.setDelegate(Some(ProtocolObject::from_ref(&*ours)));
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: `windowClosed:` ada di kelas ini dan menerima satu NSNotification. Pendengarnya dilepas di bawah.
        unsafe { center.addObserver_selector_name_object(&ours, sel!(windowClosed:), Some(NSWindowWillCloseNotification), None) };
        let out = make().map(|view| {
            VIEW.set(Some(view.clone()));
            app.run();
            VIEW.take();
            view.stop();
        });
        // SAFETY: pasangan addObserver di atas.
        unsafe { center.removeObserver(&ours) };
        app.setDelegate(None);
        out
    }
}

#[cfg(target_os = "linux")]
pub use lin::*;
#[cfg(target_os = "linux")]
mod lin {
    use super::*;
    use gtk::glib;
    use gtk::prelude::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    thread_local! { static VIEW: RefCell<Option<(Rc<AppView>, glib::MainLoop)>> = const { RefCell::new(None) }; }
    fn with(f: impl FnOnce(&AppView, &glib::MainLoop) + Send + 'static) {
        glib::MainContext::default().invoke(move || VIEW.with(|v| if let Some((view, end)) = &*v.borrow() {
            f(view, end)
        }));
    }
    pub fn close() {
        with(|_, end| end.quit());
    }
    pub(super) fn resize(to: f32) {
        with(move |view, _| view.set_ui_scale(to));
    }
    pub(super) fn open(options: AppOptions) -> Result<Rc<AppView>, String> {
        crate::late::load()?;
        // Dengan penggerak NVIDIA, penggambar Vulkan milik GTK jauh lebih berat daripada yang ini.
        if std::env::var_os("GSK_RENDERER").is_none() && Path::new("/proc/driver/nvidia/version").exists() {
            // SAFETY: dipanggil sebelum GTK dinyalakan. Utas lain tidak membaca variabel ini.
            unsafe { std::env::set_var("GSK_RENDERER", "ngl") };
        }
        // Harus sama dengan nama di tools/package/linux/install.sh, supaya jendelanya dikenali sebagai Tilik di menu dan di bilah tugas.
        glib::set_prgname(Some("tilik"));
        glib::set_application_name("Tilik");
        gtk::init().map_err(|_| "there is no display")?;
        icon(options.data_dir.as_deref());
        Ok(AppView::new(options))
    }
    /// Ikon jendelanya, juga kalau Tilik belum dipasang ke menu. GTK hanya mau mencarinya di sebuah folder.
    fn icon(dir: Option<&Path>) {
        if let (Some(dir), Some(screen)) = (dir, gtk::gdk::Display::default()) {
            let all = dir.join("icons");
            let at = all.join("hicolor/128x128/apps");
            if std::fs::create_dir_all(&at).is_ok() && std::fs::write(at.join("tilik.png"), include_bytes!("../../assets/tilik-window.png")).is_ok() {
                gtk::IconTheme::for_display(&screen).add_search_path(all);
            }
        }
        gtk::Window::set_default_icon_name("tilik");
    }
    pub(super) fn stay(make: impl FnOnce() -> Result<Rc<AppView>, String>) -> Result<(), String> {
        let (view, end) = (make()?, glib::MainLoop::new(None, false));
        VIEW.set(Some((view.clone(), end.clone())));
        let done = end.clone();
        gtk::Window::toplevels().connect_items_changed(move |all, _, _, _| if all.n_items() == 0 {
            done.quit();
        });
        end.run();
        VIEW.take();
        view.stop();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_moves_in_steps_and_stops_at_the_ends() {
        assert_eq!([step(1.0, 1), step(1.1, 1), step(1.25, -1), step(1.25, 0)], [1.1, 1.25, 1.1, 1.0]);
        assert_eq!([step(2.0, 1), step(0.5, -1)], [2.0, 0.5]);
        // Berkas yang rusak atau dari luar batas tidak membuat jendelanya tidak terbaca.
        let f = std::env::temp_dir().join(format!("tilik-zoom-{}", std::process::id()));
        let read = |t: &str| {
            std::fs::write(&f, t).unwrap();
            kept(&f)
        };
        assert_eq!([read("1.25"), read("90"), read("NaN"), read("?")], [1.25, 2.0, 1.0, 1.0]);
        std::fs::remove_file(&f).unwrap();
        assert_eq!(kept(&f), 1.0);
    }
}
