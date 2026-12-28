//! PC を分け合うための順番と、時間の上限 (ADR 0019)。
//! 重い検査は PC 全体で同時に 1 つ。鍵は OS のファイルの鍵なので、落ちたり止められたりしても残らない。

use std::fs::{File, OpenOptions, TryLockError};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 子に渡す印。順番を持ったまま、中でもう一度 xtask を呼んでも待たない。
const HELD: &str = "KAI_TURN_HELD";
const NEED_GB: u64 = 10;

pub struct Turn(#[expect(dead_code, reason = "持っている間だけ鍵がかかる")] File);

pub fn ci() -> bool {
    std::env::var_os("CI").is_some()
}

/// 順番を取る。使われていれば、誰が使っているかを出して待つ。CI では要らない。
pub fn take(root: &Path, what: &str) -> Result<Option<Turn>, String> {
    if ci() || std::env::var_os(HELD).is_some() {
        return Ok(None);
    }
    let me = format!("{what}、{}、PID {}", root.display(), std::process::id());
    let say = |s: &str| eprintln!("{s}");
    let t = wait(&std::env::temp_dir(), &me, Duration::from_secs(1), Duration::from_secs(90 * 60), &say)?;
    // 待っている間に減ることがあるので、番が来てから見る
    if let Some(gb) = free_gb(root).filter(|gb| *gb < NEED_GB) {
        return Err(format!(
            "空き容量が {gb} GB しかありません ({NEED_GB} GB 要ります)。使い終わった作業フォルダの target を消してください (.claude/worktrees/*/target)"
        ));
    }
    Ok(Some(t))
}

fn wait(dir: &Path, me: &str, every: Duration, limit: Duration, say: &dyn Fn(&str)) -> Result<Turn, String> {
    // Windows では鍵のかかったファイルを読めないので、使っている人は別のファイルに書く
    let (lock, note) = (dir.join("kai-dev-turn.lock"), dir.join("kai-dev-turn.txt"));
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(&lock).map_err(|e| format!("{}: {e}", lock.display()))?;
    let (start, mut told) = (Instant::now(), None::<Instant>);
    loop {
        match file.try_lock() {
            Ok(()) => break,
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(e)) => return Err(format!("{}: {e}", lock.display())),
        }
        let who = std::fs::read_to_string(&note).unwrap_or_default();
        if start.elapsed() >= limit {
            return Err(format!("順番が来ませんでした。使っているもの: {who}"));
        }
        if told.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
            say(&format!("順番待ち ({} 秒)。使っているもの: {who}", start.elapsed().as_secs()));
            told = Some(Instant::now());
        }
        std::thread::sleep(every);
    }
    std::fs::write(&note, me).map_err(|e| format!("{}: {e}", note.display()))?;
    Ok(Turn(file))
}

/// 決めた時間。長くかかると分かっているときだけ `KAI_LIMIT_MIN` で延ばす。CI は CI の側の上限に任せる。
pub fn limit(minutes: u64) -> Duration {
    if ci() {
        return Duration::from_secs(24 * 3600);
    }
    let asked = std::env::var("KAI_LIMIT_MIN").ok().and_then(|v| v.parse().ok());
    Duration::from_secs(asked.unwrap_or(minutes) * 60)
}

/// 動かして、終わりの状態と出力を返す。上限を過ぎたら、起動したものを子も含めて止める。
/// `show` なら、出力は溜めずにそのまま見せる。
pub fn run(c: &mut Command, limit: Duration, show: bool) -> Result<(bool, String), String> {
    let name = c.get_program().to_string_lossy().into_owned();
    let pipe = || if show { Stdio::inherit() } else { Stdio::piped() };
    let mut child =
        c.env(HELD, "1").stdin(Stdio::null()).stdout(pipe()).stderr(pipe()).spawn().map_err(|e| format!("{name} を起動できません: {e}"))?;
    let group = Group::of(&child)?;
    let parts = [collect(child.stdout.take()), collect(child.stderr.take())];
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break Some(s);
        }
        if start.elapsed() >= limit {
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    if status.is_none() {
        group.stop(&mut child);
        let _ = child.wait();
    }
    // 残った子が出力の口を握っていると終わらないので、待ちすぎない
    let end = Instant::now();
    while parts.iter().any(|p| !p.0.is_finished()) && end.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let left = parts.iter().any(|p| !p.0.is_finished());
    let text: String = parts.iter().map(|p| String::from_utf8_lossy(&p.1.lock().unwrap()).into_owned()).collect();
    match status {
        Some(s) => Ok((s.success(), text)),
        None => {
            let mut m = format!("{} 秒の上限を過ぎたので止めました", limit.as_secs());
            if left {
                m += "。止めきれなかった処理が残っています";
            }
            for t in stuck(&text) {
                m += &format!("\n終わらなかったテスト: {t}");
            }
            let lines: Vec<&str> = text.lines().filter(|l| !l.contains("... ok") && !l.trim().is_empty()).collect();
            Err(format!("{m}\n{}", lines[lines.len().saturating_sub(20)..].join("\n")))
        }
    }
}

