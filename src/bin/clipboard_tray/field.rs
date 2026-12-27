// A standard single-line Windows EDIT owns selection, drag, navigation, undo,
// input methods and scrolling. Keep the query and its undo stack local.
const FIELD_ID: usize = 101;
const FOCUS_FIELD: u32 = 0x8007;
const BLINK: usize = 0x4354;
const EM_SETSEL: u32 = 0xb1;
const EM_GETSEL: u32 = 0xb0;

#[derive(Default)]
struct Field {
    hwnd: H,
    font: H,
    dpi: i32,
    editing: bool,
    bright: bool,
}
#[link(name = "user32")]
unsafe extern "system" {
    fn SendMessageW(h: H, msg: u32, w: usize, l: isize) -> isize;
    fn GetWindowTextLengthW(h: H) -> i32;
    fn GetWindowTextW(h: H, buf: *mut u16, n: i32) -> i32;
    fn SetWindowTextW(h: H, s: *const u16) -> i32;
    fn GetDC(h: H) -> H;
    fn ReleaseDC(h: H, dc: H) -> i32;
    fn GetCaretPos(p: *mut Point) -> i32;
    fn GetCaretBlinkTime() -> u32;
    fn HideCaret(h: H) -> i32;
}
#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(
        h: H,
        callback: unsafe extern "system" fn(H, u32, usize, isize, usize, usize) -> isize,
        id: usize,
        data: usize,
    ) -> i32;
    fn DefSubclassProc(h: H, m: u32, w: usize, l: isize) -> isize;
}

unsafe fn create_field(h: H, instance: H) -> Result<H, String> {
    let edit = CreateWindowExW(
        0,
        wide("EDIT").as_ptr(),
        null(),
        0x40010080,
        0,
        0,
        1,
        1,
        h,
        FIELD_ID as H,
        instance,
        0,
    );
    if edit == 0 || SetWindowSubclass(edit, field_proc, 1, h as usize) == 0 {
        return Err("Could not create the search field.".into());
    }
    Ok(edit)
}

unsafe fn layout_field(dpi: i32) {
    let Some(edit) = with_app(|a| a.field.hwnd) else {
        return;
    };
    if with_app(|a| a.field.dpi) == Some(dpi) {
        return;
    }
    let s = |n| scale(n, dpi);
    let font = CreateFontW(
        -s(16),
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        wide("Segoe UI").as_ptr(),
    );
    let old = with_app(|a| {
        a.field.dpi = dpi;
        std::mem::replace(&mut a.field.font, font)
    })
    .unwrap_or(0);
    SendMessageW(edit, 0x30, font as usize, 0); // WM_SETFONT
    if old != 0 {
        DeleteObject(old);
    }
    SetWindowPos(edit, 0, s(25), s(87), s(322), s(23), 0x14);
    SendMessageW(edit, 0xd3, 3, (s(2) | (s(6) << 16)) as isize); // EM_SETMARGINS
}

unsafe fn sync_field_text() {
    if let Some((edit, false)) = with_app(|a| (a.field.hwnd, a.search.active()))
        && edit != 0
        && GetWindowTextLengthW(edit) != 0
    {
        SetWindowTextW(edit, wide("").as_ptr());
        SendMessageW(edit, 0xcd, 0, 0); // EM_EMPTYUNDOBUFFER
    }
}
unsafe fn sync_field(h: H) {
    let Some((edit, settings, modal)) = with_app(|a| (a.field.hwnd, a.settings, a.modal)) else {
        return;
    };
    if modal || edit == 0 || IsWindowVisible(h) == 0 {
        return;
    }
    sync_field_text();
    if settings {
        if GetFocus() == edit {
            SetFocus(h);
        }
        if IsWindowVisible(edit) != 0 {
            ShowWindow(edit, 0);
        }
    } else {
        if IsWindowVisible(edit) == 0 {
            ShowWindow(edit, 4);
        }
        if GetForegroundWindow() == h && (GetFocus() == h || GetFocus() == 0) {
            SetFocus(edit);
        }
    }
}
unsafe fn changed(h: H, edit: H) {
    if with_app(|a| a.field.hwnd) != Some(edit) {
        return;
    }
    let mut buf = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
    let len = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
    let query = String::from_utf16_lossy(&buf[..len as usize]);
    wipe(&mut buf);
    with_app(|a| {
        if a.search.query != query {
            a.search.replace(query, &a.items);
            a.field.editing = true;
            a.pressed = None;
            a.select(0);
        }
    });
    InvalidateRect(h, null(), 0);
}

