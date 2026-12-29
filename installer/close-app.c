// Immediate per-user Windows Installer action. Both the wizard and the
// execute sequence run it, so quiet installs get the same preflight.
#ifndef UNICODE
#define UNICODE
#endif
#define _UNICODE
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <msi.h>
#include <msiquery.h>
#include <shellapi.h>
#include <wchar.h>

#define SETUP_QUIT (WM_APP + 9)
static const WCHAR app_class[] = L"PrivateClipboard.Rust.Tray.1";

static void report(MSIHANDLE install, INSTALLMESSAGE level, LPCWSTR text) {
    if (!install) return;
    MSIHANDLE r = MsiCreateRecord(0);
    if (r) {
        MsiRecordSetStringW(r, 0, text);
        MsiProcessMessage(install, level, r);
        MsiCloseHandle(r);
    }
}

static BOOL same_user(HANDLE process) {
    HANDLE caller = NULL, target = NULL;
    union { TOKEN_USER user; BYTE bytes[sizeof(TOKEN_USER) + SECURITY_MAX_SID_SIZE]; } a, b;
    DWORD n;
    if (!OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, TRUE, &caller)) {
        if (GetLastError() != ERROR_NO_TOKEN ||
            !OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &caller)) return FALSE;
    }
    BOOL ok = OpenProcessToken(process, TOKEN_QUERY, &target) &&
        GetTokenInformation(caller, TokenUser, &a, sizeof(a), &n) &&
        GetTokenInformation(target, TokenUser, &b, sizeof(b), &n) &&
        EqualSid(a.user.User.Sid, b.user.User.Sid);
    if (target) CloseHandle(target);
    CloseHandle(caller);
    return ok;
}

static BOOL matches_app(HANDLE process, HWND h, DWORD tid, DWORD pid) {
    WCHAR path[32768];
    DWORD size = ARRAYSIZE(path), actual = 0;
    if (!QueryFullProcessImageNameW(process, 0, path, &size)) return FALSE;
    const WCHAR *name = wcsrchr(path, L'\\');
    return name && !_wcsicmp(name + 1, L"clipboard_tray.exe") &&
        same_user(process) && GetWindowThreadProcessId(h, &actual) == tid &&
        actual == pid;
}

__declspec(dllexport) UINT __stdcall AppExit(MSIHANDLE install) {
    HWND h = FindWindowW(app_class, L"Private Clipboard");
    if (!h) return ERROR_SUCCESS;
    DWORD pid = 0;
    DWORD tid = GetWindowThreadProcessId(h, &pid);
    if (!tid || !pid) return ERROR_SUCCESS;
    HANDLE process = OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!process) {
        if (!IsWindow(h)) return ERROR_SUCCESS;
        goto blocked;
    }
    if (!matches_app(process, h, tid, pid)) {
        CloseHandle(process);
        if (!IsWindow(h)) return ERROR_SUCCESS;
        goto blocked;
    }

    report(install, INSTALLMESSAGE_INFO, L"Private Clipboard setup: waiting for the tray app to save and exit.");
    BOOL sent = FALSE;
    if (IsWindowEnabled(h)) {
        // A normal WM_CLOSE only hides the panel. New builds have an explicit
        // setup exit message. Older builds drop and join their history worker
        // on leaving the main message loop, including while hidden.
        if (GetPropW(h, L"PrivateClipboard.SetupQuit") == (HANDLE)1) {
            sent = PostMessageW(h, SETUP_QUIT, 0, 0);
        } else {
            sent = PostThreadMessageW(tid, WM_QUIT, 0, 0);
        }
    }
    DWORD status = WaitForSingleObject(process, sent ? 20000 : 0);
    CloseHandle(process);
    if (status == WAIT_OBJECT_0) {
        report(install, INSTALLMESSAGE_INFO, L"Private Clipboard setup: confirmed tray app exit.");
        return ERROR_SUCCESS;
    }
blocked:
    report(install, INSTALLMESSAGE_ERROR,
        L"Setup could not close Private Clipboard. Finish any open Private Clipboard dialog, "
        L"choose Quit Private Clipboard from its tray menu, and run setup again. "
        L"Setup has not replaced the application.");
    return ERROR_INSTALL_FAILURE;
}
