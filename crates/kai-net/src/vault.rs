//! 宛先と鍵を、Windows の資格情報の保管 (今のユーザーだけが読める) に置く。

use crate::wide;
use kai_core::relay::Config;
use kai_core::{KaiError, Result};
use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
};

pub const TARGET: &str = "kai/phone-relay";

fn failed(what: &str) -> KaiError {
    // SAFETY: 直前の呼び出しの結果を読むだけ
    KaiError::new("vault_failed", format!("Windows の資格情報を{what}ませんでした (番号 {})", unsafe { GetLastError() }))
}

pub fn load(target: &str) -> Result<Option<Config>> {
    let name = wide(target);
    let mut p: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: name は終端付きで呼び出し中は生きている。成功したときだけ p を読み、読み終えてから返す
    unsafe {
        if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) == 0 {
            return if GetLastError() == ERROR_NOT_FOUND { Ok(None) } else { Err(failed("読め")) };
        }
        let n = (*p).CredentialBlobSize as usize;
        let blob = if n == 0 { &[][..] } else { std::slice::from_raw_parts((*p).CredentialBlob, n) };
        let c = serde_json::from_slice(blob);
        CredFree(p.cast());
        c.map(Some).map_err(|_| KaiError::corrupt("保管してあるスマホの設定が壊れています。設定し直してください"))
    }
}

pub fn save(target: &str, c: Option<&Config>) -> Result<()> {
    let mut name = wide(target);
    let Some(c) = c else {
        // SAFETY: name は終端付き
        let ok = unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) != 0 || GetLastError() == ERROR_NOT_FOUND };
        return if ok { Ok(()) } else { Err(failed("消せ")) };
    };
    let mut blob = serde_json::to_vec(c).map_err(|e| KaiError::new("internal", e.to_string()))?;
    let mut user = wide("kai");
    // SAFETY: 全項目が 0 で正しい構造体。指す先はすべて呼び出しの間生きている
    let ok = unsafe {
        let mut cred: CREDENTIALW = std::mem::zeroed();
        cred.Type = CRED_TYPE_GENERIC;
        cred.TargetName = name.as_mut_ptr();
        cred.UserName = user.as_mut_ptr();
        cred.CredentialBlobSize = blob.len() as u32;
        cred.CredentialBlob = blob.as_mut_ptr();
        cred.Persist = CRED_PERSIST_LOCAL_MACHINE;
        CredWriteW(&cred, 0) != 0
    };
    if ok { Ok(()) } else { Err(failed("書け")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Integrity: INV-010
    #[test]
    fn settings_survive_in_the_windows_vault_and_can_be_removed() {
        // 本物の設定に触れないよう、試験だけの名前を使う
        let target = format!("kai-test/{}", std::process::id());
        assert!(load(&target).unwrap().is_none());
        let c = Config { url: "https://a.example".into(), key: "k".repeat(64), allow_ai: true, accept_asks: false };
        save(&target, Some(&c)).unwrap();
        let back = load(&target).unwrap().unwrap();
        assert_eq!((back.url, back.key, back.allow_ai, back.accept_asks), (c.url, c.key, true, false));
        save(&target, None).unwrap();
        save(&target, None).unwrap();
        assert!(load(&target).unwrap().is_none());
    }
}
