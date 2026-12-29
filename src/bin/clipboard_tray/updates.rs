// Only a fixed public endpoint is queried. Compare versions locally, and
// construct browser destinations from numeric components, never remote URLs.
use serde_json::Value;
pub const INSTALLED: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = "https://github.com/Sentinel95/PrivateClipboard/releases";
pub const LIMIT: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u32, u32, u32);
impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let mut number = || parts.next()?.parse::<u32>().ok();
        let version = Self(number()?, number()?, number()?);
        (text == version.to_string()).then_some(version)
    }
    pub fn page(self) -> String {
        format!("{REPO}/tag/v{self}")
    }
}
impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

fn windows_release(item: &Value) -> Option<Version> {
    if item["draft"] != false || item["prerelease"] != false {
        return None;
    }
    let ver = Version::parse(item["tag_name"].as_str()?.strip_prefix('v')?)?;
    let msi = format!("PrivateClipboard-{ver}-x64.msi");
    let url = format!("{REPO}/download/v{ver}/{msi}");
    item["assets"]
        .as_array()?
        .iter()
        .any(|a| {
            a["name"] == msi
                && a["state"] == "uploaded"
                && a["browser_download_url"] == url
                && a["size"].as_u64().unwrap_or(0) > 0
        })
        .then_some(ver)
}
pub fn latest(data: &[u8]) -> Result<Version, ()> {
    if data.len() > LIMIT {
        return Err(());
    }
    let items: Value = serde_json::from_slice(data).map_err(|_| ())?;
    items
        .as_array()
        .ok_or(())?
        .iter()
        .filter_map(windows_release)
        .max()
        .ok_or(())
}
pub fn newer(v: Version) -> bool {
    Version::parse(INSTALLED).is_some_and(|installed| v > installed)
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub daily: bool,
    pub last: u64,
    pub notified: Option<Version>,
}
impl Schedule {
    pub fn from_json(v: &Value) -> Self {
        Self {
            daily: v["daily"].as_bool() == Some(true),
            last: v["last"].as_u64().unwrap_or(0),
            notified: v["notified"].as_str().and_then(Version::parse),
        }
    }
    pub fn json(&self) -> Value {
        serde_json::json!({"daily":self.daily,"last":self.last,"notified":self.notified.map(|v|v.to_string())})
    }
    pub fn due(&self, now: u64) -> bool {
        self.daily && (self.last == 0 || now < self.last || now - self.last >= 86400)
    }
    pub fn should_notify(&self, v: Version) -> bool {
        self.daily && newer(v) && self.notified != Some(v)
    }
}

