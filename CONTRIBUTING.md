# Contributing

Bug reports and ideas are welcome in [Issues](https://github.com/lusalhi/tilik/issues). For a bug, please include your system, the Tilik version from `tilik --version`, and the steps that lead to it. Remove passwords and private data from screenshots first. Report security problems [in private](SECURITY.md) instead.

For a larger change, open an issue before you start, so we can agree on the direction. Run `cargo test` before you send a pull request. The app is in English, while most code comments are in Indonesian. Either language is fine in contributions.

Unless you say otherwise, any contribution you submit for inclusion in Tilik is licensed under both the [MIT license](LICENSE-MIT) and the [Apache License 2.0](LICENSE-APACHE), without additional terms.

## Build from source

You need a recent stable [Rust](https://rustup.rs), a C++ compiler and Python 3. Tilik is currently built with Rust 1.97. The first build takes several minutes, because DuckDB is compiled along with it.

```bash
git clone https://github.com/lusalhi/tilik.git
cd tilik
rustup target add wasm32-unknown-unknown
bash tools/package/page.sh
cargo run --release
```

`page.sh` builds the interface for browsers. On Windows, run it from Git Bash.

## Work on the interface

The interface is in `native/`, and the same code runs everywhere. While you work on it:

- **In the browser:** run `bash tools/package/page.sh quick`, which is much faster, then reload the page. Leave out `--release` when you run Tilik, so that it reads the new page straight from the folder.
- **In the window:** run Tilik again. On Linux the window needs GTK 4.14 or newer, for example `libgtk-4-1` on Ubuntu 24.04. Building it needs no GTK. If the linker reports an undefined GTK function, run `python3 tools/package/gtk.py`.

## Run the tests

```bash
cargo test
cargo test --manifest-path native/Cargo.toml
```

## How it is organized

| Folder | Contents |
| --- | --- |
| `src/` | The engine: web API (axum), import, export and storage |
| `src/query/` | Turns peeks and formulas into SQL |
| `src/drivers/` | PostgreSQL, MySQL, Oracle, SQLite and DuckDB connections |
| `src/slides/` | Writes slides to PowerPoint and PDF, and reads PowerPoint templates |
| `src/window/` | Opens the app window on Windows, macOS and Linux |
| `native/` | The interface, in Rust with nsh |
| `native/page/` | Turns the interface into a web page, for browsers and for the Linux window |
| `vendor/` | The Oracle driver with support for 11g added |
| `tools/` | Packaging, and checks that Tilik starts, installs and updates |
| `docs/` | The guide, and the images in the README |

## Build the packages

All three packages can be built on Linux.

| Package | Needs |
| --- | --- |
| Windows | `mingw-w64`, including `g++-mingw-w64-x86-64-posix`, and `nsis` for the installer |
| Linux | `cargo-zigbuild` |
| macOS | `cargo-zigbuild` and `rcodesign` |

```bash
bash tools/package/build.sh
```

The results go to `dist/`. To build only one, add `windows`, `linux` or `macos` to the command.

## Release a new version

Raise the number in the three `Cargo.toml` files, run `cargo update --workspace` next to each of them so that `Cargo.lock` follows, and write its notes in `CHANGES.md`. Tilik shows the same notes after the update. Once that is on `main`, start the **Release** workflow there from the Actions tab, with **Publish the release** on. It builds all three packages, tries them, publishes them, and copies them to the backup server for people whose network blocks GitHub. If only that last step fails, run it again from the same page. A Mac package that could not be tried does not stop the release, so check that one yourself.
