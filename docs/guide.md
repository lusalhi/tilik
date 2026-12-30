# Guide

What the [README](../README.md) leaves out: how things work, what they can't do, and where your data goes.

- [Peeks and SQL](#peeks-and-sql)
- [Charts and dashboards](#charts-and-dashboards)
- [Your files](#your-files)
- [Combine a database with your own files](#combine-a-database-with-your-own-files)
- [Share a dashboard with a link](#share-a-dashboard-with-a-link)
- [Slides](#slides)
- [Edit slides together](#edit-slides-together)
- [Supported data](#supported-data)
- [Privacy and security](#privacy-and-security)
- [The data folder](#the-data-folder)
- [Updates](#updates)
- [What the window needs](#what-the-window-needs)
- [Command line](#command-line)

## Peeks and SQL

A **peek** is one look at your data: a chart, a table or a number that you can save, open again and put on a dashboard. Pick a table, then filter, summarize and group it. Join tables, add formula columns, and click any bar or point to see what is behind it. To build a pivot table, drag columns into rows, columns, values or filters, like in a spreadsheet. You can always view the SQL that Tilik wrote.

You can also write the SQL yourself. The editor completes table and column names. Write `{{name}}` to add an input anyone can change, and wrap a part in `[[ ]]` to make it optional.

Build on a peek you already saved: pick it from the Peeks tab, or type `{{#` and its name. It works like a table, follows the latest version of that peek, and can be joined with other tables and peeks of the same database. For peeks from another database, see [Combine a database with your own files](#combine-a-database-with-your-own-files).

## Charts and dashboards

- **Charts:** line, area, bar, row, combined, waterfall, composition, pie, scatter, box plot, funnel, flow, heatmap and map, plus numbers, trends, gauges, tables and pivot tables. Pick the colors, the icon and what gets highlighted from the Display panel. Line, area, bar and combined charts can also show a goal line, and a trend line when they run over time. Goals for charts, numbers and gauges can be typed or taken from another peek.
- **Maps:** color countries, Indonesian provinces or US states by a number, or put a point on the map for every row that has a latitude and longitude, sized and colored by your columns. The maps come with Tilik, so they also work without internet, and your data never goes to a map service. Names can be written the usual ways: `DKI Jakarta`, `Jakarta` and `ID-JK` are the same province. Zoom in, and click a region or point to see the rows behind it.
- **Compare with the past:** put a result next to the previous period, the step before (such as the previous month), or the same time last year, with the change in percent. A period that is still running is compared up to the same point.
- **Cell colors:** color table cells by a rule, for example red when stock is less than 10.
- **Dashboards:** drag to arrange, split into tabs, filter every card at once, let one filter narrow the choices of another, refresh on a timer, and show full screen.
- **From one dashboard to another:** a click on a card can open another dashboard, with the clicked value and the current filters already filled in.
- **Quick to open:** a dashboard shows its last results right away, then updates them. If the database can't be reached, the last results stay visible, marked with their age. Point at the status next to the title to see which cards are still updating or could not be updated.
- **Automatic summaries:** one click turns a table into a dashboard.
- **Version history:** look at earlier versions of a peek, dashboard or slides, and go back to one. Tilik keeps up to 50 of each. While you edit slides, it keeps one about every ten minutes.
- **Copy as image:** one click puts a chart, a table or a whole dashboard on the clipboard, ready to paste into a chat or a slide.
- **Export:** results as Excel, CSV or JSON.
- **Library:** folders, stars, search and a trash you can restore from.
- **Light and dark themes,** with chart colors that color-blind readers can tell apart.

## Your files

Tilik remembers where a file came from. When the file changes, **Update from file** reads it again with the same sheet, column names and types, and your peeks keep working. If a column is gone or no longer looks the same, Tilik tells you before it replaces anything.

**Import from folder** combines the files that share the same columns into one table, and adds a column with the file name. Extra columns in some of the files are ignored. Add next month's file to the folder, update, and its rows are included. When several files share another layout, you can save those as a second table. Anything else is left out and listed with the reason.

**Update all** on the "My files" page updates every file and folder whose location Tilik knows, and every copy. It names the tables that still need you to choose a file. Your own files are only ever read.

## Combine a database with your own files

Tick **Keep a copy on this computer** when you save a peek, and its result also becomes a table next to your uploaded files. You can then join rows from Oracle, PostgreSQL, MySQL, SQLite or DuckDB with an Excel sheet, or with each other, with or without SQL.

You decide when to update a copy. Every result that uses one shows how old it is, with a button to update it. If an update fails, the older copy stays in use. Nothing is ever written to the original database.

## Share a dashboard with a link

Choose **Share link** in the menu of a dashboard, and send the address to people on the same network. They open it in their browser, on a computer or a phone, without installing Tilik. They always see the latest data and can use the dashboard's filters, but they can't change anything or open the rest of Tilik.

- **It works while Tilik is open on your computer.** If the computer sleeps or Tilik is closed, the page waits and reconnects by itself.
- **Turn it off at any time,** in the same dialog or in **Settings > Data**. The address stops working right away, and sharing again makes a new one. It also stops while the dashboard is in the trash.
- **If others can't open it,** your firewall may be blocking Tilik. Windows asks the first time: choose **Allow**. On an office computer, this may need an administrator. With a VPN on, the link can have the address of the VPN: turn the VPN off, then copy the link again. Some guest Wi-Fi networks don't let computers reach each other at all.
- **If your computer gets another network address,** copy the link again and send the new one.

Before you share, read [what people with the link can see](#privacy-and-security).

## Slides

Start from a dashboard, and every card becomes a chart, a table or a number on a slide. Or start from scratch and place what you want: text, charts, shapes and pictures go anywhere on the slide, in any color. Numbers follow your data, also inside a sentence, and each slide can have its own filter.

- **Send as PowerPoint or PDF.** In PowerPoint, text, shapes and tables stay editable, and most charts stay charts. Charts that PowerPoint doesn't have, such as flow, heatmap and map, are sent as shapes. Before it writes a file, Tilik reads your data again, so the numbers are the latest.
- **Templates.** Six are included. Make your own with your colors, heading font and logo, and choose which kinds of slide it has, such as a cover, a chart, or four numbers. Slides follow their template when you change it.
- **Open from PowerPoint.** Go on with a PPTX file in Tilik. Each text, picture and simple shape becomes an item of its own that you can edit, with its lists, styles and notes. Other shapes, charts, tables and SmartArt become pictures, one for each. Text uses Tilik's own font, slides that aren't 16:9 get empty sides, and animations are left out. Tilik tells you what it could not bring. Your PowerPoint file stays as it is.
- **Templates from PowerPoint.** Make a template from a PPTX or POTX file. Tilik takes over its colors, heading font, backgrounds, shapes, logo and slide layouts. It tells you when something could not be taken over.
- **Lists and styled words.** Type `-` or `1.` and a space to start a list, and press `Tab` to move a point in. While you type, select a few words to make only those bold, italic, underlined or another color. Lists and styles stay the same in PowerPoint, and lists you paste keep their points. Heading fonts have one weight, so bold works in the text font only.
- **Work on several items at once.** Select them with `Shift` or by dragging a box around them. Then line them up, space them evenly, group them, or change their font, color and shadow together. Click an item in a selected group to change only that one. In PowerPoint the items of a group are separate.
- **Paste from other apps.** Paste a picture, a screenshot or text straight onto a slide. If an empty spot for it is selected, it goes there.
- **Paste from PowerPoint.** Copy one or more objects in PowerPoint and paste them on a slide in Tilik's window on Windows or macOS. Each one becomes an item of its own, in the same size and arrangement: text keeps its lists and styles, and simple shapes stay editable. Other shapes, charts, tables and SmartArt become pictures, one for each. Colors stay as they are in PowerPoint, except that ordinary text follows your template. In the browser you paste text or one picture instead.
- **Present full screen,** with your notes kept out of view.
- **Saved as you go.** Once slides have a name, Tilik saves every change right away. Undo takes back only your own changes. To go back further, use the version history.

| Keys | What they do |
| --- | --- |
| `F5`, `Shift` `F5` | Present from the first slide, or from this one |
| `Ctrl` `M` | New slide of the same kind. After a cover, a slide with a chart |
| `Delete` | Delete what you selected, or the slide you just clicked in the list |
| `Tab`, `Shift` `Tab` | Select the next or previous item, after you click the slide |
| `Ctrl` `B`, `Ctrl` `I`, `Ctrl` `U` | Bold, italic or underlined: the words you selected, or the whole text |
| `Ctrl` `Shift` `8`, `Ctrl` `Shift` `7` | List with bullets, or with numbers |
| `Ctrl` `G`, `Ctrl` `Shift` `G` | Group the selected items, or ungroup them |
| `Ctrl` `]`, `Ctrl` `[` | Bring the selection one step forward, or send it one step backward |
| `Ctrl` `Shift` `]`, `Ctrl` `Shift` `[` | Bring it to the front, or send it to the back |

On a Mac, use `Command` instead of `Ctrl`, except for `Ctrl` `M`.

## Edit slides together

Open the same slides in two windows, and each one follows the other while you type and move things. To let other people join, choose **Edit together** in the menu of the slides and send them the address. They open it in their browser, on the same network, without installing Tilik.

- **You decide who gets in.** People enter their name first, and Tilik asks you to let them in. Until then they see only the name of the presentation. Remove someone at any time in the same dialog, or turn off the link to remove everyone. After Tilik restarts, people have to ask again.
- **What they can change:** text, layout, colors, notes, and the slides themselves. They can move and copy the charts that are already there, and add pictures from their own computer, up to 20 MB each. They don't see your other pictures, and they can't change the template or open the rest of Tilik.
- **Your peeks:** people you let in can add charts, tables and numbers from your saved peeks, and see the names of all of them. They can also change the filters you set up, but not add new ones. To keep them to what is already on the slides, turn off **Let them add your peeks**, before or after you create the link. What they already added stays.
- **Export:** people you let in can't save the slides as a file until you turn on **Let them export**, before or after you create the link. They then see the same **Export** button as you, and the PowerPoint or PDF file is saved on their own computer. A PowerPoint file carries the numbers behind its charts, and is easy to pass on. When you turn it off, new exports are refused right away. Files they already have stay with them, and they can still read what is on the slides and copy it by hand.
- **Who is where.** A colored dot shows which slide someone is on, and an outline shows what they selected. While someone types in a text, others can't change it. Everything else follows the last change.
- **In Tilik's own window:** people who have Tilik installed can press **Open in desktop** on that page. Tilik opens a separate window, shows the address and asks before it connects. They then enter their name and wait to be let in, the same as in the browser. Both computers need the same version of Tilik. Objects copied in PowerPoint are pasted there as text or one picture, the same as in the browser. If nothing opens, they can continue in the browser. On Linux this works after `install.sh`.
- **It works while Tilik is open on your computer,** because that is where the slides are saved. If the link doesn't open for others, see [the notes on dashboard links](#share-a-dashboard-with-a-link).

## Supported data

| Source | Notes |
| --- | --- |
| PostgreSQL | Tested with version 16 |
| MySQL and MariaDB | Tested with MariaDB 10.11 |
| Oracle Database | Version 11.2 or newer, tested with 11.2, 18c and 26ai. You don't need to install Oracle Client. Columns that hold object types are listed but not shown |
| SQLite | Any database file on your computer |
| DuckDB | Any database file up to DuckDB 2.0. Queries can only read the file itself, so views that load other files don't work |
| CSV, TSV and text files | Any size. Files over 16 MB are read in pieces, so they don't have to fit in memory. Files over 300 MB can't be dragged into a browser tab, so use **Choose file** for those |
| Excel and OpenDocument | `.xlsx`, `.xls`, `.xlsm`, `.xlsb` and `.ods`, up to 300 MB per file. Save larger ones as CSV |
| Folders of these files | Up to 2,000 files at a time, with or without subfolders |

**What Tilik reads from your server.** When you connect PostgreSQL, MySQL or Oracle, Tilik reads only the names and types of tables and columns. The first time you use a table, it reads up to 10,000 rows to recognize what each column holds, and may count the rows and look up the lowest and highest values. It keeps only that summary. On PostgreSQL and Oracle, leave out schemas that you don't need under **Schemas** in the connection.

Uploaded files are copied into a local DuckDB database, `my-files.duckdb`, in Tilik's data folder. To remember a file's location, choose it with the **Choose file** button. A file that you drag in doesn't say where it is, so Tilik asks once, the first time you update it. On Linux, the window for choosing files needs `zenity` or `kdialog`. Copies of peeks are kept there too, up to 5 million rows each.

## Privacy and security

- **Local only, unless you share something.** Tilik listens on `127.0.0.1`, so other computers cannot reach it.
- **Links have their own door.** While at least one dashboard or presentation is shared with a link, Tilik also answers other computers on your network, on port 7400 or the next free one. That door knows only what you shared, and closes when you turn off the last link. Visitors send only filter values and changes to the slides, never SQL.
- **Anyone with the link can see the dashboard.** There is no password. Besides what is drawn, they can read the full results behind its cards, including columns that a chart doesn't show. Columns that you hid in a table are left out. The connection is not encrypted, so others on an untrusted network, such as public Wi-Fi, could read along.
- **Slides open only for the people you let in.** They can read the slides, the notes, and the full results behind the charts, but not the queries or your databases. While **Let them add your peeks** is on, that goes for the results of all your saved peeks, not only the ones on the slides, and for the values in the columns that your filters use. This connection is not encrypted either: someone who listens in on the network could read along, or take over the place of a person you let in.
- **Slides on another computer open apart from your own.** **Open in desktop** starts a second window that never opens your data folder or your databases. It connects only to the address that you agreed to, and sends only your name, what you change on those slides, including pictures you add, what you search for in their filters, and which slide you are on. When you export, it sends the slides back to that address, because the file is made there.
- **Only for your account.** Every time it starts, Tilik makes a new random key and gives it only to its own window and to the browser pages it opens itself. Websites and other accounts on the same computer don't have that key, so Tilik refuses them.
- **Updates use the internet.** Unless you choose a folder or turn updates off in **Settings > Updates**, Tilik asks GitHub for new versions once a day. On Windows and Linux it also downloads them from there. If GitHub can't be reached, Tilik asks its backup server at `tilik.lusalhi.dev` instead. None of your data is sent. Like any website, they see your IP address, and that the request comes from Tilik.
- **Read-only.** Tilik opens your databases in read-only mode. For databases that matter, connect with a user that can only read as well. This matters most on Oracle, where a function already stored in the database can write even inside a read-only query.
- **No login.** Anyone who can use your computer account can open Tilik, and programs that run under your account can read its data folder.
- **Connections to your databases.** For PostgreSQL and MySQL, Tilik uses encryption when the server supports it, but doesn't check the server's certificate. Oracle connections are not encrypted. On a network you don't fully trust, choose **Require, and verify the certificate** when you add the database.
- **Dashboard results are kept.** To open dashboards quickly, Tilik keeps the last results of their cards in `results.db`, in the data folder, until they have not been used for 30 days. You can turn this off in Settings, which also deletes them.
- **Copies are kept on this computer.** Tilik copies a peek only when you ask for it. The copy stays in `my-files.duckdb`, which is not encrypted, until you delete it, permanently delete the peek, or remove its data source.
- **A sent file holds only what it shows.** A PowerPoint or PDF file carries the numbers on its slides, not the rows behind them. People you let in to edit slides can make one too while **Let them export** is on, but only with the pictures and fonts of those slides. Pictures and fonts that you, or people you let in, add to slides are copied into the data folder.
- **Passwords are not encrypted.** Database passwords are saved as plain text in the data folder. Protect that folder like any other secret.

Found a security problem? Please report it in private, as described in [SECURITY.md](../SECURITY.md).

## The data folder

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

## Updates

On Windows and Linux, Tilik updates itself. It gets a new version in the background, then shows **Restart to update**. If you don't press it, the new version is installed the next time you open Tilik. On macOS, Tilik tells you when there is a new version, and you install it yourself. After an update, Tilik shows what is new, once. See it again in **Settings > Updates**.

Choose where updates come from in **Settings > Updates**:

- **GitHub** asks this repository's Releases page once a day. If your network blocks GitHub, Tilik gets the same packages from its backup server, `https://tilik.lusalhi.dev`. If only approved sites work on your network, ask for that address to be allowed.
- **Folder** looks in a folder on your computer or network, for computers without internet access. Put the package from the Releases page there without renaming it. Tilik runs what it finds, so use a folder that only people you trust can change.
- **Off** never looks.

Each update takes the whole package, 30 to 50 MB, from GitHub, the backup server or your folder. Before a new version opens your data, Tilik copies `tilik.db`, which holds your peeks, dashboards and settings, to `tilik-before-update.db` in the data folder. If the new version can't start, Tilik puts back the old version and that copy by itself. Uploaded files are not part of the copy.

Tilik can't replace itself in a folder it may not write to, such as `Program Files`. It then only tells you about the new version.

## What the window needs

Tilik looks the same everywhere, because its interface is written once with [nsh](https://github.com/longbridge/nsh).

Tilik draws its own window on every system, without a web engine, which keeps it light. In a browser, the same interface runs as WebAssembly.

| System | Needs |
| --- | --- |
| Windows | Nothing else |
| macOS | macOS 14 or newer |
| Linux | GTK 4.14 or newer, for example `libgtk-4-1` on Ubuntu 24.04 and Debian 13 |

If GTK on Linux is missing or older, Tilik opens in your browser instead, and everything works there too. You can also choose the browser yourself, on any system, with `--browser`. Let Tilik open the page: an address that you type yourself doesn't show your data.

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
