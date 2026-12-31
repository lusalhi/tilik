# Changes

The notes of each release. `tools/package/notes.py` adds the download table and the checksums.

Tilik also shows them after an update: each **name** on a line of its own with the list below it. The first item of each list is the summary, so it has to make sense on its own.

## 0.11.0

**Bring your PowerPoint slides.** Open a PowerPoint file and go on editing it in Tilik, or copy objects in PowerPoint and paste them on a slide. Tables in peeks can now have your own colors, a total row and ranks.

**This is a pre-release.** Automated tests install, update and remove the Windows package on Windows, and start and update the Linux package. Most new features were tried by hand on Linux only, and pasting objects copied in PowerPoint itself has not been tried yet. Nobody has tried Tilik by hand on a Mac yet, and Macs with an Intel processor were not tested. Please open an issue if something does not work.

**Known problems on Windows:** items on a slide can fall behind the pointer when you drag them quickly, and scrolling pages with the mouse wheel can feel heavy.

### Update from 0.10.0

- **Windows and Linux:** Tilik gets this version by itself, also when your network blocks GitHub. Press **Restart to update** when it appears.
- **macOS:** download the new app and put it in place of the old one.

### New in 0.11.0

**PowerPoint**
- Open a PowerPoint file and go on editing it: make new slides and choose **Open from PowerPoint**. Every text, picture and simple shape stays a separate item. Groups stay groups, and a group inside another group becomes part of the outer one. The notes and the template come along. Charts, tables and SmartArt become pictures, or leave an empty spot when Tilik can't draw them. A few unusual shapes are left out. Tilik lists what it could not bring.
- Copy objects in PowerPoint and paste them on a slide in Tilik's window on Windows or macOS. Each text, picture and simple shape becomes an item of its own, and one undo removes them all. In the browser you still paste text or one picture.
- Templates from PowerPoint files with a smaller page, such as those from Google Slides, now have text in the right size. Dashed lines, arrowheads and many more shapes in a template show too.

**Slides**
- Pictures, logos and backgrounds now show on slides in Tilik's window on Windows and Linux. They stayed blank there and only showed in the browser.
- Edit together in Tilik's own window: the page behind an **Edit together** link now has an **Open in desktop** button for people who have Tilik installed. Tilik shows them the address and asks before it connects, and the owner still lets them in. Both computers need the same version of Tilik. The browser keeps working as before.
- People who edit slides with you can export them too, if you turn on **Let them export** under **Edit together**. The PowerPoint or PDF file is saved on their own computer. It is off at first, because a PowerPoint file carries the numbers behind its charts and is easy to pass on.

**Tables in peeks**
- Choose the colors of the header and the total row, and of subtotals in a pivot table.
- Add a total row. Tilik adds up the columns where that makes sense and leaves codes, years and averages empty. With SQL and raw tables it goes by the column's name, so it can be wrong. For each column, choose **Sum**, **Average** or **None** under **Display → Value format**.
- Number the rows, or show their rank. Equal values get the same rank.
- Dashboards, shared peeks, slides and exported files show the same colors, totals and ranks.
- Spread a long table over several slides with **Split across slides**. Each slide repeats the header, and the last one shows the total.

**Dashboards**
- Opening a peek from a filtered dashboard now opens the saved peek, so **Save** changes the one on the dashboard. To keep the filters, choose **Open filtered copy**.

**Excel and CSV files**
- Uploading a large Excel or CSV file takes much less memory. In our test with an Excel file of a million rows, it went from 453 MB to 76 MB.
- An export to Excel that fails, or has more rows than Excel allows, now stops right away.

## 0.10.0

**Edit slides together.** Send a link to people on your network, and edit the same slides at the same time in the browser. Tilik now saves every change to your slides by itself.

**This is a pre-release.** Automated tests install, update and remove the Windows package on Windows, and start and update the Linux package. The browser tests of editing slides together ran on Linux only. Nobody has tried Tilik by hand on a Mac yet, and Macs with an Intel processor and macOS 14 and 15 were not tested. Updating an installed Tilik through the backup server has not been tried yet. Please open an issue if something does not work.

