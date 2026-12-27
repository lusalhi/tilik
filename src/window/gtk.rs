//! Jendela Linux lewat GTK 3 dan WebKitGTK. Pustakanya dicari saat berjalan, bukan saat dirangkai,
//! supaya satu berkas Tilik tetap jalan di sistem yang tidak memilikinya.
use super::{CLOSING, Cmd, MIN, Plan, Shape, outside};
use libloading::os::unix::{Library, RTLD_GLOBAL, RTLD_NOW, Symbol};
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_double, c_int, c_uint, c_ulong, c_void};
use std::ptr::null_mut;

type Obj = *mut c_void;
type Any = unsafe extern "C" fn();

/// Kumpulan fungsi C yang dipakai. Semuanya wajib ada, kalau tidak jendela tidak dibuka.
macro_rules! api {
    ($($lib:ident { $($name:ident($($a:ty),*) $(-> $r:ty)?;)* })*) => {
        struct Api { $($($name: Symbol<unsafe extern "C" fn($($a),*) $(-> $r)?>,)*)* }
        impl Api {
            fn load(gtk: &Library, web: &Library) -> Result<Api, String> {
                // SAFETY: tanda tangan di bawah disalin dari tajuk resmi GTK 3, GLib, dan WebKitGTK.
                unsafe { Ok(Api { $($($name: api!(@$lib gtk web).get(concat!(stringify!($name), "\0").as_bytes()).map_err(|e| e.to_string())?,)*)* }) }
            }
        }
    };
    (@gtk $g:ident $w:ident) => { $g };
    (@web $g:ident $w:ident) => { $w };
}

api! {
    gtk {
        gtk_init_check(*mut c_int, *mut *mut *mut c_char) -> c_int;
        gtk_main();
        gtk_main_quit();
        gtk_window_new(c_int) -> Obj;
        gtk_window_set_title(Obj, *const c_char);
        gtk_window_set_default_size(Obj, c_int, c_int);
        gtk_window_set_position(Obj, c_int);
        gtk_window_set_icon_from_file(Obj, *const c_char, *mut Obj) -> c_int;
        gtk_window_set_default_icon_name(*const c_char);
        gtk_window_maximize(Obj);
        gtk_window_fullscreen(Obj);
        gtk_window_unfullscreen(Obj);
        gtk_window_is_maximized(Obj) -> c_int;
        gtk_window_get_size(Obj, *mut c_int, *mut c_int);
        gtk_window_present_with_time(Obj, u32);
        gtk_window_deiconify(Obj);
        gtk_widget_set_size_request(Obj, c_int, c_int);
        gtk_widget_show(Obj);
        gtk_widget_hide(Obj);
        gtk_widget_grab_focus(Obj);
        gtk_widget_destroy(Obj);
        gtk_container_add(Obj, Obj);
        gtk_settings_get_default() -> Obj;
        g_signal_connect_data(Obj, *const c_char, Any, *mut c_void, *mut c_void, c_uint) -> c_ulong;
        g_object_get_property(Obj, *const c_char, *mut Value);
        g_object_set_property(Obj, *const c_char, *const Value);
        g_value_init(*mut Value, usize) -> *mut Value;
        g_value_set_boolean(*mut Value, c_int);
        g_value_get_boolean(*const Value) -> c_int;
        g_idle_add_full(c_int, unsafe extern "C" fn(*mut c_void) -> c_int, *mut c_void, *mut c_void) -> c_uint;
        g_set_prgname(*const c_char);
        g_set_application_name(*const c_char);
        g_get_monotonic_time() -> i64;
    }
    web {
        webkit_web_context_new_with_website_data_manager(Obj) -> Obj;
        webkit_web_view_new_with_context(Obj) -> Obj;
        webkit_web_view_load_uri(Obj, *const c_char);
        webkit_web_view_get_title(Obj) -> *const c_char;
        webkit_web_view_get_uri(Obj) -> *const c_char;
        webkit_web_view_set_zoom_level(Obj, c_double);
        webkit_web_view_run_javascript(Obj, *const c_char, Obj, *mut c_void, *mut c_void);
        webkit_web_view_get_settings(Obj) -> Obj;
        webkit_settings_set_enable_back_forward_navigation_gestures(Obj, c_int);
        webkit_settings_set_javascript_can_access_clipboard(Obj, c_int);
        webkit_settings_set_javascript_can_open_windows_automatically(Obj, c_int);
        webkit_navigation_policy_decision_get_navigation_action(Obj) -> Obj;
        webkit_navigation_action_get_request(Obj) -> Obj;
        webkit_uri_request_get_uri(Obj) -> *const c_char;
        webkit_policy_decision_ignore(Obj);
        webkit_policy_decision_use(Obj);
    }
}

