<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
  <img src="docs/images/logo-light.svg" alt="Tilik" width="210">
</picture>

<br>

**Local data analytics, built in Rust.**

Connect a database or drop in a spreadsheet, take a peek without writing SQL, and put what you find on a dashboard. Tilik is open source and runs on your own computer.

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
> Tilik is at version 0.8 and still young, so back up your data folder now and then. It is developed on Linux and also used on Windows. The macOS package has not been tried by hand on a real Mac yet, and reports from people who try it are very welcome.

## Install

Download the file for your system from the [Releases page](https://github.com/lusalhi/tilik/releases).

| System | File ending in | Start it |
| --- | --- | --- |
| Windows 10 or 11, 64-bit | `Windows-Setup.exe` | Double-click it, then find Tilik in the Start menu |
| macOS, Apple silicon or Intel | `Mac.zip` | Move `Tilik.app` to Applications, then open it |
| Linux, 64-bit x86 | `Linux.tar.gz` | Run `./tilik`, or `./install.sh` to add it to your applications menu |

The programs are not signed yet, so Windows and macOS warn you the first time. On Windows, choose **More info**, then **Run anyway**. On macOS, go to **System Settings > Privacy & Security** and choose **Open Anyway**.

On Windows, Tilik is installed for your account only, so you don't need to be an administrator. Remove it in **Settings > Apps**. Your data stays on the computer unless you choose to delete it too.

### Updates

On Windows and Linux, Tilik updates itself. It gets a new version in the background, then shows **Restart to update**. If you don't press it, the new version is installed the next time you open Tilik. On macOS, Tilik tells you when there is a new version, and you install it yourself. After an update, Tilik shows what is new, once. See it again in **Settings > Updates**.

Choose where updates come from in **Settings > Updates**:

- **GitHub** asks this repository's Releases page once a day.
- **Folder** looks in a folder on your computer or network, for computers without internet access. Put the package from the Releases page there without renaming it. Tilik runs what it finds, so use a folder that only people you trust can change.
- **Off** never looks.

Each update takes the whole package, 30 to 40 MB, from GitHub or from your folder. Before a new version opens your data, Tilik copies `tilik.db`, which holds your peeks, dashboards and settings, to `tilik-before-update.db` in the data folder. If the new version can't start, Tilik puts back the old version and that copy by itself. Uploaded files are not part of the copy.

Tilik can't replace itself in a folder it may not write to, such as `Program Files`. It then only tells you about the new version.

<details>
<summary>What the window needs</summary>

<br>

Tilik looks the same everywhere, because its interface is written once with [nsh](https://github.com/longbridge/nsh).

On Windows, it needs nothing: Tilik draws its own window, which keeps it light. On macOS and Linux, the same interface runs as WebAssembly in the web engine your system already has.

| System | Engine |
| --- | --- |
| macOS | The system web engine, which is updated together with macOS |
| Linux | WebKitGTK 4.1, for example `libwebkit2gtk-4.1-0` on Ubuntu and Debian |

If the engine is missing, Tilik opens in your browser instead, and everything works there too. You can also choose the browser yourself, on any system, with `--browser`. Let Tilik open the page: an address that you type yourself doesn't show your data.

</details>

The first time it opens, Tilik creates sample data for a made-up coffee shop, so you can try everything right away.

## Features

### Take a peek without SQL

A **peek** is one look at your data: a chart, a table or a number that you can save, open again and put on a dashboard. Pick a table, then filter, summarize and group it. Join tables, add formula columns, and click any bar or point to see what is behind it. To build a pivot table, drag columns into rows, columns, values or filters, like in a spreadsheet. You can always view the SQL that Tilik wrote.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/peek-dark.png">
  <img src="docs/images/peek-light.png" alt="The peek builder, showing monthly revenue split by sales channel">
</picture>

### Or write the SQL yourself

The editor completes table and column names. Write `{{name}}` to add an input anyone can change, and wrap a part in `[[ ]]` to make it optional.

Build on a peek you already saved: pick it from the Peeks tab, or type `{{#` and its name. It works like a table, follows the latest version of that peek, and can be joined with other tables and peeks of the same database. For peeks from another database, see below.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/sql-dark.png">
  <img src="docs/images/sql-light.png" alt="The SQL editor with two variables and a table of results">
</picture>

### Combine a database with your own files

Tick **Keep a copy on this computer** when you save a peek, and its result also becomes a table next to your uploaded files. You can then join rows from Oracle, PostgreSQL, MySQL, SQLite or DuckDB with an Excel sheet, or with each other, with or without SQL.

You decide when to update a copy. Every result that uses one shows how old it is, with a button to update it. If an update fails, the older copy stays in use. Nothing is ever written to the original database.

### Keep files up to date

Tilik remembers where a file came from. When the file changes, **Update from file** reads it again with the same sheet, column names and types, and your peeks keep working. If a column is gone or no longer looks the same, Tilik tells you before it replaces anything.

**Import from folder** combines the files that share the same columns into one table, and adds a column with the file name. Extra columns in some of the files are ignored. Add next month's file to the folder, update, and its rows are included. When several files share another layout, you can save those as a second table. Anything else is left out and listed with the reason.

**Update all** on the "My files" page updates every file and folder whose location Tilik knows, and every copy. It names the tables that still need you to choose a file. Your own files are only ever read.

### Share a dashboard with a link

Choose **Share link** in the menu of a dashboard, and send the address to people on the same network. They open it in their browser, on a computer or a phone, without installing Tilik. They always see the latest data and can use the dashboard's filters, but they can't change anything or open the rest of Tilik.

- **It works while Tilik is open on your computer.** If the computer sleeps or Tilik is closed, the page waits and reconnects by itself.
- **Turn it off at any time,** in the same dialog or in **Settings > Data**. The address stops working right away, and sharing again makes a new one. It also stops while the dashboard is in the trash.
- **If others can't open it,** your firewall may be blocking Tilik. Windows asks the first time: choose **Allow**. On an office computer, this may need an administrator. With a VPN on, the link can have the address of the VPN: turn the VPN off, then copy the link again. Some guest Wi-Fi networks don't let computers reach each other at all.
- **If your computer gets another network address,** copy the link again and send the new one.

Before you share, read [what people with the link can see](#privacy-and-security).

### Turn your data into slides

Start from a dashboard, and every card becomes a chart, a table or a number on a slide. Or start from scratch and place what you want: text, charts, shapes and pictures go anywhere on the slide, in any color. Numbers follow your data, also inside a sentence, and each slide can have its own filter.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/slides-dark.png">
  <img src="docs/images/slides-light.png" alt="The slide editor with a cover slide, and the slides made from a dashboard on the left">
</picture>

- **Send as PowerPoint or PDF.** In PowerPoint, text, shapes and tables stay editable, and most charts stay charts. Charts that PowerPoint doesn't have, such as flow, heatmap and map, are sent as shapes. Before it writes a file, Tilik reads your data again, so the numbers are the latest.
- **Templates.** Six are included. Make your own with your colors, heading font and logo, and choose which kinds of slide it has, such as a cover, a chart, or four numbers. Slides follow their template when you change it.
- **From PowerPoint.** Make a template from a PPTX or POTX file. Tilik takes over its colors, heading font, backgrounds, shapes, logo and slide layouts. It tells you when something could not be taken over.
- **Present full screen,** with your notes kept out of view.

### And the rest

- **Charts:** line, area, bar, row, combined, waterfall, composition, pie, scatter, box plot, funnel, flow, heatmap and map, plus numbers, trends, gauges, tables and pivot tables. Pick the colors, the icon and what gets highlighted from the Display panel. Line, area, bar and combined charts can also show a goal line, and a trend line when they run over time. Goals for charts, numbers and gauges can be typed or taken from another peek.
- **Maps:** color countries, Indonesian provinces or US states by a number, or put a point on the map for every row that has a latitude and longitude, sized and colored by your columns. The maps come with Tilik, so they also work without internet, and your data never goes to a map service. Names can be written the usual ways: `DKI Jakarta`, `Jakarta` and `ID-JK` are the same province. Zoom in, and click a region or point to see the rows behind it.
- **Compare with the past:** put a result next to the previous period, the step before (such as the previous month), or the same time last year, with the change in percent. A period that is still running is compared up to the same point.
- **Cell colors:** color table cells by a rule, for example red when stock is less than 10.
- **Dashboards:** drag to arrange, split into tabs, filter every card at once, let one filter narrow the choices of another, refresh on a timer, and show full screen.
- **From one dashboard to another:** a click on a card can open another dashboard, with the clicked value and the current filters already filled in.
- **Quick to open:** a dashboard shows its last results right away, then updates them. If the database can't be reached, the last results stay visible, marked with their age. Point at the status next to the title to see which cards are still updating or could not be updated.
- **Automatic summaries:** one click turns a table into a dashboard.
- **Version history:** look at earlier versions of a peek, dashboard or slides, and go back to one. Tilik keeps up to 50 of each.
- **Copy as image:** one click puts a chart, a table or a whole dashboard on the clipboard, ready to paste into a chat or a slide.
- **Export:** results as Excel, CSV or JSON.
- **Library:** folders, stars, search and a trash you can restore from.
- **Light and dark themes,** with chart colors that color-blind readers can tell apart.

## Supported data

| Source | Notes |
| --- | --- |
| PostgreSQL | Tested with version 16 |
| MySQL and MariaDB | Tested with MariaDB 10.11 |
| Oracle Database | Version 11.2 or newer, tested with 11.2, 18c and 26ai. You don't need to install Oracle Client. Columns that hold object types are listed but not shown |
| SQLite | Any database file on your computer |
| DuckDB | Any database file up to DuckDB 2.0. Queries can only read the file itself, so views that load other files don't work |
| CSV, TSV and text files | Any size. Files over 64 MB are read in pieces, so they don't have to fit in memory. Files over 300 MB can't be dragged into a browser tab, so use **Choose file** for those |
| Excel and OpenDocument | `.xlsx`, `.xls`, `.xlsm`, `.xlsb` and `.ods`, up to 300 MB per file. Save larger ones as CSV |
| Folders of these files | Up to 2,000 files at a time, with or without subfolders |

Uploaded files are copied into a local DuckDB database, `my-files.duckdb`, in Tilik's data folder. To remember a file's location, choose it with the **Choose file** button. A file that you drag in doesn't say where it is, so Tilik asks once, the first time you update it. On Linux, the window for choosing files needs `zenity` or `kdialog`. Copies of peeks are kept there too, up to 5 million rows each.

## Privacy and security

- **Local only, unless you share a dashboard.** Tilik listens on `127.0.0.1`, so other computers cannot reach it.
- **A shared dashboard has its own door.** While at least one dashboard is shared with a link, Tilik also answers other computers on your network, on port 7400 or the next free one. That door knows only the shared dashboards, and closes when you turn off the last link. Visitors send only filter values, never SQL.
- **Anyone with the link can see the dashboard.** There is no password. Besides what is drawn, they can read the full results behind its cards, including columns that a chart doesn't show. Columns that you hid in a table are left out. The connection is not encrypted, so others on an untrusted network, such as public Wi-Fi, could read along.
- **Only for your account.** Every time it starts, Tilik makes a new random key and gives it only to its own window and to the browser pages it opens itself. Websites and other accounts on the same computer don't have that key, so Tilik refuses them.
- **Updates use the internet.** Unless you choose a folder or turn updates off in **Settings > Updates**, Tilik asks GitHub for new versions once a day. On Windows and Linux it also downloads them from there. None of your data is sent. Like any website, GitHub sees your IP address, and that the request comes from Tilik.
- **Read-only.** Tilik opens your databases in read-only mode. For databases that matter, connect with a user that can only read as well. This matters most on Oracle, where a function already stored in the database can write even inside a read-only query.
- **No login.** Anyone who can use your computer account can open Tilik, and programs that run under your account can read its data folder.
- **Connections to your databases.** For PostgreSQL and MySQL, Tilik uses encryption when the server supports it, but doesn't check the server's certificate. Oracle connections are not encrypted. On a network you don't fully trust, choose **Require, and verify the certificate** when you add the database.
- **Dashboard results are kept.** To open dashboards quickly, Tilik keeps the last results of their cards in `results.db`, in the data folder, until they have not been used for 30 days. You can turn this off in Settings, which also deletes them.
- **Copies are kept on this computer.** Tilik copies a peek only when you ask for it. The copy stays in `my-files.duckdb`, which is not encrypted, until you delete it, permanently delete the peek, or remove its data source.
- **A sent file holds only what it shows.** A PowerPoint or PDF file carries the numbers on its slides, not the rows behind them. Pictures and fonts that you add to slides are copied into the data folder.
- **Passwords are not encrypted.** Database passwords are saved as plain text in the data folder. Protect that folder like any other secret.

Found a security problem? Please report it in private, as described in [SECURITY.md](SECURITY.md).

Your peeks, dashboards, slides and uploads are stored in the data folder. To make a backup, close Tilik and copy the folder.

| System | Data folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Tilik\data` |
| macOS | `~/Library/Application Support/Tilik` |
| Linux | `~/.local/share/tilik` |

You can move it to another drive, a network folder or a synced folder like OneDrive in **Settings > Data**. Tilik copies your data there and leaves the old folder as it is.

- **Network folder: one computer at a time.** Several people can use the same folder, but not at the same moment. While Tilik is open on one computer, the others are told which one it is. Two computers writing to the same database file can damage it, so Tilik doesn't allow it.
- **OneDrive, Dropbox, Google Drive and similar: take turns yourself.** These services copy files between computers, and Tilik can't always see in time that it is open somewhere else. If two people change things at once, one of them loses their changes. Close Tilik when you are done, and let the folder finish syncing before someone else opens it. Tilik asks first when the folder says that it is still open on another computer.
- **Everyone with access can read it.** That includes the database passwords, which are plain text.
- **Everyone needs the same version.** After a newer Tilik has opened the folder, older ones ask to be updated first.

## What Tilik does not do

Tilik is built for one person on one computer, so it has no user accounts, scheduled reports, or embedding. You can share a dashboard with a link, but only on your own network and while Tilik is open. It is not meant for teams that need dashboards that are always online. A shared data folder can be used by one computer at a time.

## Command line

```text
tilik [options]

  --browser            Open in your browser instead of Tilik's own window
  --no-browser         Only run the engine, and print a link to open it
  --port <number>      Use this port (default 7373)
  --data-dir <folder>  Keep Tilik's data in another folder (or set TILIK_DATA_DIR)
  --no-sample          Don't create the sample data
  --detach             Run in the background and free the terminal
  --version            Show the version
```

## Build from source

You need a recent stable [Rust](https://rustup.rs), a C++ compiler and Python 3. Tilik is currently built with Rust 1.97. The first build takes several minutes, because DuckDB is compiled along with it.

```bash
git clone https://github.com/lusalhi/tilik.git
cd tilik
rustup target add wasm32-unknown-unknown
bash tools/kemas/halaman.sh
cargo run --release
```

`halaman.sh` builds the interface for browsers and for the macOS and Linux windows. On Windows, run it from Git Bash.

The interface is in `native/`, and the same code runs everywhere. While you work on it:

- **In the browser, or in the macOS or Linux window:** run `bash tools/kemas/halaman.sh quick`, which is much faster, then reload the page. Leave out `--release` when you run Tilik, so that it reads the new page straight from the folder.
- **As the Windows window, from Linux:** add `--features nsh`. It needs GTK 4.14 or newer, for example `libgtk-4-dev` on Ubuntu 24.04.

Run the tests with:

```bash
cargo test
cargo test --manifest-path native/Cargo.toml
```

### How it is organized

| Folder | Contents |
| --- | --- |
| `src/` | The engine: web API (axum), import, export and storage |
| `src/query/` | Turns peeks and formulas into SQL |
| `src/drivers/` | PostgreSQL, MySQL, Oracle, SQLite and DuckDB connections |
| `src/slides/` | Writes slides to PowerPoint and PDF, and reads PowerPoint templates |
| `src/window/` | Opens the app window on Windows, macOS and Linux |
| `native/` | The interface, in Rust with nsh |
| `native/page/` | Turns the interface into a web page, for browsers and for the macOS and Linux windows |
| `vendor/` | The Oracle driver with support for 11g added |
| `tools/` | Packaging, and checks that Tilik starts, installs and updates |
| `docs/` | Images for this page |

<details>
<summary>Package for Windows, macOS and Linux</summary>

<br>

All three packages can be built on Linux.

| Package | Needs |
| --- | --- |
| Windows | `mingw-w64`, including `g++-mingw-w64-x86-64-posix`, and `nsis` for the installer |
| Linux | `cargo-zigbuild` |
| macOS | `cargo-zigbuild` and `rcodesign` |

```bash
bash tools/kemas/bangun.sh
```

The results go to `dist/`. To build only one, add `windows`, `linux` or `macos` to the command.

To release a new version, raise the number in the three `Cargo.toml` files, run `cargo update --workspace` next to each of them so that `Cargo.lock` follows, and write its notes in `CHANGES.md`. Tilik shows the same notes after the update. Once that is on `main`, start the **Release** workflow there from the Actions tab, with **Publish the release** on. It builds all three packages, tries the Windows and Linux ones, and publishes them.

</details>

## Contributing

Bug reports and ideas are welcome in [Issues](https://github.com/lusalhi/tilik/issues). For a bug, please include your system, the Tilik version from `tilik --version`, and the steps that lead to it. Remove passwords and private data from screenshots first. Report security problems [in private](SECURITY.md) instead.

For a larger change, open an issue before you start, so we can agree on the direction. Run `cargo test` before you send a pull request. The app is in English, while most code comments are in Indonesian. Either language is fine in contributions.

## License

Tilik is available under the [MIT license](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), whichever you prefer.

Unless you say otherwise, any contribution you submit for inclusion in Tilik is licensed under both, without additional terms.

The libraries, fonts, icons and maps inside Tilik keep their own licenses, listed in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