### Update from 0.9.0

- **Windows and Linux:** Tilik gets this version by itself. Press **Restart to update** when it appears.
- **macOS:** download the new app and put it in place of the old one.
- **If your network blocks GitHub:** version 0.9.0 doesn't know the backup server yet. Install this version yourself once, or put its package in your update folder.

### New in 0.10.0

**Edit slides together**
- People on the same network can edit slides with you in their own browser. Choose **Edit together** in the menu of the slides, send them the address, and let them in. They don't need Tilik.
- They can add charts and numbers from your saved peeks, and change the filters you set up. You can turn that off for each presentation.
- They can add pictures from their own computer.
- Charts on slides have the same colors for everyone, and keep them when you open the slides again.
- Two windows with the same slides now follow each other while you type and move things. Undo takes back only your own changes.
- Tilik saves every change to your slides right away, so there is no save button anymore. The version history keeps a version about every ten minutes while you edit.

**Updates**
- If your network blocks GitHub, Tilik now gets new versions from its own backup server. This works from this version on.

**Connected databases**
- Connecting PostgreSQL, MySQL or Oracle is much faster. Tilik used to read rows from every table and view first. Now it only reads the names of tables and columns, and looks at what is inside a table when you first use it.
- Counting rows and finding the lowest and highest values no longer runs on views in those databases, because that can put a heavy load on the server.
- Choose which schemas to read on PostgreSQL and Oracle, under **Schemas** when you connect or in **Edit connection**.

**Memory**
- Tilik gives memory back after you update a copy. It used to keep tens of MB, and on Windows that could grow with each update.
- On Windows, it now also gives memory back after importing a file.

## 0.9.0

**The same light window everywhere.** Tilik now draws its own window on macOS and Linux too, as it already did on Windows, instead of showing a web page inside one. On Windows, the download is now a zip file.

**This is a pre-release.** Automated tests install, update and remove the Windows package on Windows, start and update the Linux package, and open the Mac package on macOS 26 with Apple silicon. Each of them opens a dashboard in Tilik's window. Nobody has tried the new window by hand on a Mac yet, and Macs with an Intel processor and macOS 14 and 15 were not tested. Please open an issue if something does not work.

### Update from 0.8.0

- **Windows:** version 0.8.0 looks for an `.exe` file, so it won't find this version by itself. Download the zip file below, extract it, and run the installer inside once. Your data stays. After this, Tilik updates itself again.
- **Linux:** Tilik gets this version by itself. Press **Restart to update** when it appears.
- **macOS:** this version needs macOS 14 or newer. Download the new app and put it in place of the old one. On an older macOS, stay on 0.8.0.

### New in 0.9.0

**Window**
- On macOS and Linux, Tilik no longer needs the web engine of your system. The window works the same on every system.
- On Linux, the window needs GTK 4.14 or newer, for example Ubuntu 24.04 or Debian 13. Without it, Tilik opens in your browser, and everything works there too. WebKitGTK is no longer used.

**Windows download**
- The installer now comes in a zip file, because some browsers, antivirus programs and networks hold back `.exe` downloads. Updates use the zip file too.
- If your updates come from a folder, put the zip file there without renaming it.

## 0.8.0

**Local data analytics, built in Rust.** Connect a database or drop in a spreadsheet, take a peek without writing SQL, and put what you find on a dashboard. Tilik opens in its own window, runs on your own computer, and needs no account. New in this version: share a dashboard with people on your network.

**This is a pre-release.** The Windows package is installed, updated and removed by an automated test on Windows, which also opens a dashboard in its window. The Linux package is started and updated by a test. On macOS, automated tests pass, but nobody has tried the app by hand on a Mac yet. Sharing a dashboard with a link and moving the data folder were tested on Linux only. Slides were checked in LibreOffice, not in PowerPoint itself. Please open an issue if something does not work.

### Update from an earlier version

- Please update. While an earlier version is open, other accounts on the same computer can reach your data, including saved database passwords.
- **Windows and Linux:** version 0.7.0 gets this version by itself. Press **Restart to update** when it appears.
- **macOS:** download the new app and put it in place of the old one.

