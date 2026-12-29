"""Build and verify a per-user Windows x64 installer with wixl and msitools."""
import csv
import io
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

if not __debug__:
    raise RuntimeError("MSI verification requires Python assertions")

ROOT = Path(__file__).resolve().parents[1]
EXE = Path(sys.argv[1]).resolve()
OUT = Path(sys.argv[2]).resolve()
OUT.mkdir(parents=True, exist_ok=True)
NAME = "PrivateClipboard-0.9.9-x64"
NAMES = ("clipboard_tray.exe", "Notices.txt", "Readme.txt")

def output(*cmd):
    return subprocess.check_output(cmd, text=True)

def verify_exe_icon(exe, ico):
    """Match the Windows icon group and each referenced RT_ICON to app.ico."""
    from struct import unpack_from
    def u16(offset):
        return unpack_from("<H", exe, offset)[0]
    def u32(offset):
        return unpack_from("<I", exe, offset)[0]
    pe = u32(0x3c)
    assert exe[pe:pe+4] == b"PE\0\0" and u16(pe+4) == 0x8664
    assert u16(pe+24) == 0x20b
    sections = pe + 24 + u16(pe+20)
    def file_offset(rva):
        for i in range(u16(pe+6)):
            section = sections + 40*i
            relative = rva - u32(section+12)
            if 0 <= relative < u32(section+16):
                return u32(section+20) + relative
        raise ValueError("Resource is outside of PE sections")
    base = file_offset(u32(pe+24+112+16))
    def entries(directory):
        at = base + (directory & 0x7fffffff)
        count = u16(at+12) + u16(at+14)
        return dict(unpack_from("<II",exe,at+16+8*i) for i in range(count))
    resources = entries(0)
    def data(directory):
        leaf, = entries(directory).values()
        pos = file_offset(u32(base+leaf))
        size = u32(base+leaf+4)
        return exe[pos:pos+size]
    groups = entries(resources[14])
    assert list(groups) == [101]
    group = data(groups[101])
    frames = entries(resources[3])
    assert group[:6] == ico[:6] and unpack_from("<HHH", group) == (0,1,11)
    used = set()
    for i in range(11):
        entry = 6 + 14*i
        source = 6 + 16*i
        assert group[entry:entry+12] == ico[source:source+12]
        size, offset = unpack_from("<II", ico, source+8)
        frame, = unpack_from("<H", group, entry+12)
        assert data(frames[frame]) == ico[offset:offset+size]
        n = ico[source] or 256
        pixels = ico[offset+40:offset+40+4*n*n]
        assert set(pixels[0::4]) == {0,255} and pixels[0::4] == pixels[1::4] == pixels[2::4]
        used.add(frame)
    assert len(used) == len(frames) == 11
    print("PASS  EXE icon group 101 and all 11 embedded sizes match app.ico byte for byte")