/// GValue: penanda jenis lalu dua isi 64 bit.
#[repr(C)]
#[derive(Default)]
struct Value {
    kind: usize,
    data: [u64; 2],
}
const G_TYPE_BOOLEAN: usize = 5 << 2;

struct Ui {
    api: Api,
    plan: Plan,
    win: Obj,
    view: Obj,
    shape: Shape,
    system_dark: bool,
    shown: bool,
    /// Memenuhi layar, jadi ukurannya tidak diingat.
    full: bool,
    gone: bool,
}

thread_local!(static UI: RefCell<Option<Ui>> = const { RefCell::new(None) });

/// Pinjam jendela sebentar. Fungsi GTK yang bisa memanggil balik ke sini tidak boleh dipanggil di dalamnya.
fn ui<T>(f: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    UI.with(|u| u.try_borrow_mut().ok().and_then(|mut u| u.as_mut().map(f)))
}

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

unsafe fn text(p: *const c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

fn library(names: &[&str]) -> Result<Library, String> {
    // SAFETY: pustaka sistem yang namanya tetap, tanpa kode mula yang mengganggu proses ini.
    names.iter().find_map(|n| unsafe { Library::open(Some(*n), RTLD_NOW | RTLD_GLOBAL) }.ok()).ok_or_else(|| format!("{} was not found", names[0]))
}

unsafe extern "C" fn on_delete(_: Obj, _: Obj, _: *mut c_void) -> c_int {
    handle(Cmd::Ask);
    1
}

/// Halaman ditanya dulu. Jendela baru hilang setelah ia menjawab atau diam terlalu lama.
fn ask() {
    if let Some((run, view, remote)) = ui(|u| (*u.api.webkit_web_view_run_javascript, u.view, u.plan.remote.clone())) {
        remote.closing();
        unsafe { run(view, c(CLOSING).as_ptr(), null_mut(), null_mut(), null_mut()) };
    }
}

/// Yang menentukan memenuhi layar atau tidak adalah pengelola jendelanya, jadi keadaannya dicatat dari sini.
unsafe extern "C" fn on_state(_: Obj, event: Obj, _: *mut c_void) -> c_int {
    /// GdkEventWindowState.
    #[repr(C)]
    struct State {
        kind: c_int,
        window: Obj,
        sent: i8,
        changed: c_uint,
        now: c_uint,
    }
    const FULLSCREEN: c_uint = 1 << 4;
    // SAFETY: sinyal ini selalu membawa peristiwa dengan susunan itu.
    let on = unsafe { (*event.cast::<State>()).now } & FULLSCREEN != 0;
    ui(|u| u.full = on);
    0
}

unsafe extern "C" fn on_title(_: Obj, _: Obj, _: *mut c_void) {
    if let Some((set, win, t)) = ui(|u| (*u.api.gtk_window_set_title, u.win, unsafe { text((u.api.webkit_web_view_get_title)(u.view)) })) {
        unsafe { set(win, c(if t.is_empty() { "Tilik" } else { &t }).as_ptr()) };
    }
}

unsafe extern "C" fn on_load(_: Obj, event: c_int, _: *mut c_void) {
    const FINISHED: c_int = 3;
    if event == FINISHED {
        handle(Cmd::Show);
    }
}

/// Alamat luar dibuka di browser, begitu juga semua permintaan jendela baru.
unsafe extern "C" fn on_decide(_: Obj, decision: Obj, kind: c_int, _: *mut c_void) -> c_int {
    const NEW_WINDOW: c_int = 1;
    const RESPONSE: c_int = 2;
    if kind == RESPONSE {
        return 0;
    }
    let Some((ignore, allow, to, ours)) = ui(|u| unsafe {
        let a = &u.api;
        let to = text((a.webkit_uri_request_get_uri)((a.webkit_navigation_action_get_request)((a.webkit_navigation_policy_decision_get_navigation_action)(decision))));
        let ours = u.plan.ours(&to);
        (*a.webkit_policy_decision_ignore, *a.webkit_policy_decision_use, to, ours)
    }) else {
        return 0;
    };
    unsafe {
        if kind != NEW_WINDOW && ours {
            allow(decision);
        } else {
            ignore(decision);
            outside(&to);
        }
    }
    1
}

/// `window.open` tidak lewat `on_decide`. Alamatnya selalu dibuka di browser, dan jendela barunya tidak pernah dibuat.
unsafe extern "C" fn on_create(_: Obj, action: Obj, _: *mut c_void) -> Obj {
    if let Some(to) = ui(|u| unsafe { text((u.api.webkit_uri_request_get_uri)((u.api.webkit_navigation_action_get_request)(action))) }) {
        outside(&to);
    }
    null_mut()
}

/// Mesin halamannya mati mendadak: muat ulang sekali lagi dari halaman terakhir.
unsafe extern "C" fn on_crash(_: Obj, _: c_int, _: *mut c_void) {
    if let Some((load, view, url)) = ui(|u| {
        let at = unsafe { text((u.api.webkit_web_view_get_uri)(u.view)) };
        (*u.api.webkit_web_view_load_uri, u.view, if u.plan.ours(&at) { at } else { u.plan.start().unwrap_or(at) })
    }) {
        unsafe { load(view, c(&url).as_ptr()) };
    }
}

unsafe extern "C" fn idle(data: *mut c_void) -> c_int {
    // SAFETY: datanya selalu Box<Cmd> yang dilepas di `link`, dan hanya dijalankan sekali.
    handle(*unsafe { Box::from_raw(data.cast::<Cmd>()) });
    0
}

fn handle(cmd: Cmd) {
    match cmd {
        Cmd::Focus | Cmd::Show => {
            let Some((present, deiconify, show, focus, now, win, view, first)) = ui(|u| {
                let first = !std::mem::replace(&mut u.shown, true);
                let a = &u.api;
                (*a.gtk_window_present_with_time, *a.gtk_window_deiconify, *a.gtk_widget_show, *a.gtk_widget_grab_focus, unsafe { (a.g_get_monotonic_time)() / 1000 }, u.win, u.view, first)
            }) else {
                return;
            };
            if first || matches!(cmd, Cmd::Focus) {
                unsafe {
                    show(win);
                    deiconify(win);
                    present(win, now as u32);
                    if first {
                        focus(view);
                    }
                }
            }
        }
        Cmd::Zoom(s) => {
            ui(|u| {
                let z = u.shape.step(s);
                unsafe { (u.api.webkit_web_view_set_zoom_level)(u.view, z) };
                u.shape.save(&u.plan.dir);
            });
        }
        Cmd::Full(on) => {
            // Dipanggil di luar `ui`, karena ubahan ukurannya bisa langsung memanggil balik ke sini.
            if let Some((go, win)) = ui(|u| (if on { *u.api.gtk_window_fullscreen } else { *u.api.gtk_window_unfullscreen }, u.win)) {
                unsafe { go(win) };
            }
        }
        Cmd::Dark(d) => {
            if let Some((set, gs, v)) = ui(|u| unsafe {
                let mut v = Value::default();
                (u.api.g_value_init)(&mut v, G_TYPE_BOOLEAN);
                (u.api.g_value_set_boolean)(&mut v, d.unwrap_or(u.system_dark) as c_int);
                (*u.api.g_object_set_property, (u.api.gtk_settings_get_default)(), v)
            }) && !gs.is_null()
            {
                unsafe { set(gs, c"gtk-application-prefer-dark-theme".as_ptr(), &v) };
            }
        }
        Cmd::Ask => ask(),
        Cmd::Exit => {
            let quit = ui(|u| {
                if std::mem::replace(&mut u.gone, true) {
                    return None;
                }
                let (mut w, mut h) = (0, 0);
                unsafe {
                    u.shape.maximized = (u.api.gtk_window_is_maximized)(u.win) != 0;
                    (u.api.gtk_window_get_size)(u.win, &mut w, &mut h);
                }
                if !u.shape.maximized && !u.full && w > 0 && h > 0 {
                    (u.shape.width, u.shape.height) = (w as f64, h as f64);
                }
                u.shape.save(&u.plan.dir);
                Some((*u.api.gtk_widget_hide, *u.api.gtk_main_quit, u.win))
            });
            if let Some(Some((hide, quit, win))) = quit {
                unsafe {
                    hide(win);
                    quit();
                }
            }
        }
    }
}

/// GNOME menyimpan pilihan gelap di luar tema GTK 3, jadi ditanya langsung.
fn desktop_is_dark() -> bool {
    let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "color-scheme"]).output();
    out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("prefer-dark"))
}

