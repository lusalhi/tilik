//! Jendela Windows (WebView2) dan macOS (WKWebView) lewat tao dan wry.
use super::{CLOSING, Cmd, MIN, Plan, Shape, outside};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder};
use tao::platform::run_return::EventLoopExtRunReturn;
use tao::window::{Theme, Window, WindowBuilder};
use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebView, WebViewBuilder};

fn theme(dark: Option<bool>) -> Option<Theme> {
    dark.map(|d| if d { Theme::Dark } else { Theme::Light })
}

/// Ukuran yang muat di layar, dan letaknya di tengah.
fn window(el: &EventLoop<Cmd>, plan: &Plan, shape: &Shape) -> Result<Window, String> {
    let (mut w, mut h) = (shape.width, shape.height);
    let mut b = WindowBuilder::new().with_title("Tilik").with_visible(false).with_min_inner_size(LogicalSize::new(MIN.0, MIN.1)).with_theme(theme(plan.dark));
    if let Some(m) = el.primary_monitor() {
        let (k, size, at) = (m.scale_factor(), m.size().to_logical::<f64>(m.scale_factor()), m.position().to_logical::<f64>(m.scale_factor()));
        if k > 0.0 && size.width > 0.0 {
            // Sisakan ruang untuk bilah tugas dan bilah judul.
            (w, h) = (w.min(size.width - 40.0).max(MIN.0), h.min(size.height - 110.0).max(MIN.1));
            b = b.with_position(LogicalPosition::new(at.x + (size.width - w) / 2.0, at.y + ((size.height - h) / 2.0 - 25.0).max(0.0)));
        }
    }
    b = b.with_inner_size(LogicalSize::new(w, h)).with_maximized(shape.maximized);
    #[cfg(windows)]
    {
        use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows};
        // Ikon kecil di bilah judul, ikon besar di bilah tugas dan Alt+Tab.
        let icon = |px: u32| tao::window::Icon::from_resource(1, Some(tao::dpi::PhysicalSize::new(px, px))).ok();
        b = b.with_window_icon(icon(32)).with_taskbar_icon(icon(256).or_else(|| icon(48)));
    }
    b.build(el).map_err(|e| e.to_string())
}

fn webview(win: &Rc<Window>, ctx: &mut WebContext, plan: Rc<Plan>) -> Result<WebView, String> {
    let dark = plan.dark.unwrap_or(win.theme() == Theme::Dark);
    let (ours, titled, ready) = (plan.clone(), win.clone(), plan.remote.clone());
    WebViewBuilder::new_with_web_context(ctx)
        .with_url(plan.start())
        // Warna dasar halaman, supaya jendela tidak berkedip putih.
        .with_background_color(if dark { (20, 22, 24, 255) } else { (243, 245, 246, 255) })
        .with_devtools(cfg!(debug_assertions))
        .with_clipboard(true)
        .with_hotkeys_zoom(false)
        .with_accept_first_mouse(true)
        .with_back_forward_navigation_gestures(true)
        .with_navigation_handler(move |to| {
            let ok = ours.ours(&to);
            if !ok {
                outside(&to);
            }
            ok
        })
        .with_new_window_req_handler(|to, _| {
            outside(&to);
            NewWindowResponse::Deny
        })
        .with_document_title_changed_handler(move |t| titled.set_title(if t.is_empty() { "Tilik" } else { &t }))
        .with_on_page_load_handler(move |e, _| {
            if matches!(e, PageLoadEvent::Finished) {
                ready.send(Cmd::Show);
            }
        })
        .build(win.as_ref())
        .map_err(|e| e.to_string())
}

