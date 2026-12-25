# Private Clipboard

A Windows 11 tray app for keeping text and image history on your PC. Written in Rust for x64 Windows.

Press **Win + V** to browse your 30 most recent text and image copies. Pick a thumbnail or text entry, then use **Ctrl + V** in the destination app. The panel follows Windows light, dark, accent and contrast settings.

[Download for Windows x64](https://github.com/Sentinel95/PrivateClipboard/releases/latest/download/PrivateClipboard.zip) · [Release notes and checksum](https://github.com/Sentinel95/PrivateClipboard/releases/latest)

## Get started

1. Extract the ZIP to a folder you plan to keep. Launch `clipboard_tray.exe` as your normal user. The executable is unsigned. It runs without an installer or a Rust installation.
2. Copy a line of text, then take a screenshot with **Win + Shift + S**.
3. Press **Win + V**. Pick the screenshot and paste it into Paint with **Ctrl + V**. Reopen the panel to retrieve the text.
4. Open **Settings** from the three dots to enable **Start at sign-in**, pause capture or change the Win + V setting.

**Upgrading** — Save older items you want to keep before opening the update. The first launch trims active history to the newest 30 entries. Quit the old app from the tray and replace the executable in the same folder to keep your sign-in shortcut working.

## What the app remembers

- Up to 30 distinct items, including Unicode text, screenshots and images copied from browsers or editors.
- Thumbnails with pixel dimensions. Selecting one restores the full-resolution image as PNG and Windows bitmap data.
- A single local PNG, JPEG, BMP or WebP copied from File Explorer. The app keeps a snapshot of the pixels. It skips network paths, cloud placeholders and multiple files.

A duplicate moves to the top of the list. Adding a 31st distinct item removes the oldest. Older images can expire sooner when the cache fills up.

Images are stored as 8-bit-per-channel PNGs. Animation, source metadata and editing layers are omitted. The image cache has a 256 MiB budget. Text entries are limited to 2 MiB. Images can contain up to 36 million pixels with a maximum side of 16,384 pixels. Copied local files and stored PNGs are each limited to 48 MiB.

## Controls

| Key or action | Result |
| --- | --- |
| Win + V | Show or hide history |
| Ctrl + Alt + V | Use the backup shortcut if available |
| Arrow keys, mouse wheel, Page Up or Page Down | Browse entries |
| Home or End | Jump to the newest or oldest entry |
| Click or Enter | Restore that item to the Windows clipboard |
| Ctrl + V in the destination app | Paste the current copy |
| Ctrl + V while the list has focus | Save the current text even if capture is paused |
| F10 or right-click the tray icon | Open settings |
| Esc | Go back or hide the panel |

## Privacy and Windows integration

The app runs offline. Anyone looking at the panel can read its text, including during screen sharing. Some apps flag sensitive copies to exclude them from automatic history. When you open the panel, current text may appear as **Now**. Choosing that row saves it as ordinary, visible text. Closing the panel without selecting it leaves it unsaved. The app cannot recover an unsaved copy after the clipboard is cleared or replaced.

The app stores its files under `%LOCALAPPDATA%\PrivateClipboard`.

| File or folder | Contents |
| --- | --- |
| `history.dpapi` | Text and image index encrypted with Windows DPAPI for the current user. Software running under that account may still read it. |
| `Images` | Cached PNGs and thumbnails, stored unencrypted |
| `preferences.json` | App settings, stored unencrypted |

**Clear history** removes the active entries and cached images. Your original files and the current Windows clipboard stay intact. Legacy recovery files `history.json` and `passwords.dpapi` remain on disk if you upgraded from an older build. The old JSON file may contain plaintext.

Windows Clipboard history works independently. You can turn it off in **Settings → System → Clipboard** if you want to keep only one history.

Windows may reserve Win + V. If regular shortcut registration fails, the app uses a keyboard filter to handle physical Win + V and sends an unassigned key pair to prevent Start from opening. It does not log typed keys. Competing hotkey tools and protected Windows screens can affect the shortcut. Disable **Use Win + V** or choose **Quit Private Clipboard** to release it.

**Start at sign-in** is optional. It uses a per-user Run entry named `PrivateClipboard.Rust.Tray`. Turn that option off before moving or removing the executable.

## Build and test

Use Rust 1.89 or newer with a Windows x64 linker and a resource compiler (Windows SDK `rc.exe` for MSVC or `windres` for MinGW). Run these commands from the repository root in a Developer PowerShell with the compiler on PATH.

```powershell
cargo test --locked --bin clipboard_tray
cargo build --release --locked --bin clipboard_tray
Start-Process .\target\release\clipboard_tray.exe
```

The source and tests are in [src/bin/clipboard_tray.rs](src/bin/clipboard_tray.rs). The portable tests cover image and text storage, thumbnail recovery, keyboard handling, themes, and failed writes. The app itself requires Windows. Test shortcut behavior and pasting in a live Windows session.

Third-party dependency notices are included in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). The Windows download includes the Rust runtime notices.
