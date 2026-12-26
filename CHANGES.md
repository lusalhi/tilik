# Changes

The notes of each release. `tools/kemas/catatan.py` adds the download table and the checksums.

## Next

**Maps**
- A new kind of chart: **Map**. Color countries, the 38 provinces of Indonesia or the US states by a number, or show every row with a latitude and longitude as a point, with its own size and color.
- Tilik picks the right map from the names in your data. Names in English or Indonesian, codes and common abbreviations are all recognized, and names that are not on the map are listed below it.
- Zoom with the buttons on the map, or with the mouse wheel when the peek is open, and drag to move. Choose **Always start from this view** in **Display** to keep it, also on dashboards and slides.
- The maps come with Tilik and work without internet. They show borders, not streets.

**Slides**
- Make slides from a dashboard or from scratch. Place text, charts, tables, shapes and pictures anywhere, in any color.
- Numbers on slides follow your data, also inside a sentence. Each slide can have its own filter.
- Export to PowerPoint, where text, tables and most charts stay editable, or to PDF. Every export reads your data again first.
- Pick one of six templates or make your own, with your colors, font, logo and kinds of slide. A template can also be made from a PowerPoint file.
- Present full screen, and write notes for each slide.

**Installer for Windows**
- Tilik for Windows is now one installer instead of a zip. It adds Tilik to the Start menu, does not need an administrator, and can be removed in **Settings > Apps**. Your data stays unless you choose to delete it too.
- The download is smaller, about 37 MB instead of 51 MB.
- Version 0.6.0 on Windows looks for the zip, so it won't find this version by itself. Download the installer once. Your data is found again, and you can delete the old `Tilik.exe`.

**New names**
- Questions are now called **peeks**, and **Collection** is now **Library**. Everything you saved is still there and works the same, and old bookmarks still open.

**Library**
- Folders now stand apart from what is in them, and dashboards, slides and peeks each have their own color, with columns for the kind and the last change. Home uses the same colors.
- Press **Name**, **Kind** or **Updated** to sort the list, and again to turn it around. Tilik remembers your choice.
- Star something right from its row.
- Search results tell you which folder they are in.

**Look**
- The main buttons are now indigo, like the logo, and so are switches, checkboxes and whatever is selected.

**Narrow windows**
- Titles are no longer squeezed by the buttons next to them on **Data** and its pages, and the choices in **Settings** move below their description.

**Pivot tables**
- Build a pivot table by dragging: open **Pivot table** next to **Steps**, then drag columns into **Rows**, **Columns**, **Values** or **Filters**. Drag them again to move them, or back to the list to take them out. Without dragging, click a column to add or move it.
- A pivot table can now have several groups across the top, and several values next to each other.
- Groups inside groups get their own total, like "Cash total" under its channels. Turn it off with **Total for each group** in **Display**.

**Goals**
- A goal can now take its number from another peek: choose **Use a number from a peek** in **Display**. It changes when that number changes, also on dashboards. Dashboard filters do not change the goal.
- **Number** can have a goal too, and shows how close you are, like "82% of target". It turns green when you reach the goal, or red when a number that should stay low goes over it.
- **Gauge** can take its highest value from another peek.
- Typing a goal line no longer stops after the first digit.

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
