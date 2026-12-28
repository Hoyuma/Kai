//! 界が通信する唯一の場所 (AG-NET-01、INV-010)。Windows の WinHTTP で、設定した 1 か所へだけ https で送る。
//! 何を送ってよいかは kai-core の relay が決める。

#[cfg(windows)]
mod http;
#[cfg(windows)]
mod vault;

#[cfg(windows)]
pub struct WindowsLink;

#[cfg(windows)]
impl kai_core::relay::Link for WindowsLink {
    fn send(&self, host: &str, r: &kai_core::relay::Request) -> kai_core::Result<(u16, Vec<u8>)> {
        http::send(host, http::Port::Https, r)
    }
    fn load(&self) -> kai_core::Result<Option<kai_core::relay::Config>> {
        vault::load(vault::TARGET)
    }
    fn save(&self, c: Option<&kai_core::relay::Config>) -> kai_core::Result<()> {
        vault::save(vault::TARGET, c)
    }
}

/// この PC で使える通信。Windows 以外では使えない。
pub fn attach(kai: kai_core::Kai) -> kai_core::Kai {
    #[cfg(windows)]
    let kai = kai.with_link(std::sync::Arc::new(WindowsLink));
    kai
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