pub fn run(plan: Plan) -> Result<(), String> {
    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return Err("no display".into());
    }
    // Penggambar baru WebKit sering menghasilkan jendela kosong dengan penggerak NVIDIA.
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() && std::path::Path::new("/proc/driver/nvidia/version").exists() {
        // SAFETY: dipanggil sebelum GTK dan WebKit dimuat. Utas lain tidak membaca variabel ini.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
    let web = library(&["libwebkit2gtk-4.1.so.0", "libwebkit2gtk-4.0.so.37"])?;
    let gtk = library(&["libgtk-3.so.0"])?;
    let api = Api::load(&gtk, &web)?;
    let shape = Shape::load(&plan.dir);
    let remote = plan.remote.clone();
    let dark = plan.dark;
    // SAFETY: semua dipanggil dari utas utama setelah gtk_init_check berhasil, dan objeknya hidup sampai program selesai.
    unsafe {
        (api.g_set_prgname)(c"tilik".as_ptr());
        (api.g_set_application_name)(c"Tilik".as_ptr());
        if (api.gtk_init_check)(null_mut(), null_mut()) == 0 {
            return Err("no display".into());
        }
        let mut v = Value::default();
        (api.g_value_init)(&mut v, G_TYPE_BOOLEAN);
        let gs = (api.gtk_settings_get_default)();
        if !gs.is_null() {
            (api.g_object_get_property)(gs, c"gtk-application-prefer-dark-theme".as_ptr(), &mut v);
        }
        let system_dark = (api.g_value_get_boolean)(&v) != 0 || desktop_is_dark();

        let (data, cache) = (c(&plan.dir.join("webview").to_string_lossy()), c(&plan.dir.join("webview/cache").to_string_lossy()));
        // Fungsi ini menerima pasangan nama dan nilai yang ditutup nol.
        let make: Symbol<unsafe extern "C" fn(*const c_char, ...) -> Obj> = web.get(b"webkit_website_data_manager_new\0").map_err(|e| e.to_string())?;
        let store = make(c"base-data-directory".as_ptr(), data.as_ptr(), c"base-cache-directory".as_ptr(), cache.as_ptr(), std::ptr::null::<c_char>());
        let view = (api.webkit_web_view_new_with_context)((api.webkit_web_context_new_with_website_data_manager)(store));
        let st = (api.webkit_web_view_get_settings)(view);
        (api.webkit_settings_set_enable_back_forward_navigation_gestures)(st, 1);
        (api.webkit_settings_set_javascript_can_access_clipboard)(st, 1);
        // Jendela baru tidak pernah benar-benar dibuka: `on_create` meneruskan alamatnya ke browser.
        (api.webkit_settings_set_javascript_can_open_windows_automatically)(st, 1);
        (api.webkit_web_view_set_zoom_level)(view, shape.zoom);
        (api.gtk_widget_set_size_request)(view, MIN.0 as c_int, MIN.1 as c_int);

        let win = (api.gtk_window_new)(0);
        (api.gtk_window_set_title)(win, c"Tilik".as_ptr());
        (api.gtk_window_set_default_size)(win, shape.width as c_int, shape.height as c_int);
        (api.gtk_window_set_position)(win, 1);
        (api.gtk_window_set_default_icon_name)(c"tilik".as_ptr());
        let icon = plan.dir.join("webview/tilik.png");
        if std::fs::create_dir_all(plan.dir.join("webview")).is_ok() && std::fs::write(&icon, include_bytes!("../../assets/tilik-window.png")).is_ok() {
            (api.gtk_window_set_icon_from_file)(win, c(&icon.to_string_lossy()).as_ptr(), null_mut());
        }
        if shape.maximized {
            (api.gtk_window_maximize)(win);
        }
        (api.gtk_container_add)(win, view);
        (api.gtk_widget_show)(view);

        let on = |o: Obj, name: &CStr, f: Any| (api.g_signal_connect_data)(o, name.as_ptr(), f, null_mut(), null_mut(), 0);
        type Cb3 = unsafe extern "C" fn(Obj, Obj, *mut c_void);
        type Cb3o = unsafe extern "C" fn(Obj, Obj, *mut c_void) -> Obj;
        type Cb3i = unsafe extern "C" fn(Obj, Obj, *mut c_void) -> c_int;
        type Cb3e = unsafe extern "C" fn(Obj, c_int, *mut c_void);
        type Cb4i = unsafe extern "C" fn(Obj, Obj, c_int, *mut c_void) -> c_int;
        on(win, c"delete-event", std::mem::transmute::<Cb3i, Any>(on_delete));
        on(win, c"window-state-event", std::mem::transmute::<Cb3i, Any>(on_state));
        on(view, c"notify::title", std::mem::transmute::<Cb3, Any>(on_title));
        on(view, c"load-changed", std::mem::transmute::<Cb3e, Any>(on_load));
        on(view, c"decide-policy", std::mem::transmute::<Cb4i, Any>(on_decide));
        on(view, c"create", std::mem::transmute::<Cb3o, Any>(on_create));
        on(view, c"web-process-terminated", std::mem::transmute::<Cb3e, Any>(on_crash));

        let (add, load, main, destroy, start) = (*api.g_idle_add_full, *api.webkit_web_view_load_uri, *api.gtk_main, *api.gtk_widget_destroy, c(&plan.start()?));
        UI.with(|u| *u.borrow_mut() = Some(Ui { api, plan, win, view, shape, system_dark, shown: false, full: false, gone: false }));
        remote.link(Some(Box::new(move |cmd| {
            add(0, idle, Box::into_raw(Box::new(cmd)).cast(), null_mut());
        })));
        if dark.is_some() || system_dark {
            handle(Cmd::Dark(dark));
        }
        load(view, start.as_ptr());
        remote.show_later();
        main();
        remote.link(None);
        UI.with(|u| u.borrow_mut().take());
        destroy(win);
    }
    // GTK tidak bisa dilepas dari memori dengan aman.
    std::mem::forget((gtk, web));
    Ok(())
}
