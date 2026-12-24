//! Jendela yang digambar langsung oleh sistem, tanpa mesin web. Isinya ada di folder native/.
use super::{Cmd, Plan};
use tilik_native::Order;

/// Di Windows, nsh mengakhiri seluruh program saat jendelanya ditutup, jadi fungsi ini tidak pernah kembali.
pub fn run(plan: Plan) -> Result<(), String> {
    let (to, orders) = std::sync::mpsc::channel();
    plan.remote.link(Some(Box::new(move |c| {
        let _ = match c {
            Cmd::Focus => to.send(Order::Focus),
            Cmd::Dark(d) => to.send(Order::Dark(d)),
            Cmd::Exit => to.send(Order::Exit),
            _ => Ok(()),
        };
    })));
    tilik_native::open(plan.port, Some(plan.dir.join("window")), orders)
}
