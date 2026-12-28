//! WinHTTP で 1 回だけ要求を送る。証明書の検査は Windows の既定のまま (緩めない)。

use crate::wide;
use kai_core::relay::Request;
use kai_core::{KaiError, Result};
use std::ffi::c_void;
use std::ptr::null;
use windows_sys::Win32::Networking::WinHttp::*;

const MAX_RESPONSE: usize = 1024 * 1024;

pub enum Port {
    Https,
    /// この PC の中だけの試験用。製品のコードからは作れない
    #[cfg(test)]
    PlainLocal(u16),
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: 空でない、自分が開いたハンドルだけを持つ
        unsafe { WinHttpCloseHandle(self.0) };
    }
}
fn open(h: *mut c_void) -> Result<Handle> {
    if h.is_null() { Err(offline()) } else { Ok(Handle(h)) }
}
fn check(ok: i32) -> Result<()> {
    if ok == 0 { Err(offline()) } else { Ok(()) }
}
fn offline() -> KaiError {
    let n = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    KaiError::new("offline", format!("スマホの預かり先とつながりませんでした (番号 {n})。書き出した HTML はそのまま使えます"))
}

pub fn send(host: &str, port: Port, r: &Request) -> Result<(u16, Vec<u8>)> {
    let (port, secure) = match port {
        Port::Https => (443, WINHTTP_FLAG_SECURE),
        #[cfg(test)]
        Port::PlainLocal(p) => (p, 0),
    };
    // 見出しに改行を混ぜて、別の見出しを足せないようにする
    if [host, r.path, r.key].iter().any(|s| s.chars().any(|c| c.is_control() || c == ' ')) {
        return Err(KaiError::invalid("送り先の指定が正しくありません"));
    }
    let agent = wide(concat!("kai/", env!("CARGO_PKG_VERSION")));
    let (host, method, path) = (wide(host), wide(r.method), wide(r.path));
    let mut headers = format!("Authorization: Bearer {}\r\n", r.key);
    if !r.content_type.is_empty() {
        headers += &format!("Content-Type: {}\r\n", r.content_type);
    }
    let headers: Vec<u16> = headers.encode_utf16().collect();
    let size = u32::try_from(r.body.len()).map_err(|_| KaiError::new("limit_exceeded", "送る内容が大きすぎます"))?;

    // SAFETY: 文字列は終端付きで、body と headers も含めて呼び出しの間生きている。ハンドルは子から先に閉じる
    unsafe {
        let session = open(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
        check(WinHttpSetTimeouts(session.0, 10_000, 10_000, 60_000, 30_000))?;
        let connection = open(WinHttpConnect(session.0, host.as_ptr(), port, 0))?;
        let request = open(WinHttpOpenRequest(connection.0, method.as_ptr(), path.as_ptr(), null(), null(), null(), secure))?;
        // 転送・Cookie・Windows の自動ログインを使わない
        let off: u32 = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        check(WinHttpSetOption(request.0, WINHTTP_OPTION_DISABLE_FEATURE, (&raw const off).cast(), 4))?;
        let body = if r.body.is_empty() { null() } else { r.body.as_ptr().cast::<c_void>() };
        check(WinHttpSendRequest(request.0, headers.as_ptr(), headers.len() as u32, body, size, size, 0))?;
        check(WinHttpReceiveResponse(request.0, std::ptr::null_mut()))?;
        let (mut status, mut n) = (0u32, 4u32);
        check(WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut n,
            std::ptr::null_mut(),
        ))?;
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut got = 0u32;
            check(WinHttpReadData(request.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut got))?;
            if got == 0 {
                return Ok((status as u16, out));
            }
            out.extend_from_slice(&buf[..got as usize]);
            if out.len() > MAX_RESPONSE {
                return Err(KaiError::new("limit_exceeded", "預かり先の応答が大きすぎます"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// 1 回だけ答えるサーバー。受け取った要求を返す。
    fn once(answer: Vec<u8>) -> (u16, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let (mut got, mut buf) = (Vec::new(), [0u8; 4096]);
            loop {
                let n = s.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                let want = text.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length: ")?.parse().ok()).unwrap_or(0);
                if text.split_once("\r\n\r\n").is_some_and(|(_, b)| b.len() >= want) {
                    let _ = s.write_all(&answer);
                    return text;
                }
            }
        });
        (port, t)
    }
    fn put(port: u16, key: &str) -> Result<(u16, Vec<u8>)> {
        send(
            "127.0.0.1",
            Port::PlainLocal(port),
            &Request { method: "PUT", path: "/api/x", key, content_type: "application/json", body: b"{}" },
        )
    }

    // Integrity: INV-010
    #[test]
    fn a_request_carries_only_the_key_and_never_follows_a_redirect() {
        let (port, t) = once(b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/steal\r\nContent-Length: 2\r\n\r\nno".to_vec());
        assert_eq!(put(port, "abc").unwrap(), (302, b"no".to_vec()));
        let got = t.join().unwrap();
        assert!(
            got.starts_with("PUT /api/x HTTP/1.1\r\n") && got.contains("Authorization: Bearer abc\r\n") && got.ends_with("\r\n\r\n{}"),
            "{got}"
        );
        assert!(got.contains("User-Agent: kai/") && !got.contains("Cookie"), "{got}");
    }

    #[test]
    fn oversized_answers_broken_headers_and_dead_hosts_are_errors() {
        let mut big = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", MAX_RESPONSE + 1).into_bytes();
        big.resize(big.len() + MAX_RESPONSE + 1, b'x');
        let (port, _t) = once(big);
        assert_eq!(put(port, "abc").unwrap_err().code, "limit_exceeded");
        assert_eq!(put(port, "a\r\nX-Evil: 1").unwrap_err().code, "invalid_argument");
        let dead = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert_eq!(put(dead, "abc").unwrap_err().code, "offline");
    }
}
