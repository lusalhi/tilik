TILIK FOR LINUX (64-bit, x86)

Start
  Option 1: run ./tilik in a terminal. Tilik opens in its own window.
  Option 2: run ./install.sh once. After that Tilik is in your
            applications menu and opens with one click. The button
            "Open in desktop" on a page with shared slides works too.

If Tilik opens in your browser instead of its own window
  The window needs GTK 4.14 or newer. Ubuntu 24.04, Mint 22, Debian 13 and
  Fedora 40 are new enough, and so are later versions. Many desktops already
  have it. If yours does not, install it and open Tilik again:
    Ubuntu, Debian, Mint : sudo apt install libgtk-4-1
    Fedora               : sudo dnf install gtk4
    Arch                 : sudo pacman -S gtk4
  On an older system Tilik keeps using your browser. Everything works there.

Stop
  Close the window. In the browser: Settings > Quit Tilik.

Uninstall
  ./install.sh --remove   (your data is kept)

Updates
  Tilik gets new versions by itself and shows "Restart to update".
  Choose GitHub, a folder, or off in Settings > Updates. Tilik runs what it
  finds in the folder, so use one that only people you trust can change.
  If you may not write to the folder that holds the program, Tilik only
  tells you about the new version.

Your data
  Stored in ~/.local/share/tilik. To make a backup, close Tilik first,
  then copy that folder.
  Tilik can only be opened from this computer, not from the network.
  Database passwords are saved in that folder without encryption.
