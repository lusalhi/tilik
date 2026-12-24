//! Jendela percobaan yang tersambung ke mesin yang sudah berjalan: cargo run --example jendela -- 7373
fn main() {
    let port = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(7373);
    if let Err(e) = tilik_native::open(port, std::env::args().nth(2).map(Into::into)) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
