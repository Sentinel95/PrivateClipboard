# Private Clipboard for Mac

Private Clipboard runs in the menu bar on macOS 13 or newer. The universal app includes Apple silicon and Intel builds. It works offline. Your Windows history stays on Windows.

## Install

1. Open PrivateClipboard.dmg and drag Private Clipboard into Applications.
2. Eject the disk image. Launch Private Clipboard from Applications. The icon looks like a clipboard with a lock.
3. Allow pasteboard access if prompted and you want to use history. The app uses the login Keychain to keep its local encryption key. If you see “Memory only”, the current session cannot open the saved history. Quit and check Keychain access and file permissions before restarting.

This build uses an ad hoc signature. It has no Apple Developer ID or notarization. macOS may block it. Review [Apple’s guidance on downloaded apps](https://support.apple.com/102445) before deciding whether to open it. You can also inspect and build the source locally.

## Use

- Press Option + Command + V or click the clipboard in the menu bar. Type to filter text, or search for “image” to see pictures.
- Click a row, or press the arrow keys and Return. Press Command + V in the destination app to paste. Escape closes the panel.
- Command + Delete removes the selected saved entry. The three-dot menu or a right-click on the menu bar icon gives you pause, clear, shortcut, login and quit controls.
- The global shortcut can conflict with other shortcuts such as Finder’s Move Item Here. Select Control + Option + V or No Keyboard Shortcut in the menu to release it.
- On the first launch the panel opens automatically. Subsequent launches run in the menu bar. Open at Login is optional and depends on macOS approval.

## What gets saved

The newest 30 distinct copies share one list. Copying a duplicate moves it to the top. The combined payload limit is 128 MiB, so large copies may push older items out sooner. Text is limited to 2 MiB. Pictures are saved as still PNGs with a limit of 48 MiB, 36 megapixels and 16,384 pixels per side. Supported copies include screenshots, common image clipboard formats and one locally available image file from Finder. A saved file image restores the pixels. Rich formatting, file references, animation and metadata are not retained.

The app checks for clipboard changes every 0.4 seconds. Multiple changes between checks may be missed. Pausing stops capture. Items already on the clipboard when monitoring starts are generally skipped.

Text remains visible to anyone looking at the panel. Unmarked text, including passwords, can enter history automatically. Recognized concealed or transient copies skip automatic history. If the source allows ordinary text pasting, opening the panel can show the current copy as **Now**. Selecting that row saves it like other text. Closing without selecting leaves that preview unsaved. The app cannot retrieve a copy after it has been cleared or replaced. Use sample data for testing.

Saved history is an AES-256-GCM encrypted file in `~/Library/Application Support/Private Clipboard/History.sealed`. The random key is kept in the Mac login Keychain. Settings use standard user defaults. A read failure starts a memory-only session to avoid overwriting existing data. Clearing in that mode only affects the current session. Clearing a writable history removes its saved file and leaves the current system clipboard and original files alone. The app has no network or cloud sync feature. Separate macOS features such as Universal Clipboard are controlled by system settings.

## Build on a Mac

The archive contains the Rust engine in `src/lib.rs`, the Objective-C AppKit interface in `src/Mac.m`, the app icon, build metadata, notices and tests. Use Xcode Command Line Tools and a recent Rust toolchain with rustup. The first build downloads dependencies.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
bash build-mac.sh
```

The script runs Rust tests, builds both architectures, signs the app locally with an ad hoc signature, and creates and verifies `dist/PrivateClipboard.dmg`. Its Finder layout and signature may differ from the supplied build. It does not upload anything to Apple.

## Verification

The supplied build was cross-compiled on Linux. Ten Rust tests and a C-to-Rust integration check passed. The HFS+ volume and both architectures’ page and resource hashes were checked after packaging. Apple notarization, macOS launch, Keychain prompts, menu behavior, login and actual pasting remain untested on Mac hardware.

For a quick check, copy two different lines in TextEdit at least a second apart. Select the first one in history and paste it back. Copy a screenshot with Control + Shift + Command + 4 and select an area. Check its thumbnail, then select it and use New from Clipboard in Preview. Quit and relaunch to check saved items. Try Pause Capture with a dummy value and resume. Check the same shortcuts again in dark mode.