unsafe fn restart_blink(edit: H) {
    with_app(|a| a.field.bright = true);
    KillTimer(edit, BLINK);
    let interval = GetCaretBlinkTime();
    if interval != u32::MAX && interval != 0 {
        SetTimer(edit, BLINK, interval, 0);
    }
    InvalidateRect(edit, null(), 1);
}

// Use Windows' actual insertion position, but paint a high-contrast bar with
// a thin steady stem between flashes, even if native caret drawing fails.
unsafe fn field_overlay(edit: H) {
    let Some((dpi, p, bright, empty)) =
        with_app(|a| (a.dpi, a.colors, a.field.bright, !a.search.active()))
    else {
        return;
    };
    let s = |n| scale(n, dpi);
    let dc = GetDC(edit);
    if dc == 0 {
        return;
    }
    if empty {
        SetBkMode(dc, 1);
        Canvas { dc, dpi }.label(9, 0, 300, 20, "Search saved text", 15, 400, p.muted);
    }
    if GetFocus() == edit {
        let (mut start, mut end) = (0u32, 0u32);
        SendMessageW(
            edit,
            EM_GETSEL,
            (&mut start as *mut u32) as usize,
            (&mut end as *mut u32) as isize,
        );
        if start == end {
            let mut pt = Point::default();
            if GetCaretPos(&mut pt) == 0 {
                pt.x = s(2);
            }
            let x = pt.x.clamp(0, s(318));
            let w = if bright { s(3) } else { s(1) };
            let rect = Rect {
                l: x,
                t: 0,
                r: x + w,
                b: s(21),
            };
            let brush = CreateSolidBrush(rgb(p.ink));
            FillRect(dc, &rect, brush);
            DeleteObject(brush);
        }
    }
    ReleaseDC(edit, dc);
}

unsafe extern "system" fn field_proc(
    edit: H,
    m: u32,
    w: usize,
    l: isize,
    _id: usize,
    parent: usize,
) -> isize {
    let h = parent as H;
    match m {
        0x0007 => {
            // Let EDIT create and position its caret for accessibility.
            let result = DefSubclassProc(edit, m, w, l);
            HideCaret(edit);
            restart_blink(edit);
            InvalidateRect(h, null(), 0);
            return result;
        }
        0x0008 => {
            KillTimer(edit, BLINK);
            InvalidateRect(h, null(), 0);
        }
        0x000f => {
            let result = DefSubclassProc(edit, m, w, l);
            field_overlay(edit);
            return result;
        }
        0x0113 if w == BLINK => {
            if GetFocus() == edit {
                with_app(|a| a.field.bright = !a.field.bright);
                InvalidateRect(edit, null(), 1);
            } else {
                KillTimer(edit, BLINK);
            }
            return 0;
        }
        0x0100 if matches!(w, 0x41 | 0x46) && GetKeyState(0x11) < 0 && GetKeyState(0x12) >= 0 => {
            with_app(|a| a.field.editing = true);
            SendMessageW(edit, EM_SETSEL, 0, -1);
            redraw(h);
            return 0;
        }
        0x0100 if matches!(w, 13 | 27 | 33 | 34 | 38 | 40 | 0x79) => {
            navigate(h, w, l);
            return 0;
        }
        0x104 if w == 0x79 && GetKeyState(0x12) >= 0 => {
            navigate(h, w, l);
            return 0;
        }
        0x102 if w == 1 => {
            SendMessageW(edit, EM_SETSEL, 0, -1);
            return 0;
        }
        0x102 if matches!(w, 6 | 9 | 13 | 27) => return 0,
        0x102 if w == 22 && with_app(|a| !a.field.editing && !a.search.active()) == Some(true) => {
            navigate(h, V_KEY as usize, l);
            return 0;
        }
        0x201 => {
            with_app(|a| a.field.editing = true);
            InvalidateRect(h, null(), 0);
        }
        0x20a => return SendMessageW(h, m, w, l),
        _ => {}
    }
    let result = DefSubclassProc(edit, m, w, l);
    if matches!(
        m,
        0x100 | 0x102 | 0x201 | 0x202 | 0x203 | 0x300..=0x304 | EM_SETSEL | 0xc
    ) && GetFocus() == edit
    {
        restart_blink(edit);
    }
    result
}