#[cfg(windows)]
mod http {
    use super::*;
    use std::ptr::null;
    type H = isize;
    #[link(name = "winhttp")]
    unsafe extern "system" {
        fn WinHttpOpen(
            agent: *const u16,
            access: u32,
            proxy: *const u16,
            bypass: *const u16,
            flags: u32,
        ) -> H;
        fn WinHttpSetTimeouts(h: H, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
        fn WinHttpConnect(h: H, host: *const u16, port: u16, reserved: u32) -> H;
        fn WinHttpOpenRequest(
            h: H,
            verb: *const u16,
            path: *const u16,
            version: *const u16,
            referer: *const u16,
            accept: *const *const u16,
            flags: u32,
        ) -> H;
        fn WinHttpSetOption(h: H, option: u32, data: *const u32, len: u32) -> i32;
        fn WinHttpSendRequest(
            h: H,
            headers: *const u16,
            n: u32,
            body: *const u8,
            len: u32,
            total: u32,
            context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(h: H, reserved: H) -> i32;
        fn WinHttpQueryHeaders(
            h: H,
            level: u32,
            name: *const u16,
            out: *mut u32,
            len: *mut u32,
            index: H,
        ) -> i32;
        fn WinHttpReadData(h: H, buf: *mut u8, len: u32, n: *mut u32) -> i32;
        fn WinHttpCloseHandle(h: H) -> i32;
    }
    struct Handle(H);
    impl Handle {
        fn new(h: H) -> Result<Self, ()> {
            if h == 0 { Err(()) } else { Ok(Self(h)) }
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    pub fn check() -> Result<Version, ()> {
        unsafe {
            let session = Handle::new(WinHttpOpen(
                wide("PrivateClipboard-Windows").as_ptr(),
                0,
                null(),
                null(),
                0,
            ))?;
            if WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 8000) == 0 {
                return Err(());
            }
            let conn = Handle::new(WinHttpConnect(
                session.0,
                wide("api.github.com").as_ptr(),
                443,
                0,
            ))?;
            let path = wide("/repos/Sentinel95/PrivateClipboard/releases?per_page=30");
            let req = Handle::new(WinHttpOpenRequest(
                conn.0,
                wide("GET").as_ptr(),
                path.as_ptr(),
                null(),
                null(),
                null(),
                0x00800000,
            ))?;
            // WINHTTP_OPTION_DISABLE_FEATURE: cookies, redirects and automatic authentication.
            let mut status = 0;
            let mut len = 4;
            if WinHttpSetOption(req.0, 63, &7, 4) == 0
                || WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
                || WinHttpReceiveResponse(req.0, 0) == 0
                || WinHttpQueryHeaders(req.0, 0x20000013, null(), &mut status, &mut len, 0) == 0
                || status != 200
            {
                return Err(());
            }
            let mut data = Vec::new();
            let mut buf = [0u8; 16384];
            let start = std::time::Instant::now();
            loop {
                let mut n = 0;
                if start.elapsed().as_secs() >= 20
                    || WinHttpReadData(req.0, buf.as_mut_ptr(), buf.len() as u32, &mut n) == 0
                    || data.len() + n as usize > LIMIT
                {
                    return Err(());
                }
                if n == 0 {
                    break;
                }
                data.extend_from_slice(&buf[..n as usize]);
            }
            latest(&data)
        }
    }
}
#[cfg(windows)]
pub use http::check;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn release(ver: &str) -> Value {
        let name = format!("PrivateClipboard-{ver}-x64.msi");
        json!({"draft":false,"prerelease":false,"tag_name":format!("v{ver}"),"assets":[{
            "name":name,"size":2000,"state":"uploaded","browser_download_url":format!("{REPO}/download/v{ver}/{name}")}]})
    }
    #[test]
    fn stable_numeric_order_and_official_page() {
        let data = json!([release("0.9.9"), release("0.10.0"), release("0.9.10")]);
        let v = latest(data.to_string().as_bytes()).unwrap();
        assert_eq!(v, Version(0, 10, 0));
        assert_eq!(
            v.page(),
            "https://github.com/Sentinel95/PrivateClipboard/releases/tag/v0.10.0"
        );
        assert!(newer(Version(u32::MAX, 0, 0)));
        assert!(!newer(Version::parse(INSTALLED).unwrap()));
        assert!(!newer(Version(0, 8, 1)));
    }
    #[test]
    fn skips_mac_drafts_previews_and_spoofed_assets() {
        let mut entries = vec![release("3.0.0"); 7];
        entries[0]["draft"] = json!(true);
        entries[1]["prerelease"] = json!(true);
        entries[2]["assets"][0]["name"] = json!("PrivateClipboard.dmg");
        entries[3]["assets"][0]["browser_download_url"] = json!("https://example.org/evil.msi");
        entries[4]["assets"][0]["state"] = json!("new");
        entries[5]["assets"][0]["size"] = json!(0);
        entries[6]["tag_name"] = json!("v3.0.0-macos");
        assert!(latest(json!(entries).to_string().as_bytes()).is_err());
        entries.push(release("0.9.5"));
        assert_eq!(
            latest(json!(entries).to_string().as_bytes()),
            Ok(Version(0, 9, 5))
        );
    }
    #[test]
    fn invalid_replies_are_not_success() {
        for payload in ["", "[]", "bad json", r#"{"message":"rate limited"}"#] {
            assert!(latest(payload.as_bytes()).is_err());
        }
        for v in [
            "1.0",
            "1.2.3-rc1",
            "01.0.0",
            "1.0.1/../../",
            "2.0.0.1",
            "4294967296.1.2",
        ] {
            assert!(Version::parse(v).is_none());
        }
        assert!(latest(&vec![b' '; LIMIT + 1]).is_err());
    }
    #[test]
    fn explicit_opt_in_cadence_and_one_notification_per_release() {
        let mut s = Schedule::from_json(&json!({"daily":"true"}));
        assert!(!s.due(123456));
        s.daily = true;
        assert!(s.due(123456));
        s.last = 123456;
        assert!(!s.due(s.last + 86399));
        assert!(s.due(s.last + 86400));
        let v = Version(20, 0, 0);
        assert!(s.should_notify(v));
        s.notified = Some(v);
        let mut restored = Schedule::from_json(&s.json());
        assert_eq!(s, restored);
        assert!(!restored.should_notify(v));
        assert!(restored.should_notify(Version(20, 1, 0)));
        restored.daily = false;
        assert!(!restored.should_notify(Version(20, 1, 0)));
    }
}