pub fn run(plan: Plan) -> Result<(), String> {
    #[cfg(windows)]
    crate::desk::load_webview2(&plan.dir)?;
    let mut el: EventLoop<Cmd> = EventLoopBuilder::with_user_event().build();
    let (mut shape, plan) = (Shape::load(&plan.dir), Rc::new(plan));
    let win = Rc::new(window(&el, &plan, &shape)?);
    let proxy = el.create_proxy();
    let remote = plan.remote.clone();
    #[cfg(target_os = "macos")]
    let _menu = menu::install(remote.clone());
    remote.link(Some(Box::new(move |c| {
        let _ = proxy.send_event(c);
    })));
    let mut ctx = WebContext::new(Some(plan.dir.join("webview")));
    let made = Arc::new(AtomicBool::new(false));
    std::thread::spawn({
        let (made, url) = (made.clone(), plan.url.clone());
        move || {
            std::thread::sleep(Duration::from_secs(20));
            // Mesin webnya macet saat dibuka. Lebih baik tampil di browser daripada tidak muncul apa-apa.
            if !made.load(Ordering::Relaxed) {
                outside(&url);
            }
        }
    });
    let view = webview(&win, &mut ctx, plan.clone());
    made.store(true, Ordering::Relaxed);
    let view = view?;
    if shape.zoom != 1.0 {
        let _ = view.zoom(shape.zoom);
    }
    remote.show_later();

    let mut shown = false;
    let close = |view: &WebView| {
        remote.closing();
        let _ = view.evaluate_script(CLOSING);
    };
    el.run_return(|e, _, flow| {
        *flow = ControlFlow::Wait;
        let mut keep = || {
            shape.maximized = win.is_maximized();
            let s = win.inner_size().to_logical::<f64>(win.scale_factor());
            if !shape.maximized && !win.is_minimized() && win.fullscreen().is_none() && s.width >= MIN.0 && s.height >= MIN.1 {
                (shape.width, shape.height) = (s.width, s.height);
            }
            shape.save(&plan.dir);
        };
        match e {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => close(&view),
            Event::WindowEvent { event: WindowEvent::Focused(true), .. } => {
                let _ = view.focus();
            }
            Event::UserEvent(c) => match c {
                Cmd::Show | Cmd::Focus => {
                    if !std::mem::replace(&mut shown, true) || matches!(c, Cmd::Focus) {
                        win.set_visible(true);
                        win.set_minimized(false);
                        win.set_focus();
                        let _ = view.focus();
                    }
                }
                Cmd::Zoom(s) => {
                    let _ = view.zoom(shape.step(s));
                    shape.save(&plan.dir);
                }
                Cmd::Dark(d) => win.set_theme(theme(d)),
                Cmd::Ask => close(&view),
                Cmd::Exit => {
                    keep();
                    win.set_visible(false);
                    *flow = ControlFlow::Exit;
                }
            },
            // Ikon di Dock diklik saat Tilik sudah berjalan.
            Event::Reopen { .. } => {
                remote.send(Cmd::Focus);
            }
            _ => {}
        }
    });
    Ok(())
}

/// Bilah menu macOS. Tanpa menu Edit, tombol salin dan tempel tidak bekerja di dalam halaman.
#[cfg(target_os = "macos")]
mod menu {
    use super::Cmd;
    use crate::window::{Remote, Step};
    use muda::accelerator::{Accelerator, CMD_OR_CTRL, Code};
    use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem as P, Submenu};
    use std::sync::Arc;

    pub fn install(remote: Arc<Remote>) -> Option<Menu> {
        let key = |c| Some(Accelerator::new(CMD_OR_CTRL, c));
        let item = |id: &str, text: &str, k| MenuItem::with_id(id, text, true, k);
        let app = Submenu::with_items("Tilik", true, &[&P::hide(None), &P::hide_others(None), &P::show_all(None), &P::separator(), &item("quit", "Quit Tilik", key(Code::KeyQ))]).ok()?;
        let edit = Submenu::with_items("Edit", true, &[&P::undo(None), &P::redo(None), &P::separator(), &P::cut(None), &P::copy(None), &P::paste(None), &P::select_all(None)]).ok()?;
        let view = Submenu::with_items("View", true, &[&item("in", "Zoom In", key(Code::Equal)), &item("out", "Zoom Out", key(Code::Minus)), &item("reset", "Actual Size", key(Code::Digit0)), &P::separator(), &P::fullscreen(None)]).ok()?;
        let window = Submenu::with_items("Window", true, &[&P::minimize(None), &item("close", "Close", key(Code::KeyW))]).ok()?;
        let bar = Menu::with_items(&[&app, &edit, &view, &window]).ok()?;
        bar.init_for_nsapp();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            let c = match e.id().as_ref() {
                "in" => Cmd::Zoom(Step::In),
                "out" => Cmd::Zoom(Step::Out),
                "reset" => Cmd::Zoom(Step::Reset),
                "quit" | "close" => Cmd::Ask,
                _ => return,
            };
            remote.send(c);
        })));
        Some(bar)
    }
}
