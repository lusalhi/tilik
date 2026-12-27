//! Jendela percobaan yang tersambung ke mesin yang sudah berjalan: cargo run --example jendela -- <folder data Tilik> [<folder jendela>]
fn main() {
    let mut args = std::env::args_os().skip(1).map(std::path::PathBuf::from);
    let data = args.next().expect("sebutkan folder data Tilik yang sedang berjalan");
    let read = |name: &str| std::fs::read_to_string(data.join(name)).expect("Tilik tidak sedang berjalan dengan folder ini");
    if let Err(e) = tilik_native::open(read("tilik.port").trim().parse().expect("port"), &read("tilik.key"), args.next()) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
