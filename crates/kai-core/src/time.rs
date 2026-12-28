use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// UTC の ISO 8601。
pub fn iso(ms: u64) -> String {
    let secs = ms / 1000;
    let (days, rem) = ((secs / 86400) as i64, secs % 86400);
    // 1970-01-01 からの日数を暦に直す (Howard Hinnant の civil_from_days)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem / 60 % 60, rem % 60)
}

pub fn now() -> String {
    iso(now_ms())
}

/// 画面に出す時刻。PC の時間帯で「今日 21:05」か「2026-12-28 21:05」にする。読めないものはそのまま返す。
pub fn local(iso: &str) -> String {
    let (Some(at), Some(today)) = (to_local(iso), to_local(&now())) else { return iso.into() };
    let day = |t: &[u16; 5]| format!("{:04}-{:02}-{:02}", t[0], t[1], t[2]);
    let day = if at[..3] == today[..3] { "今日".into() } else { day(&at) };
    format!("{day} {:02}:{:02}", at[3], at[4])
}

/// 年・月・日・時・分
#[cfg(windows)]
fn to_local(iso: &str) -> Option<[u16; 5]> {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
    let [y, m, d, h, min] = parts(iso)?;
    let utc = SYSTEMTIME { wYear: y, wMonth: m, wDayOfWeek: 0, wDay: d, wHour: h, wMinute: min, wSecond: 0, wMilliseconds: 0 };
    let mut out = utc;
    // SAFETY: 渡す 2 つは、この関数の中にある正しい大きさの値。null は今の時間帯を指す
    let ok = unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut out) };
    (ok != 0).then_some([out.wYear, out.wMonth, out.wDay, out.wHour, out.wMinute])
}

#[cfg(not(windows))]
fn to_local(iso: &str) -> Option<[u16; 5]> {
    parts(iso)
}

fn parts(iso: &str) -> Option<[u16; 5]> {
    let mut n = iso.strip_suffix('Z')?.split(['-', 'T', ':']).map(|x| x.parse::<u16>().ok());
    Some([n.next()??, n.next()??, n.next()??, n.next()??, n.next()??])
}

#[cfg(test)]
mod tests {
    #[test]
    fn local_times_are_readable() {
        assert!(super::local(&super::now()).starts_with("今日 "));
        // 時間帯がどこでも、前後 1 日には収まる
        let t = super::local("2024-02-28T12:34:56Z");
        assert!(["2024-02-27", "2024-02-28", "2024-02-29"].iter().any(|d| t.starts_with(d)) && t.len() == 16, "{t}");
        assert_eq!(super::local("壊れた時刻"), "壊れた時刻");
    }

    #[test]
    fn iso_dates() {
        assert_eq!(super::iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(super::iso(1_709_210_096_000), "2024-02-29T12:34:56Z");
    }
}
