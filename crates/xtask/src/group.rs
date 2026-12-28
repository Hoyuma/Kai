//! 起動したものの組。xtask 自身を先に入れておくので、子も孫も、生まれたときから組の中にいる。
//! 起動した後に入れると、その前に生まれた孫が漏れる。xtask が止められると、組ごと終わる。

#[cfg(windows)]
mod windows {
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_TERMINATE, TerminateProcess};

    /// 閉じると自分も終わるので、最後まで閉じない。
    static JOB: OnceLock<Result<usize, String>> = OnceLock::new();

    pub fn enter() -> Result<(), String> {
        let job = JOB.get_or_init(|| {
            // SAFETY: 構造体は 0 で初期化してよい型で、大きさを正しく渡している
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let size = std::mem::size_of_val(&info) as u32;
                let ok = !job.is_null()
                    && SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size) != 0
                    && AssignProcessToJobObject(job, GetCurrentProcess()) != 0;
                if ok { Ok(job as usize) } else { Err(format!("処理の組を作れません: {}", std::io::Error::last_os_error())) }
            }
        });
        job.clone().map(|_| ())
    }

    pub fn others() -> Vec<u32> {
        let Some(Ok(job)) = JOB.get() else { return vec![] };
        // 先頭に u32 の数が 2 つ、その後に番号が並ぶ
        let mut buf = vec![0usize; 4097];
        let size = std::mem::size_of_val(buf.as_slice()) as u32;
        // SAFETY: 書き込み先の大きさを正しく渡し、書かれた数までしか読まない
        let n = unsafe {
            QueryInformationJobObject(*job as _, JobObjectBasicProcessIdList, buf.as_mut_ptr().cast(), size, std::ptr::null_mut());
            (*buf.as_ptr().cast::<[u32; 2]>())[1] as usize
        };
        buf[1..].iter().take(n).map(|p| *p as u32).filter(|p| *p != std::process::id()).collect()
    }

    /// 自分のほかを全部止める。止めている間に生まれたものも、いなくなるまで見る。
    pub fn stop() {
        for _ in 0..100 {
            let left = others();
            if left.is_empty() {
                return;
            }
            for p in left {
                // SAFETY: 組の中の番号だけを開き、開けたハンドルを 1 回だけ閉じる
                unsafe {
                    let h = OpenProcess(PROCESS_TERMINATE, 0, p);
                    if !h.is_null() {
                        TerminateProcess(h, 1);
                        CloseHandle(h);
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
pub fn enter() -> Result<(), String> {
    Ok(())
}
#[cfg(not(windows))]
pub fn stop() {}
