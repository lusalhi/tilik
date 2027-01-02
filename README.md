<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
  <img src="docs/images/logo-light.svg" alt="Tilik" width="210">
</picture>

<br>

**Your personal business intelligence tool, built in Rust.**

**ti·lik** &nbsp;*Indonesian* &nbsp;a close, careful look

Connect a database or drop in a spreadsheet, take a peek without writing SQL, and put what you find on a dashboard. Tilik is open source and runs on your own computer.

[![License: MIT or Apache 2.0](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-4355c9)](#license)
![Windows, macOS and Linux](https://img.shields.io/badge/runs%20on-Windows%20%7C%20macOS%20%7C%20Linux-17191c)
![Built with Rust](https://img.shields.io/badge/built%20with-Rust-d2512e)

[Install](#install) · [What it does](#what-it-does) · [Your data](#works-with-your-data) · [Privacy](#privacy) · [Guide](docs/guide.md) · [Contributing](CONTRIBUTING.md)

</div>

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dashboard-dark.png">
  <img src="docs/images/dashboard-light.png" alt="A Tilik dashboard with revenue, orders and ratings of a made-up coffee shop">
</picture>
</p>

Most analytics tools are servers: someone has to host them, create accounts and keep them running, even when one person just wants to look at some numbers. Tilik is a single program that opens in its own window. There is no server to set up, no account, and no Java, Node or Docker to install.

- **Ask without SQL,** or write SQL when you want to.
- **Use what you have:** PostgreSQL, MySQL, Oracle, SQLite, DuckDB, Excel and CSV files, also joined together.
- **Show it** on a dashboard, on a map, or on slides that follow your data.
- **Share it** as a link on your own network, or as PowerPoint, PDF, Excel or CSV.
- **Keep it yours:** everything stays on your computer, and your databases are only ever read.

> [!NOTE]
> Tilik is at version 0.11 and still young, so back up your data folder now and then. It is developed on Linux and also used on Windows. The macOS package opens in automated tests on Apple silicon, but nobody has tried it by hand yet, and Macs with an Intel processor are untested. Reports from Mac users are very welcome.

## Install

Download the file for your system from the [Releases page](https://github.com/lusalhi/tilik/releases).

| System | File ending in | Start it |
| --- | --- | --- |
| Windows 10 or 11, 64-bit | `Windows.zip` | Extract it, double-click the installer inside, then find Tilik in the Start menu |
| macOS 14 or newer, Apple silicon or Intel | `Mac.zip` | Move `Tilik.app` to Applications, then open it |
| Linux, 64-bit x86 | `Linux.tar.gz` | Run `./tilik`, or `./install.sh` to add it to your applications menu |

**Your system will warn you the first time,** because the programs are not signed yet. On Windows, choose **More info**, then **Run anyway**. On macOS, try to open Tilik once and close the warning. Then go to **System Settings > Privacy & Security** and choose **Open Anyway**.

On Windows, Tilik is installed for your account only, so you don't need to be an administrator. To remove it, go to **Settings > Apps** in Windows. Your data stays unless you choose to delete it too.

On Linux, the window needs GTK 4.14 or newer, for example on Ubuntu 24.04 or Debian 13. Without it, Tilik opens in your browser instead, and everything works there too.

Tilik updates itself on Windows and Linux, and tells you about new versions on macOS. You can change that in Tilik, in **Settings > Updates**. If you still have version 0.8.0 on Windows, download and install the new version yourself once. Your data stays.

Tilik opens with sample data of a made-up coffee shop, so you can try everything right away.

### Your first dashboard

1. On **Home**, choose **Upload file** and pick a CSV or Excel file. Check the columns, then choose **Save as table**.
2. Under **Summarize**, add a calculation, such as the sum of a column.
3. Under **Group**, pick a column, such as a city. Tilik draws the chart.
4. Choose **Save**, then **Add to dashboard**.

In a hurry? Choose **Automatic summary** after step 1, and Tilik makes a dashboard for you. To use a database instead of a file, go to **Data** and choose **Connect database**.

## What it does

### Take a peek without SQL

A **peek** is one look at your data: a chart, a table or a number that you can save and put on a dashboard. Pick a table, then filter, summarize and group it. Join tables, add formula columns, or drag columns into a pivot table. Click any bar or point to see the rows behind it.

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/peek-dark.png">
  <img src="docs/images/peek-light.png" alt="The peek builder, showing monthly revenue split by sales channel">
</picture>
</p>

<table>
<tr>
<td width="50%" valign="top">

### Or write the SQL yourself

The editor completes table and column names. Write `{{name}}` to add an input that anyone can change, and use saved peeks like tables.

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/sql-dark.png">
  <img src="docs/images/sql-light.png" alt="The SQL editor with two variables and a table of results">
</picture>
</p>

</td>
<td width="50%" valign="top">

### Put it on a map

Color countries, provinces or states, or show points. The maps come with Tilik, so your data never goes to a map service.

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/map-dark.png">
  <img src="docs/images/map-light.png" alt="A map of Indonesia with provinces colored by revenue">
</picture>
</p>

</td>
</tr>
</table>

### Share a dashboard with a link

People on the same network open it in their browser, on a computer or a phone, without installing anything. They see the latest data and can use the filters, but they can't change anything or open the rest of Tilik. The link works while Tilik is open on your computer, and you can turn it off at any time.

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/share-dark.png">
  <img src="docs/images/share-light.png" alt="The same shared dashboard in a browser window and on a phone">
</picture>
</p>

There is no password: anyone on the network who has the link can open it and read the full results behind the cards. The connection is not encrypted. Read [what they can see](docs/guide.md#privacy-and-security) before you share.

### Turn it into slides

Start from a dashboard, and every card becomes a chart, a table or a number on a slide. Numbers follow your data, also inside a sentence. Present full screen, or send it as PDF or as a PowerPoint file where text, tables and most charts stay editable. You can also open a PowerPoint file of your own and go on editing it, or make a template from it. People on the same network can [edit the slides with you](docs/guide.md#edit-slides-together) in their browser, after you let them in.

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/slides-dark.png">
  <img src="docs/images/slides-light.png" alt="The slide editor with a cover slide, and the slides made from a dashboard on the left">
</picture>
</p>

### And more

- **19 kinds of charts and tables,** from lines and bars to waterfall, funnel, flow, heatmap and box plot, with goals, trend lines and comparisons with an earlier period.
- **Dashboards** with tabs, filters that narrow each other, auto-refresh, and clicks that open another dashboard.
- **Files that stay up to date:** Tilik reads a changed file again with the same settings, and combines a folder of files into one table.
- **Copies of results,** to join a database with an Excel sheet or with another database.
- **Automatic summaries** that turn a table into a dashboard with one click.
- **Version history,** folders, search, a trash, and light and dark themes.

The [guide](docs/guide.md) explains each of these.

## Works with your data

| Source | Notes |
| --- | --- |
| PostgreSQL | Tested with version 16 |
| MySQL and MariaDB | Tested with MariaDB 10.11 |
| Oracle Database | 11.2 or newer, without installing Oracle Client |
| SQLite | Any database file on your computer |
| DuckDB | Database files up to DuckDB 2.0 |
| CSV, TSV and text files | Any size |
| Excel and OpenDocument | Up to 300 MB per file. Large files need a lot of memory, so CSV is a better choice for them |
| Folders of these files | Up to 2,000 files at a time |

The [guide](docs/guide.md#supported-data) lists the details and limits.

## Privacy

- **Your data stays on your computer.** Apart from the databases you connect, Tilik goes online only to update itself: it asks GitHub for a new version once a day. You can turn that off.
- **Your databases are opened read-only.** For databases that matter, also connect with a user that can only read.
- **Other computers can't reach Tilik,** except for the dashboards and slides that you share with a link.
- **Database passwords are saved as plain text** in Tilik's data folder, so protect that folder like any other secret.

The [guide](docs/guide.md#privacy-and-security) has the full list. Found a security problem? Please [report it in private](SECURITY.md).

## When to use something else

Tilik is built for one person on one computer. It has no user accounts, scheduled reports or embedding, and a shared link works only on your own network while Tilik is open. If your team needs dashboards that are always online, a server like [Metabase](https://www.metabase.com) or [Apache Superset](https://superset.apache.org) fits better.

## Help and contributing

Questions, bug reports and ideas are welcome in [Issues](https://github.com/lusalhi/tilik/issues). [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build Tilik from source, how the code is organized, and how to send a change. [CHANGES.md](CHANGES.md) lists what is new in each version.

## License

Tilik is available under the [MIT license](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), whichever you prefer.

The libraries, fonts, icons and maps inside Tilik keep their own licenses, listed in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
