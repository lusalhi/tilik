<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
  <img src="docs/images/logo-light.svg" alt="Tilik" width="210">
</picture>

<br>

**Look at your data on your own computer.**

An open source analytics app. Connect a database or drop in a spreadsheet, ask questions without writing SQL, and put the answers on a dashboard.

[![License: MIT or Apache 2.0](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-4355c9)](#license)
![Windows, macOS and Linux](https://img.shields.io/badge/runs%20on-Windows%20%7C%20macOS%20%7C%20Linux-17191c)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-d2512e)

[Install](#install) · [Features](#features) · [Privacy and security](#privacy-and-security) · [Build from source](#build-from-source) · [Contributing](#contributing)

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dashboard-dark.png">
  <img src="docs/images/dashboard-light.png" alt="A Tilik dashboard with revenue, orders and ratings of a made-up coffee shop">
</picture>

## Why Tilik

Most analytics tools are servers. Someone has to host them, create accounts and keep them running, even when one person just wants to look at some numbers.

Tilik is a single program that opens in its own window. There is no server to set up, no account, and no Java, Node or Docker to install. Your data stays where it is.

> [!NOTE]
> Tilik is at version 0.4 and still young, so back up your data folder before you update. It is developed and tested on Linux. The Windows and macOS packages have not been tested on real machines yet, and reports from people who try them are very welcome.

## Install

Download the file for your system from the [Releases page](https://github.com/lusalhi/tilik/releases).

| System | File ending in | Start it |
| --- | --- | --- |
| Windows 10 or 11, 64-bit | `Windows.zip` | Extract the zip, then double-click `Tilik.exe` |
| macOS, Apple silicon or Intel | `Mac.zip` | Move `Tilik.app` to Applications, then open it |
| Linux, 64-bit x86 | `Linux.tar.gz` | Run `./tilik`, or `./install.sh` to add it to your applications menu |

The programs are not signed yet, so Windows and macOS warn you the first time. On Windows, choose **More info**, then **Run anyway**. On macOS, go to **System Settings > Privacy & Security** and choose **Open Anyway**.

<details>
<summary>What the window needs</summary>

<br>

Tilik uses the web engine your system already has.

| System | Engine |
| --- | --- |
| Windows | WebView2, part of Windows 11 and up-to-date Windows 10 |
| macOS | The system web engine, from Safari 16.2 or newer |
| Linux | WebKitGTK 4.1, for example `libwebkit2gtk-4.1-0` on Ubuntu and Debian |

If the engine is missing, Tilik opens in your browser instead, and everything works there too.

</details>

The first time it opens, Tilik creates sample data for a made-up coffee shop, so you can try everything right away.

## Features

### Ask questions without SQL

Pick a table, then filter, summarize and group it. Join tables, add formula columns, and click any bar or point to see what is behind it. You can always view the SQL that Tilik wrote.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/question-dark.png">
  <img src="docs/images/question-light.png" alt="The question builder, showing monthly revenue split by sales channel">
</picture>

### Or write the SQL yourself

The editor completes table and column names. Write `{{name}}` to add an input anyone can change, and wrap a part in `[[ ]]` to make it optional.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/sql-dark.png">
  <img src="docs/images/sql-light.png" alt="The SQL editor with two variables and a table of results">
</picture>

### And the rest

- **Charts:** line, area, bar, row, combined, composition, pie, scatter and funnel, plus numbers, trends, gauges, tables and pivot tables.
- **Dashboards:** drag to arrange, filter every card at once, refresh on a timer, and show full screen.
- **Automatic summaries:** one click turns a table into a dashboard.
- **Export:** results as Excel, CSV or JSON.
- **Collection:** folders, stars, search and a trash you can restore from.
- **Light and dark themes,** with chart colors that color-blind readers can tell apart.

## Supported data

| Source | Notes |
| --- | --- |
| PostgreSQL | Tested with version 16 |
| MySQL and MariaDB | Tested with MariaDB 10.11 |
| SQLite | Any database file on your computer |
| DuckDB | Any database file up to DuckDB 2.0. Queries can only read the file itself, so views that load other files don't work |
| CSV, TSV and text files | Up to 300 MB per upload |
| Excel and OpenDocument | `.xlsx`, `.xls`, `.xlsm`, `.xlsb` and `.ods`, up to 300 MB per upload |

Uploaded files are copied into a local DuckDB database, `my-files.duckdb`, in Tilik's data folder.

<details>
<summary>Coming from version 0.3 or older?</summary>

<br>

Older versions kept uploads in SQLite. Tilik copies them to DuckDB the first time you open version 0.4, and your questions and dashboards keep working.

SQL questions you wrote yourself are run on both copies first. If one gives a different result on DuckDB, it stays on the old copy, which then appears as "My files (before version 0.4)". To move such a question, open it, choose "My files" as the database and adjust the SQL.

The old file, `berkas-saya.db`, stays in the data folder as a backup. You can delete it if "My files (before version 0.4)" is not in your list.

</details>

## Privacy and security

- **Local only.** Tilik listens on `127.0.0.1`, so other computers cannot reach it. It also refuses requests that do not come from its own page.
- **Read-only.** Tilik opens your databases in read-only mode. For databases that matter, connect with a user that can only read as well.
- **No login.** Anyone who can use your computer account can open Tilik.
- **Passwords are not encrypted.** Database passwords are saved as plain text in the data folder. Protect that folder like any other secret.

Your questions, dashboards and uploads are stored here. To make a backup, close Tilik and copy the folder.

| System | Data folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Tilik\data` |
| macOS | `~/Library/Application Support/Tilik` |
| Linux | `~/.local/share/tilik` |

## What Tilik does not do

Tilik is made for one person on one computer. It has no user accounts or permissions, no scheduled emails or alerts, no embedding, and no maps. If a team needs to share live dashboards, a server such as [Metabase](https://www.metabase.com) is a better fit.

## Command line

```text
tilik [options]

  --browser            Open in your browser instead of Tilik's own window
  --no-browser         Only run the engine, open nothing
  --port <number>      Use this port (default 7373)
  --data-dir <folder>  Keep Tilik's data in another folder (or set TILIK_DATA_DIR)
  --no-sample          Don't create the sample data
  --detach             Run in the background and free the terminal
  --version            Show the version
```

## Build from source

You need a recent stable [Rust](https://rustup.rs) and a C++ compiler. Tilik is currently built with Rust 1.97. The first build takes several minutes, because DuckDB is compiled along with it.

```bash
git clone https://github.com/lusalhi/tilik.git
cd tilik
cargo run --release
```

Leave out `--release` while you work on the interface. Tilik then reads `web/` straight from the folder, so a reload shows your changes. Node is only needed to update the bundled web libraries.

Run the tests with:

```bash
cargo test
```

### How it is organized

| Folder | Contents |
| --- | --- |
| `src/` | The engine: web API (axum), import, export and storage |
| `src/query/` | Turns questions and formulas into SQL |
| `src/drivers/` | PostgreSQL, MySQL, SQLite and DuckDB connections |
| `src/window/` | The app window for Linux, Windows and macOS |
| `web/` | The interface: Preact and htm as plain ES modules, with no build step |
| `vendor/` | WebView2 bindings and loader for Windows |
| `tools/` | Packaging, icons and bundling of web libraries |
| `docs/` | Images for this page |

<details>
<summary>Package for Windows, macOS and Linux</summary>

<br>

All three packages can be built on Linux.

| Package | Needs |
| --- | --- |
| Windows | `mingw-w64`, including `g++-mingw-w64-x86-64-posix` |
| Linux | `cargo-zigbuild` |
| macOS | `cargo-zigbuild` and `rcodesign` |

```bash
bash tools/kemas/bangun.sh
```

The results go to `dist/`. To build only one, add `windows`, `linux` or `macos` to the command.

</details>

## Contributing

Bug reports and ideas are welcome in [Issues](https://github.com/lusalhi/tilik/issues). For a bug, please include your system, the Tilik version from `tilik --version`, and the steps that lead to it. Remove passwords and private data from screenshots first.

For a larger change, open an issue before you start, so we can agree on the direction. Run `cargo test` before you send a pull request. The app is in English, while most code comments are in Indonesian. Either language is fine in contributions.

## Relation to Metabase

Tilik is inspired by [Metabase](https://www.metabase.com), but it is a separate project and is not affiliated with or endorsed by it. The code, design, name and sample data are Tilik's own. Some of Tilik's behavior, such as how dates and empty values are counted, was checked against a study of Metabase's published files.

## License

Tilik is available under the [MIT license](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), whichever you prefer.

Unless you say otherwise, any contribution you submit for inclusion in Tilik is licensed under both, without additional terms.

The libraries, fonts and icons inside Tilik keep their own licenses, listed in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
