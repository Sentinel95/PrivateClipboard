// Independent setup entry point for systems that cannot load an MSI action.
// Link the same graceful shutdown routine directly into this executable.
#ifndef UNICODE
#define UNICODE
#endif
#define _UNICODE
#include <windows.h>
#include <msi.h>
#include <stdio.h>
UINT __stdcall AppExit(MSIHANDLE);
static const WCHAR title[] = L"Private Clipboard Setup";
static INT_PTR CALLBACK confirm(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    (void)lp;
    if (msg==WM_INITDIALOG) return TRUE;
    if (msg==WM_COMMAND && LOWORD(wp)==IDOK) {
        EndDialog(h, IsDlgButtonChecked(h,104)==BST_CHECKED ? 2 : 1);
        return TRUE;
    }
    if (msg==WM_CLOSE || (msg==WM_COMMAND && LOWORD(wp)==IDCANCEL)) {
        EndDialog(h,0);
        return TRUE;
    }
    return FALSE;
}
static int fail(LPCWSTR reason) {
    MessageBoxW(NULL,reason,title,MB_ICONERROR);
    return ERROR_INSTALL_FAILURE;
}
int WINAPI wWinMain(HINSTANCE instance, HINSTANCE prev, PWSTR args, int show) {
    (void)prev; (void)args; (void)show;
    INT_PTR option=DialogBoxW(instance,MAKEINTRESOURCEW(103),NULL,confirm);
    if (option==0) return ERROR_INSTALL_USEREXIT;
    if (option<0) return fail(L"Setup could not open the confirmation page.");
    HRSRC res=FindResourceW(instance,MAKEINTRESOURCEW(102),RT_RCDATA);
    DWORD size=res ? SizeofResource(instance,res) : 0;
    const void *data=size ? LockResource(LoadResource(instance,res)) : NULL;
    if (!data) return fail(L"Setup could not read the installer. Download a fresh copy.");
    WCHAR temp[MAX_PATH],dir[MAX_PATH],path[MAX_PATH],log[MAX_PATH];
    DWORD len=GetTempPathW(MAX_PATH,temp);
    GUID id;
    if (!len || len>MAX_PATH-72 || FAILED(CoCreateGuid(&id)))
        return fail(L"Setup could not prepare the temporary folder.");
    wcscpy(dir,temp);
    if (!StringFromGUID2(&id,dir+len,MAX_PATH-len) || !CreateDirectoryW(dir,NULL))
        return fail(L"Setup could not create its temporary folder.");
    swprintf(path,MAX_PATH,L"%ls\\PrivateClipboard-0.9.9-x64.msi",dir);
    swprintf(log,MAX_PATH,L"%ls\\Setup.log",dir);
    HANDLE file=CreateFileW(path,GENERIC_WRITE,0,NULL,CREATE_NEW,FILE_ATTRIBUTE_NORMAL,NULL);
    DWORD written=0;
    BOOL ok=file!=INVALID_HANDLE_VALUE && WriteFile(file,data,size,&written,NULL) && written==size;
    if (file!=INVALID_HANDLE_VALUE) CloseHandle(file);
    if (!ok) {
        if(file!=INVALID_HANDLE_VALUE) DeleteFileW(path);
        RemoveDirectoryW(dir);
        return fail(L"Setup could not save its temporary files. Check your available disk space.");
    }
    if (AppExit(0)!=ERROR_SUCCESS) {
        DeleteFileW(path); RemoveDirectoryW(dir);
        return fail(L"Private Clipboard is still running. Finish any open dialog in the app and retry.");
    }
    MsiSetInternalUI(INSTALLUILEVEL_BASIC,NULL);
    BOOL logged=MsiEnableLogW(INSTALLLOGMODE_VERBOSE | INSTALLLOGMODE_ERROR | INSTALLLOGMODE_INFO |
        INSTALLLOGMODE_ACTIONSTART | INSTALLLOGMODE_ACTIONDATA,log,0)==ERROR_SUCCESS;
    UINT result=MsiInstallProductW(path,option==2 ?
        L"PCEXITCONFIRMED=1 REBOOT=ReallySuppress INSTALLLEVEL=2" :
        L"PCEXITCONFIRMED=1 REBOOT=ReallySuppress");
    MsiEnableLogW(0,NULL,0);
    DeleteFileW(path);
    if (result==ERROR_SUCCESS || result==ERROR_SUCCESS_REBOOT_REQUIRED || result==ERROR_INSTALL_USEREXIT) {
        DeleteFileW(log); RemoveDirectoryW(dir);
        if (result!=ERROR_INSTALL_USEREXIT)
            MessageBoxW(NULL,result==ERROR_SUCCESS ?
                L"Private Clipboard 0.9.9 is installed. Open it from the Start menu." :
                L"Restart Windows to complete installation.",title,MB_ICONINFORMATION);
    } else {
        WCHAR error[512];
        swprintf(error,512,L"Windows Installer returned error %u.%ls%ls",result,
            logged ? L"\n\nSetup log\n" : L"",logged ? log : L"");
        fail(error);
    }
    return result;
}
