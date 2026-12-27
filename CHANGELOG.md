# Changelog

## 1.3.0

- Passwords and tokens you copy now stay out of KDE's clipboard history. **Earlier versions said they did this, but did not:** KDE kept every copied password in its history, and in plain text on disk. If you copied passwords or tokens from Santool, clear the history from the clipboard icon in KDE's system tray.
- This now also covers text that you select and copy with Ctrl+C. It works on X11, KDE Plasma, Sway, Hyprland and similar desktops. Where a desktop has no way to do it, such as GNOME on Wayland, Santool now says so instead of promising it.
- A password or token you copied leaves the clipboard when you quit Santool.
- On X11, Santool no longer looks at what a password manager has copied in order to suggest a tool.

## 1.2.0

- Reads Markdown files: double-click one, or run `santool view FILE`. Shows pictures from this computer, follows links, and has a list of headings, search, zoom and automatic reloading. It runs apart from the tools, with the same block on the network.
- The list of tools can be hidden and shown again, with the button at the top left, F9 or Ctrl+B. The choice is remembered. While it is hidden, Ctrl+K still finds a tool.
- The minimise, maximise and close buttons are visible again with GTK themes that draw them from SVG files, as many do on KDE.
- "Light" and "Dark" work next to a personal GTK theme, instead of mixing its colours with their own.
- Clearer panes, errors and lists, and hints in empty panes. The first text box is ready to type in when the window opens.
- The .deb always installs what the tool icons need to be drawn.

## 1.1.0

The first public release.

- 31 offline tools: formatters, converters, encoders, generators, a regex tester, text comparison, Markdown preview, Nepali (BS) and English dates, Nepal land area, units and a calculator.
- The program has the kernel refuse it all network access, and does not start if that fails.
- Closing the window keeps Santool in the tray. Preferences has a setting to turn this off.
- Suggests a fitting tool for copied text, and can clear everything after a time or when hidden.
- Every tool also works on the command line. Run `santool --help`.

Packages are for 64-bit Intel and AMD computers with Ubuntu 24.04, Debian 13, Fedora 41, RHEL 10 or anything newer. Check downloads against `SHA256SUMS.txt`.
