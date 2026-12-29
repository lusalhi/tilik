# Security

## Report a problem

Please don't open a public issue for a security problem. Go to the [Security tab](https://github.com/lusalhi/tilik/security) and choose **Report a vulnerability**, so that only the maintainers can read it. If you don't see that button, open an issue that only says you found a security problem, without the details.

It helps to include:

- your system and the Tilik version, from `tilik --version`
- the steps that show the problem, with made-up data
- what someone could do with it

Leave out real passwords and data.

## Supported versions

Only the [latest release](https://github.com/lusalhi/tilik/releases) gets security fixes. Tilik for Windows and Linux updates itself unless that is turned off.

## What Tilik should protect against

These are problems worth reporting:

- A website, another computer, or another account on the same computer can read your data or control Tilik.
- Someone with the link to a shared dashboard can see or do more than that dashboard shows and its filters allow, such as reading another table, seeing the SQL, or opening another dashboard. The same goes for someone who uses a link after it was turned off.
- Someone with the link to shared slides can read or change them before you let them in or after you removed them, or can do more than edit those slides, such as seeing a query, or reading a peek that isn't on them while **Let them add your peeks** is off.
- A website or a `tilik://` link makes Tilik connect to an address before you agree to it, start with other options, or reach the Tilik on your own computer.
- The computer behind an **Edit together** link can read your dashboards, slides or files, or run code, when you open its slides in Tilik's window.
- A file you open in Tilik, such as a CSV, Excel, PowerPoint, picture or font file, or an answer from a database, makes Tilik run code or touch files it shouldn't.
- Someone you let in to shared slides can export them while **Let them export** is off, can get a picture, a font or a file from your computer that isn't part of those slides, or can use an export to stop Tilik or to make your computer run out of memory.
- Tilik changes something in a database that you only connected to.
- Tilik installs an update that didn't come from the place you chose in **Settings > Updates**.

## Known limits

The [guide](docs/guide.md#privacy-and-security) explains how Tilik handles your data. These limits are known:

- **Your own account is trusted.** Programs that run under your account, and administrators of the computer, can read the data folder. Database passwords are saved there as plain text.
- **A shared data folder is open to everyone who can read it**, including the database passwords in it.
- **A link to a dashboard is the only key to it.** Anyone on the network who has the link can open the dashboard and read the full results behind its cards, except columns that are hidden in a table. The connection is plain HTTP, so someone who can listen in on the network can see the link and the data.
- **The link to slides is plain HTTP too.** People need your permission to get in, but someone who can listen in on the network can read the slides and act as a person you let in, until you remove that person or close Tilik.
- **Connections to databases are not checked by default.** PostgreSQL and MySQL are encrypted when the server supports it, but Tilik doesn't check the server's certificate. Oracle is not encrypted. Choose **Require, and verify the certificate** in the connection to change that.
- **Read-only depends on the database too.** On Oracle, a function that is already stored in the database can write even inside a read-only query. Connect with a user that can only read.
- **Packages and updates are not signed.** Tilik checks a downloaded update against the SHA-256 checksum that GitHub publishes for it. That catches a damaged download, but not someone who takes over the GitHub account. The list on the backup server, `tilik.lusalhi.dev`, is signed, and Tilik refuses one that isn't signed with its own key. An update folder has no checksum, so use one that only people you trust can change.
