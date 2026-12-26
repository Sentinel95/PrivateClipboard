# Private Clipboard

Keep up to 30 recent text snippets and images on your computer. Open history from the Mac menu bar or Windows tray, select an item, then paste it into your app. Each device has its own offline history.

| Platform | Download | Open history | Paste |
| --- | --- | --- | --- |
| macOS 13 or later, Apple silicon and Intel | [PrivateClipboard.dmg](https://github.com/Sentinel95/PrivateClipboard/releases/download/v0.8.0/PrivateClipboard.dmg) | Option + Command + V | Command + V |
| Windows 11 x64 | [PrivateClipboard.zip](https://github.com/Sentinel95/PrivateClipboard/releases/download/v0.8.1/PrivateClipboard.zip) | Win + V | Ctrl + V |

[Windows release notes and checksum](https://github.com/Sentinel95/PrivateClipboard/releases/tag/v0.8.1) · [Mac release notes and checksums](https://github.com/Sentinel95/PrivateClipboard/releases/tag/v0.8.0)

## macOS

Open the DMG, drag **Private Clipboard** into **Applications**, eject the disk image and launch the app. Click the menu-bar icon or press **Option + Command + V**. Type to search, then click a row or press Return. Use the three-dot menu to change the shortcut, pause capture, clear history or enable Open at Login.

The Rust engine encrypts local history with a key stored in macOS Keychain. Text is visible while the panel is open. The Mac build is ad hoc signed and has no Apple notarization. macOS may block it. It was cross-compiled and has not been tested on Mac hardware.

[Mac source, build instructions and privacy details](macos/README.md)

## Windows 11

1. Extract the ZIP to a folder you plan to keep. Launch `clipboard_tray.exe` as your normal user. The executable is unsigned. It runs without an installer or a Rust installation.
2. Copy a line of text, then take a screenshot with **Win + Shift + S**.
3. Press **Win + V**. Pick the screenshot and paste it into Paint with **Ctrl + V**. Reopen the panel to retrieve the text.
4. Open **Settings** from the three dots to enable **Start at sign-in**, pause capture or change the Win + V setting.

**Upgrading** — Save older items you want to keep before opening the update. The first launch trims active history to the newest 30 entries. Quit the old app from the tray and replace the executable in the same folder. If you moved it, open the new copy and choose **Yes** when asked to update the sign-in path. Press **F10** to check **Start at sign-in** and **Use Win + V**. If the startup entry shows **Fix**, click it to use the current copy.

### Startup and wake recovery

Private Clipboard refreshes its shortcuts after sleep, unlock and Explorer restarts. If registration fails, it retries every five seconds. You can also open the panel from the tray or with **Ctrl + Alt + V** if available.

If the history file stays unreadable after retries, the app opens a separate **Recovery history** and leaves the original files in place. Once the main history is readable, it takes priority on the next launch. The two lists stay separate. If both locations fail, the app keeps text only until it exits. Leave the original files in place, including `history.json`.

### What the Windows app remembers

- Up to 30 distinct items, including Unicode text, screenshots and images copied from browsers or editors.
- Thumbnails with pixel dimensions. Selecting one restores the full-resolution image as PNG and Windows bitmap data.
- A single local PNG, JPEG, BMP or WebP copied from File Explorer. The app keeps a snapshot of the pixels. It skips network paths, cloud placeholders and multiple files.

A duplicate moves to the top of the list. Adding a 31st distinct item removes the oldest. Older images can expire sooner when the cache fills up.

Images are stored as 8-bit-per-channel PNGs. Animation, source metadata and editing layers are omitted. The image cache has a 256 MiB budget. Text entries are limited to 2 MiB. Images can contain up to 36 million pixels with a maximum side of 16,384 pixels. Copied local files and stored PNGs are each limited to 48 MiB.

### Controls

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

### Privacy and Windows integration

The app runs offline. Anyone looking at the panel can read its text, including during screen sharing. Some apps flag sensitive copies to exclude them from automatic history. When you open the panel, current text may appear as **Now**. Choosing that row saves it as ordinary, visible text. Closing the panel without selecting it leaves it unsaved. The app cannot recover an unsaved copy after the clipboard is cleared or replaced.

The app stores its files under `%LOCALAPPDATA%\PrivateClipboard`.

| File or folder | Contents |
| --- | --- |
| `history.dpapi` | Text and image index encrypted with Windows DPAPI for the current user. Software running under that account may still read it. |
| `Images` | Cached PNGs and thumbnails, stored unencrypted |
| `preferences.json` | App settings, stored unencrypted |
| `Recovery` | Separate DPAPI index and unencrypted image cache used when the main history is unavailable |

**Clear history** removes the active entries and cached images. Your original files and the current Windows clipboard stay intact. Legacy recovery files `history.json` and `passwords.dpapi` remain on disk if you upgraded from an older build. The old JSON file may contain plaintext.

Windows Clipboard history works independently. You can turn it off in **Settings → System → Clipboard** if you want to keep only one history.

Windows may reserve Win + V. If regular shortcut registration fails, the app uses a keyboard filter to handle physical Win + V and sends an unassigned key pair to prevent Start from opening. It does not log typed keys. Competing hotkey tools and protected Windows screens can affect the shortcut. Disable **Use Win + V** or choose **Quit Private Clipboard** to release it.

**Start at sign-in** is optional. It uses a per-user Run entry named `PrivateClipboard.Rust.Tray`. Turn that option off before moving or removing the executable.

### Build and test on Windows

Use Rust 1.89 or newer with a Windows x64 linker and a resource compiler (Windows SDK `rc.exe` for MSVC or `windres` for MinGW). Run these commands from the repository root in a Developer PowerShell with the compiler on PATH.

```powershell
cargo test --locked --bin clipboard_tray
cargo build --release --locked --bin clipboard_tray
Start-Process .\target\release\clipboard_tray.exe
```

The source and tests are in [src/bin/clipboard_tray.rs](src/bin/clipboard_tray.rs). The portable tests cover image and text storage, thumbnail recovery, keyboard handling, themes, startup paths, failed writes and recovery after wake. The app itself requires Windows. Test shortcut behavior and pasting in a live Windows session.

Third-party dependency notices are included in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). The Windows download includes the Rust runtime notices.
