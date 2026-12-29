# Private Clipboard

Private Clipboard saves text and images locally. Open history from the Windows tray or Mac menu bar, select an item, then paste it into your app. Each device keeps its own history.

**macOS 0.9.10 and Windows 0.9.9** keep a searchable, encrypted history without a fixed entry count or age limit. On both platforms, **Clear History** is on the main panel. Confirming removes every saved item in the active history, including items hidden by a search.

| Platform | Download | Open history | Paste |
| --- | --- | --- | --- |
| macOS 13 or later, Apple silicon and Intel | [Universal DMG](https://github.com/Sentinel95/PrivateClipboard/raw/refs/heads/main/downloads/macos/0.9.10/PrivateClipboard-0.9.10-macOS-universal.dmg) | Option + Command + V | Command + V |
| Windows 11 x64 | [Setup EXE](https://github.com/Sentinel95/PrivateClipboard/raw/refs/heads/main/downloads/windows/0.9.9/PrivateClipboard-0.9.9-x64-Setup.exe) · [MSI](https://github.com/Sentinel95/PrivateClipboard/raw/refs/heads/main/downloads/windows/0.9.9/PrivateClipboard-0.9.9-x64.msi) · [Portable ZIP](https://github.com/Sentinel95/PrivateClipboard/raw/refs/heads/main/downloads/windows/0.9.9/PrivateClipboard-0.9.9-x64-portable.zip) | Win + V | Ctrl + V |

[Mac notes](macos/README.md) · [Mac checksums](https://github.com/Sentinel95/PrivateClipboard/raw/refs/heads/main/downloads/macos/0.9.10/SHA256SUMS-macOS.txt) · [Windows checksums](https://github.com/Sentinel95/PrivateClipboard/raw/refs/heads/main/downloads/windows/0.9.9/SHA256SUMS-Windows.txt)

Use one Windows installer. **Setup EXE** is recommended if a previous MSI showed error 2721. Both installers ask for confirmation before closing the running app. The Mac DMG uses drag and drop.

## macOS

**0.9.10** fixes a second click that could immediately reopen history when the panel lost focus. It keeps the 0.9.9 history database and preferences.

Quit the old app from the menu bar before replacing it in **Applications**. If you might need to go back to 0.8.0, back up your existing Mac history first. The 0.9.5 history format carries over. Upgrading from 0.8.0 migrates the file on first launch.

Open the DMG, drag **Private Clipboard** into **Applications**, eject the disk image and launch the app. Click the monochrome menu-bar icon again to hide the same panel. Right-click for **Check for Updates** and optional daily checks. The Mac check reads the public download manifest from GitHub without sending clipboard contents. Click the menu-bar icon or press **Option + Command + V**. Type to search and press **Command + A** to select the query. Click a row or press Return to restore it, then paste with **Command + V**.

The Rust engine encrypts local history with a key stored in macOS Keychain. Text is visible while the panel is open. The Mac build is ad hoc signed and has no Apple notarization. macOS may block it. It was cross-compiled and has not been tested on Mac hardware.

[Mac source, build instructions and privacy details](macos/README.md)

## Windows 11

### Windows 0.9.9

**Setup closes the running app after you confirm.** You can leave the panel open or keep it hidden in the tray. Cancel before clicking Install to leave your current copy running. The installer waits up to 20 seconds for the app to exit before replacing files. If the app is busy or needs attention, finish the open dialog and retry. The installer never force-kills a process. Choose **Launch Private Clipboard** on the Finish page to reopen it.

If Windows shows error 2721, use the x64 Setup EXE instead. It asks for confirmation, closes the same running copy directly, and installs the identical MSI without loading the shutdown action from the installer database. Use one installer only.

Setup uses a per-user Windows Installer action before file validation. It checks the app window, executable name, process identity and Windows user, then requests shutdown. Older copies leave their message loop and finish pending history writes. Starting with 0.9.8, the app supports a dedicated setup exit request that performs normal tray cleanup.

Click the tray icon once to show history and again to hide it. Version 0.9.7 introduced a fix that recognizes when the taskbar or hidden-icons menu already dismissed the panel before the click arrived. Right-click opens Settings. Hiding the panel clears the search and leaves capture running unless paused.

**Check for updates** in Settings contacts GitHub once. **Daily update notifications** are off by default. If you enable them, the app checks immediately and about once every 24 hours while running. The Windows notification links to the release page. If Windows suppresses alerts, check Settings for the available version. Select **View** to open the release in your browser, then download the MSI or ZIP. The app never downloads or installs an update on its own.

For publishers, create a stable GitHub Release tagged `vX.Y.Z` with an uploaded `PrivateClipboard-X.Y.Z-x64.msi`. A commit, draft, prerelease or Mac-only release does not trigger a Windows alert. The checker picks the highest matching numeric version among the 30 most recent releases. It compares versions on this PC and uses a fixed GitHub repository address.

### What changed since 0.8.1

- **History** keeps saved text and images without an entry count or age limit. Text, full images and thumbnails are encrypted in the [local database](#privacy-and-windows-integration).
- **Search** filters saved text as you type. Click to position the caret, drag to select text, or press **Ctrl + A** and type to replace the keyword. Closing the panel clears the search and its undo history.
- **Clear history** replaces the shortcut label above the search box. It is disabled when history is empty. The command was removed from Settings. **Win + V** still opens the panel.
- **Installation** uses a per-user MSI wizard with explicit confirmation, an optional desktop shortcut, repair and removal. The app, tray, shortcuts and Installed Apps use the same monochrome clipboard artwork.

**Clearing history affects every saved item in the active database, including items hidden by a search.** Choose **No** (the default) to keep your search and history. Choose **Yes** to delete the saved text, images and thumbnails. Your current Windows clipboard and backups stay intact.

### Install or upgrade to 0.9.9

Windows downloads are unsigned. Choose the EXE for a short confirmation dialog or the MSI for the full wizard. The portable ZIP requires manual replacement.

1. For an MSI upgrade you can leave the app running. For a portable ZIP, choose Quit Private Clipboard before replacing files. Keep a secure backup of the old data directory before upgrading if you may need to roll back.
2. Double-click the unsigned x64 MSI. Click **Next**, review the installation folder and optional desktop shortcut, then click **Next** and **Install**. Select **Launch Private Clipboard** before clicking **Finish** or open the app from Start. Both checkboxes start unchecked. The portable ZIP also works. Extract it to a permanent folder before running `clipboard_tray.exe`. Use only one copy.
3. If prompted, update the sign-in path. F10 opens Settings. Check **Use Win + V** and **Start at sign-in**. Use **Fix** if needed.
4. Copy text or a screenshot. Press **Win + V** and type a keyword to filter saved text. Click a result or press Enter, then paste into your destination with **Ctrl + V**.

**Upgrade** — Versions 0.9.0 through 0.9.9 share the same history format. On first launch with a pre-0.9.0 store, the app imports existing Windows history, reopens the encrypted database, checks the migrated records and image bytes, then replaces the old index. Keep enough free space for both copies during migration. Previously discarded entries cannot be recovered. Older app versions cannot read the new format.

### Startup and wake recovery

Private Clipboard refreshes its shortcuts after sleep, unlock and Explorer restarts. If registration fails, it retries every five seconds. You can also open the panel from the tray or with **Ctrl + Alt + V** if available.

If the history file stays unreadable after retries, the app opens a separate **Recovery history** and leaves the original files in place. Once the main history is readable, it takes priority on the next launch. The two lists stay separate. If both locations fail, the app keeps text only until it exits. Leave the original files in place, including `history.json`.

### What the Windows app remembers

- Distinct entries including Unicode text, screenshots and images copied from browsers or editors.
- Thumbnails with pixel dimensions. Selecting one restores the full-resolution image as PNG and Windows bitmap data.
- A single local PNG, JPEG, BMP or WebP copied from File Explorer. The app keeps a snapshot of the pixels. It skips network paths, cloud placeholders and multiple files.

A duplicate moves to the top of the list. New entries do not evict earlier entries. Disk usage grows until you clear history. All saved text is loaded in memory for search, so very large histories also use more RAM and take longer to open and filter. Only a small set of decoded thumbnails is cached in memory.

Images are stored as 8-bit-per-channel PNGs. Animation, source metadata and editing layers are omitted. Text entries are limited to 2 MiB. Images can contain up to 36 million pixels with a maximum side of 16,384 pixels. Copied local files and stored PNGs are each limited to 48 MiB.

### Controls

| Key or action | Result |
| --- | --- |
| Win + V | Show or hide history |
| Ctrl + Alt + V | Use the backup shortcut if available |
| Type a keyword | Search full saved text, ignoring case. Images have no OCR. |
| Backspace or Esc | Edit or clear the current search |
| × inside the search field | Clear the query only |
| Clear history above the search field | Ask before deleting all saved entries in the active history |
| Up and Down, mouse wheel, Page Up or Page Down | Browse entries |
| Ctrl + A or Ctrl + F | Select the entire search query |
| Mouse drag or Shift + Left/Right | Select part of the query |
| Left, Right, Home or End | Move within the query |
| Ctrl + V after clicking the field, pressing Ctrl + F or typing | Paste into search |
| Click or Enter | Restore that item to the Windows clipboard |
| Ctrl + V in the destination app | Paste the current copy |
| Ctrl + V immediately after opening history | Save the current text even if capture is paused |
| F10 or right-click the tray icon | Open settings |
| Esc | Go back or hide the panel |

### Privacy and Windows integration

Clipboard capture and search work offline. Only user-requested or explicitly enabled checks contact api.github.com over HTTPS. GitHub sees the request, app name and network IP address. The check sends no clipboard content, search queries, user ID or installed version. Opening the release page uses your normal browser. Anyone looking at the panel can read its text, including during screen sharing. Some apps flag sensitive copies to exclude them from automatic history. When you open the panel, current text may appear as **Now**. Choosing that row saves it as ordinary, visible text. Closing the panel without selecting it leaves it unsaved. The app cannot recover an unsaved copy after the clipboard is cleared or replaced.

The app stores its files under `%LOCALAPPDATA%\PrivateClipboard`.

| File or folder | Contents |
| --- | --- |
| `history.dpapi` | SQLite database with encrypted text, image details, full PNGs and thumbnails. Windows DPAPI protects a random database key for the current account. |
| `preferences.json` | Settings, update check timestamp and last notified version in plain text |
| `Recovery` | Separate encrypted database if primary storage is unreadable |
| `history.legacy.dpapi` | Optional account-protected backup of earlier JSON |
| `passwords.dpapi` | Older protected data left in place if present |

Each record uses XChaCha20-Poly1305 with a new random 24-byte nonce. Authentication includes the row ID and field type. SQLite receives encrypted clipboard payloads. Database structure, order, counts and approximate sizes remain visible. Search queries stay in memory and clear when the panel closes. Programs running under your Windows account can access the data. A copy of the file alone may be unreadable after reinstalling Windows.

The upgrade removes migrated app-owned PNG files after checking them and preserves legacy JSON as a verified DPAPI backup. Files that could not be migrated, orphaned files and recovery folders can still contain old plaintext. If migration shows a warning, preserve those files until you check your history. Removing a file does not guarantee secure erasure.

**Clear history** deletes entries in the active database. It leaves backups, other stores, your Windows clipboard and original files intact. Before uninstalling, turn off **Start at sign-in**. Uninstalling keeps your history.

Windows Clipboard history works independently. You can turn it off in **Settings → System → Clipboard** if you want to keep only one history.

Windows may reserve Win + V. If regular shortcut registration fails, the app uses a keyboard filter to handle physical Win + V and sends an unassigned key pair to prevent Start from opening. It does not log typed keys. Competing hotkey tools and protected Windows screens can affect the shortcut. Disable **Use Win + V** or choose **Quit Private Clipboard** to release it.

**Start at sign-in** is optional. It uses a per-user Run entry named `PrivateClipboard.Rust.Tray`. Turn that option off before moving or removing the executable.

### Build and test

Use Rust 1.89 or newer, a Windows x64 linker, a C compiler for bundled SQLite and a resource compiler (Windows SDK `rc.exe` or MinGW `windres`). In Developer PowerShell run

```powershell
cargo test --release --locked -- --include-ignored
cargo build --release --locked --bin clipboard_tray
```

The extended image test writes about 280 MiB. On Linux the tests use a temporary wrapping key. Windows tests use DPAPI. For a native installer check in a disposable clean Windows account, run `installer/test-windows.ps1 -Msi <path-to-msi>` from PowerShell. It runs the Rust tests and opens the full wizard for cancellation, installation and removal. Follow the prompts in PowerShell. The script checks the shortcut, installed version and cleanup. Separately verify Win + V, typing, selection, paste, sleep and sign-in on a Windows desktop.

### Checking the Windows 0.9.9 changes

Use a disposable Windows account. Run `installer/test-windows.ps1 -Msi .\PrivateClipboard-0.9.9-x64.msi -PreviousMsi .\PrivateClipboard-0.9.7-x64.msi` for the running-app upgrade test. It checks cancellation, the old process exiting and the installed version. Test with nonsensitive clipboard data only.

1. Quit any previous copy, start this build with `--tray` and verify **Version 0.9.9** in Settings. With the icon beside the clock, left-click it to open history, wait a second, then click again. Check that history stays hidden and the next click opens it again.
2. Repeat from the hidden-icons menu. Reopen the menu if necessary and wait before selecting the icon. If moving focus already dismissed history, the same gesture should leave it hidden. Try a long press and a rapid pair of clicks. Check that there is only one panel.
3. Open Settings with a right-click and dismiss it with a left-click. Open history, switch to another application, then check that the next tray click opens history normally.
4. Open Settings and choose Check for updates while disconnected. The panel should remain interactive and display an error. Repeat online. Check the version shown against the stable Windows releases.
5. Cancel the daily prompt and confirm the setting stays off. Enable daily checks, reopen the app and check persistence. Disable them again. Verify Settings never starts an installer.

### Verification for 0.9.9

All 96 Windows project tests passed on Linux. The Windows x64 app and test executable cross-compiled. Offline Wine tests covered both final installers upgrading a running 0.9.7, canceling before installation, restoring saved text after the upgrade, and loading the setup action. Native Windows 11 verification is still needed, including for error 2721, DPAPI, system hotkeys and focus.

To check **Clear history**, use a disposable test account. Copy two text entries and one image, then search for one entry. Choose **Clear history** and press Enter. The default **No** should keep all three entries and the query. Repeat and choose **Yes**. The search should reset, the list should be empty and the button should be disabled. Paste into another app to confirm the current clipboard still works.

### Check the search field on Windows

1. Open the history panel with **Win + V**. With blinking enabled in Windows, check for a blinking vertical line to the left of the placeholder before typing. Hover over the field and verify the I-beam pointer.
2. Type `iWWW`. Check that the caret follows the narrow and wide letters. Press Backspace three times and verify it returns to the end of `i`.
3. Press **Ctrl + A** and type to replace the keyword. Drag across part of it and press Delete. Type a long keyword. The end of the text and the caret should remain visible, clear of the × button. Click ×, then type a new keyword and press Esc. Each action should restore the placeholder and caret.
4. Press F10 to enter Settings, then Esc to return. Confirm that the caret appears only on the history panel. Switch to another application and reopen the panel. Verify the empty field is ready for typing.
5. Repeat with Windows display scaling above 100% and a different theme. If caret blinking is turned off in Windows, expect a steady caret.

### Package the MSI, alternate Setup EXE and portable ZIP

On Linux use MinGW-w64 with `x86_64-w64-mingw32-gcc-posix` and `x86_64-w64-mingw32-windres` to compile the setup helper and alternative installer, the Rust Windows GNU target, Python 3, wixl and msitools. Keep the tab-separated files in installer/ui intact, including empty fields. The packaging script checks the wizard sequence, navigation, opt-in defaults and installer tables and byte-compares the extracted payload.

```sh
cargo test --locked --release -- --include-ignored
cargo build --locked --release --target x86_64-pc-windows-gnu
python3 installer/package.py target/x86_64-pc-windows-gnu/release/clipboard_tray.exe dist
```

The MSI installs under `%LOCALAPPDATA%\Programs\Private Clipboard` and adds a Start menu shortcut. No separate SQLite or Rust installation is needed. Third-party notices are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).


### Windows icon

The icon is embedded in the EXE as resource group 101. The package includes 11 sizes from 16 to 256 pixels. The same clipboard shape is used for the tray. To regenerate the ICO after editing the shape, compile `installer/make-icon.rs` using Rust 2024 and run the helper from the repository root. The packaging tests compare each icon resource against `app.ico` and verify the shortcut and Installed Apps icon stream in the MSI.