def verify(msi, stage):
    def table(name):
        lines = list(csv.reader(io.StringIO(output("msiinfo", "export", msi, name)), delimiter="\t"))
        return [dict(zip(lines[0], row)) for row in lines[3:]]
    summary = output("msiinfo", "suminfo", msi)
    assert "Template: x64;1033" in summary and "Source: 10 " in summary
    props = {r["Property"]:r["Value"] for r in table("Property")}
    assert props["ProductVersion"] == "0.9.9" and props["ProductName"] == "Private Clipboard"
    assert "ALLUSERS" not in props and len(table("Upgrade")) == 2
    assert table("LaunchCondition")[0]["Condition"] == "NOT WIX_DOWNGRADE_DETECTED"
    dirs = {row["Directory"]:row for row in table("Directory")}
    assert dirs["INSTALLFOLDER"]["DefaultDir"] == "Private Clipboard"
    assert dirs["INSTALLFOLDER"]["Directory_Parent"] == "UserPrograms"
    assert dirs["UserPrograms"]["Directory_Parent"] == "LocalAppDataFolder"
    assert dirs["UserPrograms"]["DefaultDir"] == "Programs"
    assert all(r["Root"] == "1" for r in table("Registry"))
    assert {r["Component"]:r["Attributes"] for r in table("Component")} == {"Desktop":"260","Application":"260"}
    shortcuts = {row["Shortcut"]:row for row in table("Shortcut")}
    shortcut = shortcuts["StartShortcut"]
    assert shortcuts["DesktopLink"]["Directory_"] == "DesktopFolder"
    assert shortcuts["DesktopLink"]["Target"] == "[#ApplicationFile]"
    assert shortcut["Target"] == "[#ApplicationFile]" and shortcut["Directory_"] == "ProgramMenuFolder"
    assert shortcut["Name"] == "Private Clipboard"
    icon = props["ARPPRODUCTICON"]
    assert icon == shortcut["Icon_"] == "PrivateClipboard.ico" and shortcut["IconIndex"] == "0"
    assert subprocess.check_output(["msiinfo", "extract", msi, "Icon." + icon]) == (stage/"app.ico").read_bytes()
    for stream in ("Binary.WixUI_Bmp_Banner","Binary.WixUI_Bmp_Dialog"):
        bitmap = subprocess.check_output(["msiinfo","extract",msi,stream])
        assert bitmap == (ROOT/"installer"/"ui"/"Binary"/stream).read_bytes()
        assert bitmap[:2] == b"BM" and int.from_bytes(bitmap[28:30],"little") == 24
        start = int.from_bytes(bitmap[10:14],"little")
        width = int.from_bytes(bitmap[18:22],"little")
        stride = (width*3 + 3) & ~3
        for pos in range(start,len(bitmap),stride):
            row=bitmap[pos:pos+width*3]
            assert row[0::3] == row[1::3] == row[2::3]
    print("PASS  black and white icon in all 11 sizes and neutral wizard artwork")
    print("PASS  Start menu and Installed Apps reference the same verified MSI icon")
    remove, = table("RemoveFile")
    assert remove["DirProperty"] == "INSTALLFOLDER" and remove["InstallMode"] == "2"
    actions = {r["Action"] for r in table("InstallExecuteSequence")}
    assert {"InstallFiles","RemoveFiles","CreateShortcuts","RemoveShortcuts","RemoveExistingProducts",
            "WriteRegistryValues","RemoveRegistryValues","RegisterProduct","InstallFinalize"} <= actions
    assert table("Media")[0]["Cabinet"] == "#clipboard.cab"
    assert {r["FileName"] for r in table("File")} == set(NAMES)
    # Fail packaging if an ordinary launch could bypass the confirmation page.
    seq = {r["Action"]: int(r["Sequence"]) for r in table("InstallUISequence")}
    assert 0 < seq["WelcomeDlg"] < seq["ProgressDlg"] < seq["ExecuteAction"]
    # Set the maintenance properties before MSI finalizes the feature states.
    assert 0 < seq["MaintenanceWelcomeDlg"] < seq["CostFinalize"] < seq["ExecuteAction"]
    assert 0 < seq["ConfirmRemoval"] < seq["ExecuteAction"]
    assert seq["ExitDialog"] == -1 and seq["UserExit"] == -2
    welcome, = [r for r in table("InstallUISequence") if r["Action"] == "WelcomeDlg"]
    assert welcome["Condition"] == "NOT Installed OR PATCH"
    dialogs = {r["Dialog"]:r for r in table("Dialog")}
    controls = {(r["Dialog_"],r["Control"]):r for r in table("Control")}
    events = table("ControlEvent")
    routes = {(r["Dialog_"],r["Control_"],r["Event"],r["Argument"]) for r in events}
    for page in ("WelcomeDlg","ClipboardOptions","VerifyReadyDlg"):
        assert int(dialogs[page]["Attributes"]) & 3 == 3  # visible, modal
        assert dialogs[page]["Control_Cancel"] == "Cancel"
        assert (page,"Cancel","SpawnDialog","CancelDlg") in routes
    for page, dest in (("WelcomeDlg","ClipboardOptions"),("ClipboardOptions","VerifyReadyDlg")):
        assert (page,"Next","NewDialog",dest) in routes
        assert not any(e[0] == page and e[2] == "EndDialog" for e in routes)
    assert ("VerifyReadyDlg","Back","NewDialog","ClipboardOptions") in routes
    assert ("ConfirmRemoval","Remove","EndDialog","Return") in routes
    assert ("ConfirmRemoval","Cancel","SpawnDialog","CancelDlg") in routes
    assert ("VerifyReadyDlg","RemoveNoShield","[REMOVE]","ALL") in routes
    assert ("VerifyReadyDlg","Repair","[REINSTALL]","ALL") in routes
    assert ("CancelDlg","Yes","EndDialog","Exit") in routes
    assert ("CancelDlg","No","EndDialog","Return") in routes
    for button in ("Install","InstallNoShield","Repair","Remove","RemoveNoShield"):
        assert ("VerifyReadyDlg",button,"EndDialog","Return") in routes
        assert controls["VerifyReadyDlg",button]["Type"] == "PushButton"
    assert controls["VerifyReadyDlg","InstallNoShield"]["Text"].replace("&","") == "Install"
    assert any(r["Dialog_"] == "VerifyReadyDlg" and r["Control_"] == "InstallNoShield"
               and r["Action"] == "Show" and r["Condition"] == "NOT Installed AND NOT ALLUSERS"
               for r in table("ControlCondition"))
    assert "DESKTOPSHORTCUT" not in props and "WIXUI_EXITDIALOGOPTIONALCHECKBOX" not in props
    assert {r["Feature"]:r["Level"] for r in table("Feature")} == {"Main":"1","DesktopFeature":"2"}
    assert ("ClipboardOptions","Next","SetInstallLevel","2") in routes
    assert ("ClipboardOptions","Next","SetInstallLevel","1") in routes
    assert shortcuts["DesktopLink"]["Icon_"] == icon
    start, = [r for r in events if r["Event"] == "DoAction"]
    assert start["Dialog_"] == "ExitDialog" and start["Control_"] == "Finish"
    assert start["Argument"] == "OpenClipboard" and start["Argument"] not in actions
    assert start["Condition"] == 'WIXUI_EXITDIALOGOPTIONALCHECKBOX = "1" AND NOT Installed'
    print("PASS  modal wizard, explicit Install, Back, Cancel, maintenance and opt-in choices")
    custom = {row["Action"]:row for row in table("CustomAction")}
    assert set(custom) == {"OpenClipboard","AppExit"}
    close = custom["AppExit"]
    assert (close["Type"],close["Source"],close["Target"]) == ("1","AppExit","AppExit")
    assert subprocess.check_output(["msiinfo","extract",msi,"Binary.AppExit"]) == (stage/"AppExit.dll").read_bytes()
    assert [r["Name"] for r in table("Binary")] == ["AppExit","WixUI_Bmp_Banner","WixUI_Bmp_Dialog","WixUI_Ico_Exclam","WixUI_Ico_Info"]
    assert "ClipboardSetup" not in output("msiinfo","streams",msi)
    assert " AppExit" in output("x86_64-w64-mingw32-objdump","-p",stage/"AppExit.dll")
    print("PASS  AppExit action, ordered Binary table, stream and exported entry point")
    for name in ("InstallUISequence", "InstallExecuteSequence"):
        entries = [row for row in table(name) if row["Action"] == "AppExit"]
        assert len(entries)==1 and entries[0]["Condition"] == "NOT UPGRADINGPRODUCTCODE AND NOT PCEXITCONFIRMED"
    ex = {row["Action"]:int(row["Sequence"]) for row in table("InstallExecuteSequence")}
    assert seq["WelcomeDlg"] < seq["AppExit"] < seq["ProgressDlg"] < seq["ExecuteAction"]
    assert seq["ConfirmRemoval"] < seq["AppExit"]
    assert ex["CostFinalize"] < ex["AppExit"] < ex["InstallValidate"] < ex["RemoveExistingProducts"]
    assert "close" in controls["VerifyReadyDlg","InstallText"]["Text"].lower()
    print("PASS  close action only after wizard confirmation, before file locks and old version removal")
    launch = custom["OpenClipboard"]
    assert (launch["Action"],launch["Type"],launch["Source"]) == ("OpenClipboard","210","ApplicationFile")
    extract = stage / "extracted"
    extract.mkdir()
    subprocess.run(["msiextract","-C",extract,msi],check=True)
    files = [p for p in extract.rglob("*") if p.is_file()]
    assert len(files)==3 and set(p.name for p in files)==set(NAMES)
    for p in files:
        assert p.read_bytes()==(stage/p.name).read_bytes()
    print("PASS  x64, version, per-user path, upgrade rules, Start menu, registry, removal and payload")

