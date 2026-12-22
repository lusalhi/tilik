# Tilik

A data analytics app that runs on your own computer: connect a database or upload a file, build questions, then put them on dashboards. One program file, in its own window. No Java, Node, Docker, or sign-up.

It works in the spirit of BI tools like Metabase. The code, look, name, and sample data are original.

## Run

```bash
cargo run --release
```

Tilik opens in its own window. The first time, it creates made-up sample data for a coffee shop, so there is something to look at right away. Other options are in `tilik --help`; `--browser` opens it in your browser instead.

| System | What the window uses |
|---|---|
| Windows | WebView2, part of Windows 11 and up-to-date Windows 10 |
| macOS | The system web engine (the one from Safari 16.2 or newer) |
| Linux | WebKitGTK, for example `libwebkit2gtk-4.1-0` on Ubuntu |

If that engine is missing, Tilik opens in your browser. Everything works there too.

Tilik only listens on `127.0.0.1` and refuses requests that don't come from its own page. Every query runs as a read-only query. There is no login: anyone who uses the computer can open Tilik. Database passwords are saved in the data folder without encryption.

## Folders

| Folder | Contents |
|---|---|
| `src/` | Engine: API (axum), SQL builder, database connections, import, export |
| `src/window/` | The app window: `gtk.rs` for Linux, `native.rs` for Windows and macOS |
| `web/` | Interface: Preact + htm as plain ES modules, no build step |
| `vendor/` | WebView2 bindings and loader for Windows |
| `tools/vendor/` | Rebuilds `web/vendor` and `web/app/icons.js` |
| `tools/kemas/` | Icons, instructions, and packaging for Windows, macOS, and Linux |

Without `--release`, the contents of `web/` are read straight from the folder, so interface changes only need a reload.

## Test

```bash
cargo test
```

## Package

All three can be built from Linux. Linux and macOS need `cargo-zigbuild`, macOS also needs `rcodesign`, and Windows needs `mingw-w64`.

```bash
bash tools/kemas/bangun.sh
```

The results go to `dist/`.

## License

MIT or Apache 2.0, whichever you prefer: [LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE). Libraries inside Tilik keep their own licenses, listed in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
