<p align="center"><img src="data/icons/scalable/apps/local.Santool.svg" width="96" alt="Santool logo"></p>

<h1 align="center">Santool</h1>

<p align="center">Offline developer tools for Linux, in one window and on the command line.</p>

<p align="center"><img src="docs/screenshots/json.png" width="680" alt="The JSON formatter, with the list of tools on the left"></p>

<p align="center"><img src="docs/screenshots/markdown.png" width="680" alt="The Markdown preview in the dark theme"></p>

## Tools

| Group | Tools |
| --- | --- |
| Convert | JSON and YAML, JSON and CSV, timestamp, number base, cron schedule |
| Encode and decode | Base64 text and images, URL, HTML entities, GZip, JWT, certificates, QR codes |
| Format | JSON, SQL, XML |
| Generate | UUID, password, hash and checksum |
| Color | converter, palettes, contrast, colors of a picture |
| Text and test | regex, JSONPath, compare text, compare lists, escape, case and lines, XML validator, Markdown preview |
| Nepal and everyday | Nepali (BS) and English dates, land area, units, calculator |

**F9** or **Ctrl+B** hides the list of tools and brings it back, and **Ctrl+K** finds a
tool either way. The menu lists the other keyboard shortcuts.

## Reading Markdown files

Santool can open `.md` files like a picture or PDF viewer does. Right-click one,
choose *Open With*, pick **Santool Markdown Viewer** and make it the default. Or run
`santool view README.md`.

<p align="center"><img src="docs/screenshots/viewer.png" width="680" alt="A Markdown file with a picture, a list and a table, open in the viewer"></p>

It shows pictures stored on your computer, including SVG. Pictures on the internet
are only named, because nothing is ever downloaded. Web links open in your browser
when you click them, other Markdown files open in the same window, and any other file
is shown in its folder rather than opened.

The viewer is a process of its own, so a document from someone else never shares
memory with the passwords or tokens you enter into the tools.

## Picking colors

`santool color` lets you click on any point of the screen and copies its color.
To start it with a key, turn on *Shortcut to pick a color* in Preferences; it works
while Santool is in the tray. It is also in the tray menu, and in the application menu
as **Santool Color Picker**, which your desktop's own shortcut settings can start
even when Santool isn't running.

<p align="center"><img src="docs/screenshots/picker.png" width="680" alt="The color picker over a palette: a pipette, and beside it a box with the color, its HEX code and its name"></p>

On KDE Plasma, a box beside the pointer shows the color under it while you move. The
mouse wheel enlarges the pixels around the pointer, Enter picks like a click does, and
Esc or a right click cancels. Preferences sets the format, HEX to begin with, and
whether to show the color in every format afterwards.

Other desktops use their own picker, and one that has none for other programs can't
be used. Most of them only let a window copy something after a key or a click, so
there a small window opens where you press Enter.

## Copying text from the screen

`santool extract` copies text that can't be selected: in a picture, a video, a scanned
document or an error message. Draw a box around it, and the text is copied when you let
go. Esc or a right click cancels. It reads English and Nepali, also mixed in one line.

<p align="center"><img src="docs/screenshots/extract.png" width="680" alt="A box drawn around three lines of English and Nepali text; the rest of the screen is darker"></p>

To start it with a key, turn on *Shortcut to copy text* in Preferences; it works while
Santool is in the tray. It is also in the tray menu, and in the application menu as
**Santool Text Extractor**. It needs KDE Plasma; other desktops aren't supported yet.