### New in 0.8.0

**Share a dashboard with a link**
- People on the same network can open a dashboard in their own browser, with the latest data. Choose **Share link** in the menu of the dashboard and send them the address. They don't need Tilik.
- They can use the filters of that dashboard, but they can't change anything, open other dashboards, or see your database connections.
- The link works while Tilik is open on your computer. Turn it off at any time, in the same place or in **Settings > Data**.
- Anyone on the network who has the link can see the dashboard, and the connection is not encrypted, so don't use it on public Wi-Fi. Windows may ask for permission the first time.

**Security**
- Other accounts on the same computer can no longer reach your data while Tilik is open. Before, a program of another account could ask Tilik for everything in it, including saved database passwords.
- In a browser, Tilik now shows your data only on pages that it opens itself, not when you type the address. Start it with `tilik --browser`, or choose **Open in browser** in the menu of a dashboard.
- After Tilik is opened again, a browser page that was still open reconnects as soon as Tilik opens in that browser.

**Uploading**
- CSV files can now be any size. Before, files over 300 MB were refused. Choose a large file like any other, and Tilik shows how far it is.
- Large CSV files also work inside a folder, when you add to or replace a table, and when you update a table from its file.
- Files over 300 MB can't be dragged into a browser tab. Use **Choose file** for those.

**Menus**
- The menus behind the three dots are shorter, and have the same order for dashboards, peeks, slides and the library.
- Auto-refresh and **Download all rows** open their own list, and the menu shows how often a dashboard refreshes.
- A card on a dashboard can now also be downloaded as JSON.

## 0.7.0

**Maps, slides and pivot tables.** Color a map by country or province, turn a dashboard into slides that follow your data, and build a pivot table by dragging.

**This is a pre-release.** The Windows package is installed, updated and removed by an automated test on Windows, which also opens a dashboard in its window. The Linux package is started and updated by a test. On macOS, automated tests pass, but nobody has tried the app by hand on a Mac yet. Slides were checked in LibreOffice, not in PowerPoint itself, and nobody has used maps or presented slides by hand in the Windows window yet. Moving the data folder is tested on Linux only, and not with a real OneDrive or network folder. Please open an issue if something does not work.

### Update from 0.6.0

- **Windows:** version 0.6.0 looks for a zip, so it won't find this version by itself. Download the installer below and run it once. Your data is found again, and you can delete the old `Tilik.exe`. After this, Tilik updates itself again.
- **Linux:** Tilik gets this version by itself. Press **Restart to update** when it appears.
- **macOS:** download the new app and put it in place of the old one.

### New in 0.7.0

**Maps**
- A new kind of chart: **Map**. Color countries, the 38 provinces of Indonesia or the US states by a number, or show every row with a latitude and longitude as a point.
- Tilik picks the right map from the names in your data. Names in English or Indonesian, codes and common abbreviations are all recognized, and names that are not on the map are listed below it.
- Points can have their own size and color. Group latitude and longitude into ranges to get a grid instead.
- Zoom with the buttons on the map, or with the mouse wheel when the peek is open, and drag to move. Choose **Always start from this view** in **Display** to keep it, also on dashboards and slides.
- The maps come with Tilik and work without internet. They show borders, not streets.

**Slides**
- Make slides from a dashboard or from scratch. Place text, charts, tables, shapes and pictures anywhere, in any color.
- Numbers on slides follow your data, also inside a sentence. Each slide can have its own filter.
- Export to PowerPoint, where text, tables and most charts stay editable, or to PDF. Every export reads your data again first.
- Pick one of six templates or make your own, with your colors, font, logo and kinds of slide. A template can also be made from a PowerPoint file.
- Present full screen, and write notes for each slide.

**Pivot tables**
- Build a pivot table by dragging columns into **Rows**, **Columns**, **Values** or **Filters**. Open **Pivot table** next to **Steps** to start.
- Drag the columns again to move them, or back to the list to take them out. Without dragging, click a column to add or move it.
- A pivot table can now have several groups across the top, and several values next to each other.
- Groups inside groups get their own total, like "Cash total" under its channels. Turn it off with **Total for each group** in **Display**.

