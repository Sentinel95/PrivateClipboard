Private Clipboard for Windows 11 x64  |  0.9.9

1. You can leave Private Clipboard running during the MSI upgrade.
   After you confirm, setup closes the app and waits for it to exit.
   Cancel before clicking Install to leave your current copy running.
2. Open the MSI and click Next. Review the folder and optional desktop
   shortcut. Click Next, then Install to confirm. Back reviews your choices.
   Cancel lets you leave without installing. Launch from Finish or Start.
   For a portable ZIP, quit the old copy before replacing it. Run
   clipboard_tray.exe from a permanent folder.
   If setup reports error 2721, the alternative Setup EXE closes the
   app directly after confirmation and installs the same MSI.
3. Press Win + V. The blinking caret shows you can type right away.
   Drag to select text or use Ctrl + A to select the entire keyword.
   Type to replace the selection. Click the field to paste into search.
   Use Up or Down and Enter or click a result. Press Ctrl + V in your
   destination to paste. Esc clears a search, then hides the panel.
   Ctrl + Alt + V is the backup shortcut when available. F10 opens Settings.
4. If you enabled Start at sign-in previously, accept the path change when
   prompted. Check Settings for a Fix button. Turn off Start at sign-in
   before uninstalling. Setup closes the app after confirmation.

Click the tray icon to open the panel. Click it again to hide the same
panel. Right-click to open Settings and verify Version 0.9.9.
If opening the hidden-icons menu already dismissed the panel, clicking
the icon there keeps the panel hidden. Capture continues while
the panel is hidden unless you have paused it.

Settings > Check for updates contacts GitHub for Windows releases.
Daily update notifications are off by default. If you opt in, the app
checks now and every 24 hours while running. Windows can suppress alerts.
Check Settings for the latest result. Choose View to open the release
page in your browser. You must confirm installation. No clipboard
data goes to GitHub. GitHub can see your IP address during the check.

History has no count or age limit. Duplicate copies move to the top.
Images are stored at full resolution and can use substantial space.
Search has no OCR. The panel shows saved text, including sensitive copies.
The app respects automatic capture exclusions. A temporary Now row is
saved only if selected. Ctrl + V immediately after opening the panel saves current text.

History is stored under %LOCALAPPDATA%\PrivateClipboard. The format
is unchanged since 0.9.0. On first launch the app upgrades older stores.
Versions before 0.9.0 cannot read the upgraded database. Do not alternate versions. For rollback, keep a
secure backup of the old folder before the first launch. Previously
evicted clips cannot be recreated. Allow extra space during migration.

Text, image details, PNGs and thumbnails are encrypted. Windows protects
the key with your user account. Signing in as you allows access. Keeping
the file alone may be insufficient after Windows is reinstalled. Record
sizes, counts and app preferences are visible. Search runs in memory.
No sync or online account is required. Windows clipboard history is
separate. Disable it in Windows Settings if you do not want a second copy.

Clear history is above the search field on the main panel. Confirm with
Yes to clear all saved text and images in the active history, including
items hidden by a search. No keeps your history. Your current Windows
clipboard is unchanged. Uninstalling keeps your saved history. Older
encrypted backups and separate Recovery data may remain.
A migration warning means original data may still exist
in plaintext. Check the app folder if you see one. Recovery mode preserves
an unreadable original and opens a separate store until the next launch.

This build is unsigned. Tested on Linux with a test account key. Windows
DPAPI, live shortcuts and install/uninstall still need native verification.
