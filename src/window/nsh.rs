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