**Goals**
- A goal can now take its number from another peek, and changes when that number changes. Choose **Use a number from a peek** in **Display**.
- Dashboard filters do not change a goal that comes from a peek.
- **Number** can have a goal too, and shows how close you are, like "82% of target". It turns green when you reach the goal, or red when a number that should stay low goes over it.
- **Gauge** can take its highest value from another peek.
- Typing a goal line no longer stops after the first digit.

**New names**
- Questions are now called **peeks**, and **Collection** is now **Library**. Everything you saved is still there and works the same, and old bookmarks still open.

**Library**
- Dashboards, slides and peeks each have their own color, and folders stand apart from what is in them. Home uses the same colors.
- Press **Name**, **Kind** or **Updated** to sort the list, and again to turn it around. Tilik remembers your choice.
- Star something right from its row.
- Search results tell you which folder they are in.

**Settings**
- **Settings** now has three parts: **General**, **Data** and **Updates**. Search also finds them by what is inside, like "currency" or "time zone".
- Keep your data on another drive, in a network folder or in a synced folder like OneDrive, with **Change folder** in **Settings > Data**. Several people can use the same folder, but only one at a time. Tilik warns you when it is open on another computer.
- Pick a theme from small pictures, and see right away how numbers, money and dates will look.
- In Tilik's own window, make everything larger or smaller from **Settings** too.

**Look**
- The main buttons are now indigo, like the logo, and so are switches, checkboxes and whatever is selected.
- In narrow windows, titles are no longer squeezed by the buttons next to them on **Data** and its pages, and the choices in **Settings** move below their description.

**Installing and updating**
- After an update, Tilik shows what is new, once. See it again in **Settings > Updates**.
- Tilik for Windows is now one installer instead of a zip. It adds Tilik to the Start menu, does not need an administrator, and can be removed in **Settings > Apps**. Your data stays unless you choose to delete it too.
- The Windows download is smaller, about 37 MB instead of 51 MB.

## 0.6.0

**Local data analytics, built in Rust.** Connect a database or drop in a spreadsheet, ask questions without writing SQL, and put the answers on a dashboard. Tilik opens in its own window, or in your browser if your computer can't show one, and needs no account.

**This is the last version you need to download by hand on Windows and Linux.** From now on, Tilik gets new versions by itself. It has to be in a folder that you can write to, so not in `Program Files`.

**This is a pre-release.** The Windows package is started and updated by an automated test on Windows, and its window has been used on a real Windows computer. The Linux version was opened and tested. On macOS, automated tests pass, but nobody has tried the app itself on a Mac yet. The **Restart to update** button has not been pressed by hand in the Windows window. Please open an issue if something does not work.

### Update from 0.5.0

Close Tilik, then put the new program in place of the old one. Your data stays where it is. Copy the data folder first, so that you can go back if something goes wrong. **Settings** shows where the folder is.

### New in 0.6.0

**Updates**
- Tilik gets new versions from GitHub in the background and shows **Restart to update**. On macOS it only tells you.
- For computers without internet access, choose a folder instead, on the computer or on your network. You can also turn updates off. All of this is in **Settings > Updates**.
- If a new version can't start, Tilik puts back the old one, along with your questions, dashboards and settings.

**A new interface**
- The interface is now written in Rust with [nsh](https://github.com/longbridge/nsh). On Windows, Tilik draws its own window and no longer needs WebView2.
- Tilik still opens in your browser if you prefer, with `--browser`.

**Dashboards**
- Split a dashboard into tabs, open another dashboard by clicking a card, and let one filter narrow the choices of another.
- A dashboard shows its last results right away, then updates them.
- Version history: look at earlier versions of a question or dashboard, and go back to one.

**Questions and charts**
- Compare a result with an earlier period, with the change in percent.
- New charts: **Waterfall** and **Box plot**. Charts can show trend lines, and table cells can be colored by rules.
- Build on a saved question, also inside SQL.

**Your files**
- Keep a copy of a question on this computer, and join it with your own files or with another database.
- **Update from file** reads a changed file again, and **Import from folder** combines many files into one table.