Santool recognizes the text with
[Tesseract](https://github.com/tesseract-ocr/tesseract), a free and open-source engine.
It works offline, on your own computer: nothing is sent over the internet.

The `.rpm` and `.deb` packages install Tesseract with English and Nepali, unless your
package manager is set to skip recommended packages. If you use the AppImage or the
`.tar.gz`, install Tesseract 5 and the languages you need from your distribution:

| Language | Fedora | Ubuntu, Debian |
| --- | --- | --- |
| English | `tesseract-langpack-eng` | `tesseract-ocr` |
| Nepali | `tesseract-langpack-nep` | `tesseract-ocr-nep` |

Any other language that Tesseract has can be added the same way. Preferences lists the
installed ones, and lets you choose which to look for.

Ordinary text is read well. Check code before you use it: `|` or `a` may come out as
another character, and the spaces at the start of a line are lost.

## Privacy

- **No network.** At startup the program has the kernel refuse it every internet
  socket, using a seccomp filter ([src/isolation.rs](src/isolation.rs)). If that
  fails, it doesn't start.
- **The screen is only read when you ask for it**, to pick a color or to copy text. On
  KDE Plasma a separate program, `santool-screen`, takes a picture of the screen when
  you start, and keeps it in memory until you have chosen. All it hands over is one
  color, or the text in the box ([src/screen/](src/screen/mod.rs)). Tesseract runs
  inside it, so it has no network either. For colors you can turn off *Show the color
  while picking*: then your desktop does the picking, and Santool doesn't read the
  screen.
- **Nothing saved.** Only preferences are stored, in `~/.config/santool/settings.json`.
- **No plugins, accounts, telemetry or update checks.**

Text you copy is visible to other programs, as with any clipboard. What you copy from
the Password and JWT tools is marked as secret, the way password managers do it, and
Preferences can have everything marked. KDE's clipboard history leaves marked copies
out, and so can any other that knows the marker.

- Marking works on X11, and on Wayland with KDE Plasma and other desktops that let
  programs manage the clipboard, such as Sway and Hyprland. GNOME on Wayland doesn't.
  Where it can't be done, Santool says so when you copy.
- A marked copy is gone from the clipboard once you quit Santool, because nothing
  else has kept it.
- Selecting text also makes it available to a middle click, without the marker. KDE
  keeps such selections in its history only if you turn that on.

## Install

Download from the [releases page](https://github.com/santbohara/santool/releases).
The packages are for 64-bit Intel and AMD computers.

| System | Command |
| --- | --- |
| Fedora 41, RHEL 10 or newer | `sudo dnf install ./santool-<version>-linux-x86_64.rpm` |
| Ubuntu 24.04, Debian 13 or newer | `sudo apt install ./santool-<version>-linux-x86_64.deb` |
| Any with glibc 2.39 or newer | `chmod +x santool-<version>-linux-x86_64.AppImage`, then run it |
| Any with GTK 4.14, libadwaita 1.5 and GtkSourceView 5 | unpack the `.tar.gz` and put `santool` and `santool-screen` in the same folder on your `PATH` |

On RHEL, GtkSourceView 5 may need an extra repository such as EPEL. The packages
are not signed; check them against `SHA256SUMS.txt`.

## Command line

```bash
cat data.json | santool json
santool hash --expected 9f86d0... image.iso
santool nepali-date
santool view README.md
santool color --format rgb
santool extract --print
santool palette '#1b8ac4' --export css-variables
santool --help
```

## Build

Needs [rustup](https://rustup.rs) or Rust 1.92, and the development packages for
GTK 4, libadwaita and GtkSourceView 5. `packaging/linux/setup.sh` installs them on
Ubuntu and Debian.

```bash
cargo test
cargo run --release
```

`packaging/cliptest.sh` copies passwords in a private, invisible Plasma desktop and
checks that they stay out of its clipboard history. It needs KDE Plasma and
wl-clipboard, so run it before a release: GitHub only runs the tests.

`packaging/linux/package.sh` makes every package on Ubuntu 24.04.
`packaging/build-rpm.sh` makes an RPM for the Fedora version it runs on.

To add a tool, describe it in one of the files in `src/tools/`: the window and the
command line both pick it up. Icons and the logo are drawn by `data/draw.py`.

## Release

Set the version in `Cargo.toml`, run `cargo build` so `Cargo.lock` follows, add a
section for it to `CHANGELOG.md` (it becomes the release notes), commit, then push
a matching tag such as `v1.1.0`. GitHub Actions builds the packages, tries each on
a clean system and publishes them. Running the Release workflow by hand does the
same without publishing.

## License

See [LICENSE](LICENSE).
