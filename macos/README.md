# Private Clipboard 0.9.10 for Mac

Private Clipboard runs in the menu bar on macOS 13 or newer. The universal app includes Apple silicon and Intel builds. Clipboard capture, search and storage work offline. Your Windows history stays on Windows.

[Universal DMG](https://github.com/Sentinel95/PrivateClipboard/raw/refs/heads/main/downloads/macos/0.9.10/PrivateClipboard-0.9.10-macOS-universal.dmg) · [Mac source ZIP](https://github.com/Sentinel95/PrivateClipboard/raw/refs/heads/main/downloads/macos/0.9.10/PrivateClipboard-0.9.10-macOS-source.zip) · [SHA-256 checksums](https://github.com/Sentinel95/PrivateClipboard/raw/refs/heads/main/downloads/macos/0.9.10/SHA256SUMS-macOS.txt)

## What changed in 0.9.10

A second menu-bar click could hide history and immediately reopen it. The controller now keeps track of the open panel independently of window focus. The left press toggles once. Right-click still opens the menu. Switching apps and clicking outside dismiss history.

## Install or upgrade

Quit Private Clipboard from its menu-bar menu before replacing it. For a rollback to 0.8.0, first make a secure copy of `~/Library/Application Support/Private Clipboard/` while the app is closed. Keep the existing Keychain entry. The backup alone is insufficient without its key.

1. Open the [universal DMG](https://github.com/Sentinel95/PrivateClipboard/raw/refs/heads/main/downloads/macos/0.9.10/PrivateClipboard-0.9.10-macOS-universal.dmg) and drag **Private Clipboard** into **Applications**. Replace the old copy if prompted.
2. Eject the disk image. Launch Private Clipboard from Applications. The new application icon is a black and white clipboard. The menu-bar symbol follows the system appearance.
3. Allow pasteboard access if prompted and you want to use history. The app uses the login Keychain to keep its local encryption key. If you see “Memory only”, the current session cannot open the saved history. Quit and check Keychain access and file permissions before restarting.

This build uses an ad hoc signature. It has no Apple Developer ID or notarization. macOS may block it. Review [Apple’s guidance on downloaded apps](https://support.apple.com/102445) before deciding whether to open it. You can also inspect and build the source locally.

## Use

- Press Option + Command + V or click the clipboard in the menu bar. Type to filter text, or search for “image” to see pictures.
- Click a row, or press the arrow keys and Return. Press Command + V in the destination app to paste. Use **Command + F** to focus search and **Command + A** to select the query. Escape clears a query first, then closes the panel.
- Command + Delete removes the selected saved entry. The three-dot menu or a right-click on the menu bar icon gives you pause, shortcut, login and quit controls.
- **Clear History** is above the search field. Cancel is the default. Confirming clears every saved entry, including entries hidden by the query. This keeps the current Mac clipboard and original files intact. The button is disabled when there are no saved copies.
- The global shortcut can conflict with other shortcuts such as Finder’s Move Item Here. Select Control + Option + V or No Keyboard Shortcut in the menu to release it.
- On the first launch the panel opens automatically. Subsequent launches run in the menu bar. Open at Login is optional and depends on macOS approval.

## Menu bar and updates

Click the menu-bar icon once to open the panel and again to hide it. Right-click for controls. The menu shows your installed version. **Check for Updates** checks the Mac download listed in this repository. **Check Daily for Updates** is optional and starts off. When enabled, the app checks on launch if due and about once a day while running. A newer version adds **View Update** to the menu and shows a download arrow when capture is active. You choose whether to open GitHub and install the update.

The check requests only the public [Mac download manifest](../downloads/macos/latest.json) from GitHub. GitHub can see your IP address. No clipboard data, search text, keys or settings are included. Disabling daily checks stops future scheduled requests. The app never installs a download automatically.

## What gets saved

History has no automatic count, age or total size cutoff. Copying a duplicate moves it to the top. Disk usage can grow until you delete entries. Searchable text stays in memory, so very large collections use more RAM. Image data loads on demand. The app caches up to 32 decoded previews and one full image. In memory-only mode, full images also live in RAM. Text is limited to 2 MiB. Pictures are saved as still PNGs with a limit of 48 MiB, 36 megapixels and 16,384 pixels per side. Supported copies include screenshots, common image clipboard formats and one locally available image file from Finder. A saved file image restores the pixels. Rich formatting, file references, animation and metadata are not retained.

The app checks for clipboard changes every 0.4 seconds. Multiple changes between checks may be missed. Pausing stops capture. Items already on the clipboard when monitoring starts are generally skipped.

Text remains visible to anyone looking at the panel. Unmarked text, including passwords, can enter history automatically. Recognized concealed or transient copies skip automatic history. If the source allows ordinary text pasting, opening the panel can show the current copy as **Now**. Selecting that row saves it like other text. Closing without selecting leaves that preview unsaved. The app cannot retrieve a copy after it has been cleared or replaced. Use sample data for testing.

## Storage and migration

The data file remains `~/Library/Application Support/Private Clipboard/History.sealed`. Versions 0.9.5 through 0.9.10 store AES-256-GCM encrypted text, image digests and full PNGs in SQLite. The random key stays in the Mac login Keychain. Record order, counts, image presence and approximate sizes are visible. Search runs locally. The app does not keep a search history or sync data across devices. Settings use standard user defaults. macOS Universal Clipboard is separate.

When upgrading from 0.8.0, the first launch reads the old encrypted file, builds the replacement alongside it and verifies all saved items in order before replacing the old file. Allow space for both copies during migration. Previously evicted entries cannot be recovered. Version 0.8.0 cannot read the upgraded file.

A read or Keychain failure starts a **Memory only** session to protect existing data. Clearing in this mode affects the session only. A write error leaves previously saved entries intact. Clear History empties the active database. It cannot clear separate backups or guarantee secure erasure.

## Build on a Mac

The archive contains the Rust engine in `src/lib.rs`, the Objective-C AppKit interface in `src/Mac.m`, the app icon, build metadata, notices and tests. Use Xcode Command Line Tools and a recent Rust toolchain with rustup. The first build downloads dependencies.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
bash build-mac.sh
```

The script runs Rust tests, update and click checks, and the C bridge integration check, builds both architectures, signs the app locally with an ad hoc signature, and creates and verifies `dist/PrivateClipboard.dmg`. Its Finder layout and signature may differ from the supplied build. It does not upload anything to Apple.

## Verification

In a simulated replay of six focus and mouse-event sequences, 0.9.9 reopened history in four cases. In 0.9.10 all six ended with history hidden. The controller passed 10,000 simulated click pairs including release callbacks, a secondary display, and right-clicks. These tests use simulated window controls. To check on a Mac, open and close history several times using the menu-bar icon, then try again after typing in search, switching apps and changing displays. Check that clicking once after dismissal opens history again.

The 0.9.10 DMG was cross-compiled on Linux for Apple silicon and Intel with a macOS 13 deployment target. All 14 Rust tests passed. They include a synthetic 0.8.0 fixture, failed migrations, 4,097 saved entries and over 128 MiB of image payloads. The C bridge test exercised 516 entries. A Linux controller harness with simulated controls covered filtering, keyboard handling and canceling or confirming a clear.

Package checks covered 11 monochrome icon representations, both executable architectures, code page and resource hashes, HFS+ consistency, DMG extraction and a byte comparison with the staged app. The app has an ad hoc signature without a certificate. The update and menu checks used local fixtures for version ordering, invalid metadata, scheduling and repeated clicks. Live network checks and the menu-bar interaction still need verification in macOS. Apple codesign verification, Gatekeeper, actual rendering, Keychain prompts, hotkeys, login and pasting have not been tested on physical Mac hardware.

To regenerate the embedded icon, run `bash make-icon.sh` with Python 3 and librsvg installed. The source SVG and the generated ICNS are included. The program uses a new bundle resource name to distinguish the icon from the old blue artwork.

For a quick check, copy two different lines in TextEdit at least a second apart. Select the first one in history and paste it back. Copy a screenshot with Control + Shift + Command + 4 and select an area. Check its thumbnail, then select it and use New from Clipboard in Preview. Quit and relaunch to check saved items. Try Pause Capture with a dummy value and resume. Check the same shortcuts again in dark mode.

Use a disposable account to test deletion. Search for one of several saved entries, click **Clear History** and press Return to cancel. Check that the query and saved entries remain. Confirm deletion on the next attempt, then quit and reopen. The saved list should remain empty.
