//! 外部プロセスを起動する唯一の場所 (INV-007・INV-012)。

use crate::{KaiError, Result};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const MAX_LOG: usize = 8 * 1024 * 1024;

pub struct Spec<'a> {
    pub exe: &'a Path,
    pub args: Vec<String>,
    pub cwd: &'a Path,
    pub env: Vec<(String, String)>,
    pub log: PathBuf,
    pub timeout: Duration,
    pub memory_limit: u64,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Exited(i32),
    TimedOut,
    Cancelled,
}

/// OS の動作に要る変数だけを渡す。利用者の PATH・鍵・トークンは渡さない (INV-010)。
fn base_env() -> Vec<(String, String)> {
    ["SystemRoot", "SystemDrive", "windir", "ProgramData", "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE"]
        .iter()
        .filter_map(|k| std::env::var(k).ok().map(|v| (k.to_string(), v)))
        .collect()
}

/// 起動して終わるまで待つ。`on_line` は標準出力の 1 行ごと、`cancelled` は約 50 ms ごとに呼ぶ。
pub fn run(spec: Spec, mut on_line: impl FnMut(&str), mut cancelled: impl FnMut() -> bool) -> Result<Outcome> {
    let mut cmd = Command::new(spec.exe);
    cmd.args(&spec.args)
        .current_dir(spec.cwd)
        .env_clear()
        .envs(base_env())
        .envs(spec.env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    no_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| KaiError::new("engine_unavailable", format!("外部エンジンを起動できません: {e}")))?;
    let guard = match KillGroup::attach(&child, spec.memory_limit) {
        Ok(g) => g,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
    };
    let (tx, rx) = mpsc::channel::<(bool, String)>();
    let pump = |r: Box<dyn Read + Send>, out: bool, tx: mpsc::Sender<(bool, String)>| {
        std::thread::spawn(move || {
            let mut r = BufReader::new(r);
            let mut buf = Vec::new();
            // 改行の無い巨大な出力でもメモリを使い切らない
            while matches!(r.by_ref().take(64 * 1024).read_until(b'\n', &mut buf), Ok(n) if n > 0) {
                if tx.send((out, String::from_utf8_lossy(&buf).trim_end().to_string())).is_err() {
                    break;
                }
                buf.clear();
            }
        })
    };
    pump(Box::new(child.stdout.take().expect("piped")), true, tx.clone());
    pump(Box::new(child.stderr.take().expect("piped")), false, tx);

    let mut log = std::fs::File::create(&spec.log)?;
    let mut written = 0usize;
    let mut take = |(out, line): (bool, String)| {
        if written < MAX_LOG {
            written += line.len() + 1;
            let _ = writeln!(log, "{}{line}", if out { "" } else { "[err] " });
        }
        if out {
            on_line(&line);
        }
    };
    let start = Instant::now();
    let outcome = loop {
        if let Ok(l) = rx.recv_timeout(Duration::from_millis(50)) {
            take(l);
        }
        if cancelled() {
            break Outcome::Cancelled;
        }
        if start.elapsed() > spec.timeout {
            break Outcome::TimedOut;
        }
        if let Some(s) = child.try_wait()? {
            break Outcome::Exited(s.code().unwrap_or(-1));
        }
    };
    // 孫プロセスも含めて、自分が起動した組だけを止める
    guard.kill();
    let _ = child.kill();
    let _ = child.wait();
    let until = Instant::now() + Duration::from_secs(2);
    while let Ok(l) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
        take(l);
    }
    Ok(outcome)
}

/// `--version` の出力から、`prefix` に続く版を読む。
pub fn first_line_version(exe: &Path, prefix: &str) -> Result<Option<String>> {
    let dir = std::env::temp_dir().join(format!("kai-probe-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&dir)?;
    let mut version = None;
    let run = run(
        Spec {
            exe,
            args: vec!["--version".into()],
            cwd: &dir,
            env: vec![],
            log: dir.join("log.txt"),
            timeout: Duration::from_secs(20),
            memory_limit: 4 * 1024 * 1024 * 1024,
        },
        |l| {
            if version.is_none() {
                version = l.strip_prefix(prefix).map(|v| v.split(' ').next().unwrap_or(v).to_string());
            }
        },
        || false,
    );
    let _ = std::fs::remove_dir_all(&dir);
    run?;
    Ok(version)
}

/// GUI のアプリを開いて、管理せずに手放す。
pub fn open_gui(exe: &Path, args: &[String], cwd: &Path) -> Result<()> {
    Command::new(exe)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| KaiError::new("engine_unavailable", format!("アプリを起動できません: {e}")))
}

fn explorer() -> PathBuf {
    std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), Into::into).join("explorer.exe")
}

/// フォルダをエクスプローラーで開く。
pub fn explore(dir: &Path) -> Result<()> {
    open_gui(&explorer(), &[dir.to_string_lossy().into_owned()], dir)
}

/// ファイルを、Windows で決めてあるアプリで開く。界が作った動画だけに使う。
pub(crate) fn open_file(file: &Path) -> Result<()> {
    open_gui(&explorer(), &[file.to_string_lossy().into_owned()], file.parent().unwrap_or(file))
}

/// 置き場所の空き (バイト)。分からなければ None。
#[cfg(windows)]
pub(crate) fn free_space(at: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = at.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: wide は 0 で終わり、free はこの呼び出しの間有効
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut())
    };
    (ok != 0).then_some(free)
}
#[cfg(not(windows))]
pub(crate) fn free_space(_: &Path) -> Option<u64> {
    None
}

#[cfg(windows)]
fn no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
}
#[cfg(not(windows))]
fn no_window(_: &mut Command) {}

/// 界が落ちても残らないように、子プロセスを Job Object に入れる。
#[cfg(windows)]
struct KillGroup(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl KillGroup {
    fn attach(child: &Child, memory: u64) -> Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        // SAFETY: 渡す構造体はすべてこの関数の中で有効で、ハンドルは Drop で閉じる
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            let g = KillGroup(job);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_JOB_MEMORY;
            info.JobMemoryLimit = memory as usize;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) != 0
                && AssignProcessToJobObject(job, child.as_raw_handle()) != 0;
            if ok { Ok(g) } else { Err(std::io::Error::last_os_error().into()) }
        }
    }
    fn kill(&self) {
        // SAFETY: self.0 は attach で作った有効なハンドル
        unsafe {
            windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1);
        }
    }
}

#[cfg(windows)]
impl Drop for KillGroup {
    fn drop(&mut self) {
        // SAFETY: 所有しているハンドルを 1 度だけ閉じる
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(not(windows))]
struct KillGroup;
#[cfg(not(windows))]
impl KillGroup {
    fn attach(_: &Child, _: u64) -> Result<Self> {
        Ok(Self)
    }
    fn kill(&self) {}
}

/// 界自身が使っているメモリ (バイト)。
#[cfg(windows)]
pub fn own_memory() -> Option<u64> {
    use windows_sys::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
    // SAFETY: 自分のプロセスの擬似ハンドルと、この関数の中の構造体だけを渡す
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        let n = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        (GetProcessMemoryInfo(GetCurrentProcess(), &mut c, n) != 0).then_some(c.WorkingSetSize as u64)
    }
}
#[cfg(not(windows))]
pub fn own_memory() -> Option<u64> {
    None
}