verify_exe_icon(EXE.read_bytes(), (ROOT/"app.ico").read_bytes())
with tempfile.TemporaryDirectory() as tmp:
    stage=Path(tmp)
    shutil.copyfile(ROOT/"app.ico", stage/"app.ico")
    shutil.copyfile(EXE,stage/NAMES[0])
    shutil.copyfile(ROOT/"THIRD-PARTY-NOTICES.txt", stage/NAMES[1])
    shutil.copyfile(ROOT/"installer"/NAMES[2],stage/NAMES[2])
    shutil.copyfile(ROOT/"installer"/"PrivateClipboard.wxs",stage/"PrivateClipboard.wxs")
    msi=stage/(NAME+".msi")
    ui = stage/"ui"
    shutil.copytree(ROOT/"installer"/"ui",ui)
    subprocess.run(["x86_64-w64-mingw32-gcc-posix", "-std=c11", "-Wall", "-Wextra", "-Werror",
                    "-Os", "-s", "-shared", ROOT/"installer"/"close-app.c",
                    "-o",stage/"AppExit.dll", "-lmsi", "-ladvapi32","-luser32"],check=True)
    subprocess.run(["wixl","-a","x64","-o",msi,"PrivateClipboard.wxs"],cwd=stage,check=True)
    arguments = [arg for source in sorted(ui.glob("*.idt")) for arg in ("-i",source.name)]
    subprocess.run(["msibuild",msi,*arguments],cwd=ui,check=True)
    subprocess.run(["msibuild",msi,"-q",
        "INSERT INTO `InstallExecuteSequence` (`Action`, `Condition`, `Sequence`) VALUES ('AppExit', 'NOT UPGRADINGPRODUCTCODE AND NOT PCEXITCONFIRMED', 1300)"],check=True)
    verify(msi,stage)
    shutil.copyfile(msi, OUT/msi.name)
    portable = OUT/(NAME+"-portable.zip")
    with zipfile.ZipFile(portable,"w",zipfile.ZIP_DEFLATED,compresslevel=9) as z:
        for name in NAMES:
            z.write(stage/name,name)
    with zipfile.ZipFile(portable) as z:
        assert z.testzip() is None and z.read(NAMES[0])==EXE.read_bytes()
    print("PASS  portable ZIP contents and executable match")

    # The alternate setup links AppExit directly. It installs this same MSI
    # after confirmation without asking the engine to extract the helper.
    shutil.copyfile(msi,stage/"package.msi")
    shutil.copyfile(ROOT/"installer"/"setup.rc",stage/"setup.rc")
    subprocess.run(["x86_64-w64-mingw32-windres","setup.rc","-O","coff","-o","setup.o"],cwd=stage,check=True)
    setup=stage/(NAME+"-Setup.exe")
    subprocess.run(["x86_64-w64-mingw32-gcc-posix","-std=c11","-Wall","-Wextra","-Werror",
                    "-Os","-s","-municode","-mwindows",ROOT/"installer"/"setup.c",
                    ROOT/"installer"/"close-app.c",stage/"setup.o","-o",setup,"-lmsi",
                    "-lole32","-ladvapi32","-luser32"],check=True)
    assert setup.read_bytes().count(msi.read_bytes())==1
    shutil.copyfile(setup,OUT/setup.name)
    print("PASS  alternative setup embeds exactly the verified MSI")
