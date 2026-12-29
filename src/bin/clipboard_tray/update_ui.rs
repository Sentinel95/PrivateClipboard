use updates::{Schedule, Version};
const DAILY: usize = 9;
const POLL_CHECK: usize = 10;
const BLUR_TRAY: usize = 11;

#[derive(Default)]
struct UpdateUi {
    schedule: Schedule,
    job: Option<thread::JoinHandle<Result<Version, ()>>>,
    manual: bool,
    available: Option<Version>,
    status: &'static str,
}
impl UpdateUi {
    fn label(&self) -> String {
        if self.job.is_some() {
            "Checking GitHub…".into()
        } else if let Some(v) = self.available {
            format!("Open v{v} on GitHub")
        } else {
            "Check for updates".into()
        }
    }
}

fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

unsafe fn check_updates(h: H, manual: bool) {
    let now = now_seconds();
    if with_app(|a| {
        let ui = &mut a.updates;
        if !manual && !ui.schedule.due(now) {
            return false;
        }
        if ui.job.is_some() {
            ui.manual |= manual;
            return false;
        }
        true
    }) != Some(true)
    {
        return;
    }
    if SetTimer(h, POLL_CHECK, 250, 0) == 0 {
        if manual {
            with_app(|a| a.problem = "Could not start update check.".into());
        }
        return;
    }
    // No app state or clipboard data goes to the network thread.
    let job = thread::Builder::new()
        .name("release-check".into())
        .spawn(updates::check);
    if job.is_err() {
        KillTimer(h, POLL_CHECK);
    }
    with_app(|a| {
        let ui = &mut a.updates;
        ui.manual = manual;
        ui.job = job.ok();
        ui.status = if ui.job.is_some() {
            ""
        } else {
            "Check failed. Try again."
        };
        if ui.schedule.daily {
            ui.schedule.last = now;
            a.save_settings();
        }
    });
    redraw(h);
}

unsafe fn schedule_checks(h: H) {
    KillTimer(h, DAILY);
    if with_app(|a| a.updates.schedule.daily) == Some(true) {
        if SetTimer(h, DAILY, 900_000, 0) == 0 {
            with_app(|a| a.problem = "Daily checks unavailable this session.".into());
        }
        check_updates(h, false);
    }
}

unsafe fn toggle_daily(h: H) {
    let enable = with_app(|a| !a.updates.schedule.daily) == Some(true);
    if enable {
        with_app(|a| a.modal = true);
        let prompt = wide(
            "Check GitHub now and then once a day while Private Clipboard is running?\n\nWindows can notify you of new releases. Clipboard contents stay on this PC. Updates are never installed automatically.",
        );
        let yes = MessageBoxW(h, prompt.as_ptr(), wide(NAME).as_ptr(), 0x124) == 6;
        with_app(|a| a.modal = false);
        if !yes {
            return;
        }
    }
    with_app(|a| {
        let ui = &mut a.updates;
        ui.schedule.daily = enable;
        ui.schedule.last = if ui.job.is_some() { now_seconds() } else { 0 };
        if !enable {
            ui.schedule.notified = None;
        }
        a.save_settings();
    });
    schedule_checks(h);
}

unsafe fn update_balloon(h: H, version: Version) -> bool {
    let mut n: Tray = zeroed();
    n.size = size_of::<Tray>() as u32;
    n.hwnd = h;
    n.id = 1;
    n.flags = 0x10; // NIF_INFO
    n.info_flags = 1;
    for (dest, c) in n
        .title
        .iter_mut()
        .zip("Private Clipboard update".encode_utf16())
    {
        *dest = c
    }
    let msg =
        format!("Version {version} is available. Click to view the Windows release on GitHub.");
    for (dest, c) in n.info.iter_mut().zip(msg.encode_utf16()) {
        *dest = c
    }
    Shell_NotifyIconW(1, &n) != 0
}

unsafe fn finish_check(h: H) {
    let Some((job, manual)) = with_app(|a| {
        let ui = &mut a.updates;
        if a.modal || !ui.job.as_ref()?.is_finished() {
            return None;
        }
        Some((ui.job.take()?, ui.manual))
    })
    .flatten() else {
        return;
    };
    KillTimer(h, POLL_CHECK);
    let result = job.join().unwrap_or(Err(()));
    let notify = with_app(|a| {
        let ui = &mut a.updates;
        if !manual && !ui.schedule.daily {
            return None;
        }
        match result {
            Ok(v) if updates::newer(v) => {
                ui.available = Some(v);
                ui.status = "Update available";
                if !manual && ui.schedule.should_notify(v) {
                    return Some(v);
                }
            }
            Ok(_) => {
                ui.available = None;
                ui.status = "Up to date";
            }
            Err(()) => ui.status = "Check failed. Try again.",
        }
        None
    })
    .flatten();
    if let Some(v) = notify
        && update_balloon(h, v)
    {
        with_app(|a| {
            a.updates.schedule.notified = Some(v);
            a.save_settings();
        });
    }
    redraw(h);
}

unsafe fn view_update(h: H, version: Version) {
    if ShellExecuteW(h, null(), wide(&version.page()).as_ptr(), null(), null(), 1) <= 32 {
        with_app(|a| a.problem = "Could not open GitHub in your browser.".into());
    } else {
        hide(h, false);
    }
}