type Part = (std::thread::JoinHandle<()>, Arc<Mutex<Vec<u8>>>);

fn collect(from: Option<impl Read + Send + 'static>) -> Part {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let to = buf.clone();
    let t = std::thread::spawn(move || {
        let Some(mut from) = from else { return };
        let mut b = [0; 8192];
        while let Ok(n @ 1..) = from.read(&mut b) {
            to.lock().unwrap().extend_from_slice(&b[..n]);
        }
    });
    (t, buf)
}

/// 60 秒を超えたと出た後、終わらなかったテスト。
fn stuck(text: &str) -> Vec<&str> {
    let long = text.lines().filter_map(|l| l.trim().strip_prefix("test ")?.split_once(" has been running for over ").map(|x| x.0));
    long.filter(|t| {
        !text.lines().any(|l| l.trim().strip_prefix("test ").and_then(|l| l.strip_prefix(t)).is_some_and(|l| l.starts_with(" ... ")))
    })
    .collect()
}

/// 起動したものの組。xtask が止められたときも、残さず一緒に終わる。
#[cfg(windows)]
struct Group(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Group {
    fn of(child: &Child) -> Result<Self, String> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        // SAFETY: 構造体は 0 で初期化してよい型で、大きさを正しく渡している。ハンドルは Drop で閉じる
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let g = Group(job);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = std::mem::size_of_val(&info) as u32;
            let ok = !job.is_null()
                && SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size) != 0
                && AssignProcessToJobObject(job, child.as_raw_handle()) != 0;
            // すぐ終わったものは組に入れられないが、止める必要も無い
            if ok || std::io::Error::last_os_error().raw_os_error() == Some(5) {
                Ok(g)
            } else {
                Err(format!("処理の組を作れません: {}", std::io::Error::last_os_error()))
            }
        }
    }
    fn stop(&self, child: &mut Child) {
        // SAFETY: 自分が作ったハンドル
        unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1) };
        let _ = child.kill();
    }
}

#[cfg(windows)]
impl Drop for Group {
    fn drop(&mut self) {
        // SAFETY: 自分が作ったハンドルを 1 回だけ閉じる
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(not(windows))]
struct Group;

#[cfg(not(windows))]
impl Group {
    fn of(_: &Child) -> Result<Self, String> {
        Ok(Group)
    }
    fn stop(&self, child: &mut Child) {
        let _ = child.kill();
    }
}

#[cfg(windows)]
fn free_gb(at: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = PathBuf::from(at).as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: 0 で終わる文字列と、書き込み先の u64 を渡している
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut())
    };
    (ok != 0).then_some(free >> 30)
}

#[cfg(not(windows))]
fn free_gb(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kai-xtask-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    const TICK: Duration = Duration::from_millis(10);

    #[test]
    fn only_one_holds_the_turn_and_the_others_see_who() {
        let d = dir("turn");
        let first = wait(&d, "full、A", TICK, TICK, &|_| {}).unwrap();
        let said = std::cell::RefCell::new(String::new());
        let e = wait(&d, "e2e、B", TICK, TICK * 5, &|s| said.borrow_mut().push_str(s)).err().unwrap();
        assert!(e.contains("full、A") && said.borrow().contains("full、A"), "{e}");
        // 待っている間に空けば、続きが始まる
        let t = std::thread::spawn(move || {
            std::thread::sleep(TICK * 10);
            drop(first);
        });
        let second = wait(&d, "e2e、B", TICK, Duration::from_secs(20), &|_| {}).unwrap();
        t.join().unwrap();
        assert_eq!(std::fs::read_to_string(d.join("kai-dev-turn.txt")).unwrap(), "e2e、B");
        drop(second);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn a_run_past_its_limit_is_stopped_with_its_children() {
        let start = Instant::now();
        // cmd の子の ping が、出力の口を握り続ける
        let e = run(
            Command::new("cmd").args(["/c", "echo test a::b has been running for over 60 seconds& ping -n 60 127.0.0.1"]),
            Duration::from_secs(1),
            false,
        )
        .unwrap_err();
        assert!(e.contains("上限") && e.contains("終わらなかったテスト: a::b") && !e.contains("止めきれなかった"), "{e}");
        assert!(start.elapsed() < Duration::from_secs(5));
        let (ok, out) = run(Command::new("cmd").args(["/c", "echo out& echo err 1>&2& exit 3"]), Duration::from_secs(20), false).unwrap();
        assert!(!ok && out.contains("out") && out.contains("err"), "{out}");
    }

    #[test]
    fn a_slow_test_that_finished_is_not_reported() {
        let s = "test a::slow has been running for over 60 seconds\ntest a::hang has been running for over 60 seconds\ntest a::slow ... ok\ntest a::hanger ... ok\n";
        assert_eq!(stuck(s), ["a::hang"]);
    }
}
