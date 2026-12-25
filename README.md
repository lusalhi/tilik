<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
  <img src="docs/images/logo-light.svg" alt="Tilik" width="210">
</picture>

<br>

**Local data analytics, built in Rust.**

Connect a database or drop in a spreadsheet, ask questions without writing SQL, and put the answers on a dashboard. Tilik is open source and runs on your own computer.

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
> Tilik is at version 0.5 and still young, so back up your data folder before you update. It is developed and tested on Linux. The Windows and macOS packages have not been tested on real machines yet, and reports from people who try them are very welcome.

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

On Windows, nothing. Tilik draws its own window with [nsh](https://github.com/longbridge/nsh), which keeps it light.

On macOS and Linux, Tilik uses the web engine your system already has.

| System | Engine |
| --- | --- |
| macOS | The system web engine, from Safari 16.2 or newer |
| Linux | WebKitGTK 4.1, for example `libwebkit2gtk-4.1-0` on Ubuntu and Debian |

If the engine is missing, Tilik opens in your browser instead, and everything works there too. You can also choose the browser yourself, on any system, with `--browser`.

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

Build on a question you already saved: pick it from the Questions tab, or type `{{#` and its name. It works like a table, follows the latest version of that question, and can be joined with other tables and questions of the same database. For questions from another database, see below. In the Windows window, the Questions tab and the suggestions are not there yet, but a reference you type yourself, such as `{{#12}}`, works.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/sql-dark.png">
  <img src="docs/images/sql-light.png" alt="The SQL editor with two variables and a table of results">
</picture>

### Combine a database with your own files

Tick **Keep a copy on this computer** when you save a question, and its result also becomes a table next to your uploaded files. You can then join rows from Oracle, PostgreSQL, MySQL, SQLite or DuckDB with an Excel sheet, or with each other, with or without SQL.

You decide when to update a copy. Every result that uses one shows how old it is, with a button to update it. If an update fails, the older copy stays in use. Nothing is ever written to the original database. The Windows window does not have these buttons yet. Until then, open Tilik with `--browser` to make and update copies.

### Keep files up to date

Tilik remembers where a file came from. When the file changes, **Update from file** reads it again with the same sheet, column names and types, and your questions keep working. If a column is gone or no longer looks the same, Tilik tells you before it replaces anything.

**Import from folder** combines the files that share the same columns into one table, and adds a column with the file name. Extra columns in some of the files are ignored. Add next month's file to the folder, update, and its rows are included. When several files share another layout, you can save those as a second table. Anything else is left out and listed with the reason.

**Update all** on the "My files" page updates every file and folder whose location Tilik knows, and every copy. It names the tables that still need you to choose a file. Your own files are only ever read. This is not in the Windows window yet either, so use `--browser` for it.

### And the rest

- **Charts:** line, area, bar, row, combined, waterfall, composition, pie, scatter, box plot, funnel, flow and heatmap, plus numbers, trends, gauges, tables and pivot tables. Pick the colors, the icon and what gets highlighted from the Display panel. Line, area, bar and combined charts can also show a goal line, and a trend line when they run over time.
- **Compare with the past:** put a result next to the previous period, the step before (such as the previous month), or the same time last year, with the change in percent. A period that is still running is compared up to the same point.
- **Cell colors:** color table cells by a rule, for example red when stock is less than 10.
- **Dashboards:** drag to arrange, split into tabs, filter every card at once, let one filter narrow the choices of another, refresh on a timer, and show full screen.
- **From one dashboard to another:** a click on a card can open another dashboard, with the clicked value and the current filters already filled in.
- **Quick to open:** a dashboard shows its last results right away, then updates them. If the database can't be reached, the last results stay visible, marked with their age. Point at the status next to the title to see which cards are still updating or could not be updated.
- **Automatic summaries:** one click turns a table into a dashboard.
- **Version history:** look at earlier versions of a question or dashboard, and go back to one. Tilik keeps up to 50 of each.
- **Copy as image:** one click puts a chart, a table or a whole dashboard on the clipboard, ready to paste into a chat or a slide.
- **Export:** results as Excel, CSV or JSON.
- **Collection:** folders, stars, search and a trash you can restore from.
- **Light and dark themes,** with chart colors that color-blind readers can tell apart.

## Supported data

| Source | Notes |
| --- | --- |
| PostgreSQL | Tested with version 16 |
| MySQL and MariaDB | Tested with MariaDB 10.11 |
| Oracle Database | Version 11.2 or newer, tested with 11.2, 18c and 26ai. You don't need to install Oracle Client. Columns that hold object types are listed but not shown |
| SQLite | Any database file on your computer |
| DuckDB | Any database file up to DuckDB 2.0. Queries can only read the file itself, so views that load other files don't work |
| CSV, TSV and text files | Up to 300 MB per file |
| Excel and OpenDocument | `.xlsx`, `.xls`, `.xlsm`, `.xlsb` and `.ods`, up to 300 MB per file |
| Folders of these files | Up to 2,000 files at a time, with or without subfolders |

Uploaded files are copied into a local DuckDB database, `my-files.duckdb`, in Tilik's data folder. To remember a file's location, choose it with the **Choose file** button. A file that you drag in doesn't say where it is, so Tilik asks once, the first time you update it. On Linux, the window for choosing files needs `zenity` or `kdialog`. Copies of questions are kept there too, up to 5 million rows each.

## Privacy and security

- **Local only.** Tilik listens on `127.0.0.1`, so other computers cannot reach it. It also refuses requests that do not come from its own page.
- **Read-only.** Tilik opens your databases in read-only mode. For databases that matter, connect with a user that can only read as well. This matters most on Oracle, where a function already stored in the database can write even inside a read-only query.
- **No login.** Anyone who can use your computer account can open Tilik.
- **Dashboard results are kept.** To open dashboards quickly, Tilik keeps the last results of their cards in `results.db`, in the data folder, until they have not been used for 30 days. You can turn this off in Settings, which also deletes them.
- **Copies are kept on this computer.** Tilik copies a question only when you ask for it. The copy stays in `my-files.duckdb`, which is not encrypted, until you delete it, permanently delete the question, or remove its data source.
- **Passwords are not encrypted.** Database passwords are saved as plain text in the data folder. Protect that folder like any other secret.

Your questions, dashboards and uploads are stored here. To make a backup, close Tilik and copy the folder.

| System | Data folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Tilik\data` |
| macOS | `~/Library/Application Support/Tilik` |
| Linux | `~/.local/share/tilik` |

## What Tilik does not do

Tilik is built for one person on one computer, so it has no user accounts, scheduled reports, or embedding. It is not meant for teams that need shared live dashboards.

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

There are two interfaces. The Windows window is in `native/`. The one in `web/` is used on macOS and Linux, and in the browser on every system.

- **Working on `web/`:** leave out `--release`. Tilik then reads `web/` straight from the folder, so a reload shows your changes. Node is only needed to update the bundled web libraries.
- **Working on `native/` from Linux:** add `--features nsh` to open the Windows interface there. It needs GTK 4.14 or newer, for example `libgtk-4-dev` on Ubuntu 24.04.

Run the tests with:

```bash
cargo test
cargo test --manifest-path native/Cargo.toml
```

### How it is organized

| Folder | Contents |
| --- | --- |
| `src/` | The engine: web API (axum), import, export and storage |
| `src/query/` | Turns questions and formulas into SQL |
| `src/drivers/` | PostgreSQL, MySQL, Oracle, SQLite and DuckDB connections |
| `src/window/` | Opens the app window on Windows, macOS and Linux |
| `native/` | The interface in the Windows window, in Rust with nsh |
| `web/` | The interface on macOS and Linux and in the browser: Preact and htm as plain ES modules, with no build step |
| `vendor/` | The Oracle driver with support for 11g added |
| `tools/` | Packaging, icons, bundling of web libraries, and a check that Tilik starts |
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

## License

Tilik is available under the [MIT license](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), whichever you prefer.

Unless you say otherwise, any contribution you submit for inclusion in Tilik is licensed under both, without additional terms.

The libraries, fonts and icons inside Tilik keep their own licenses, listed in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
