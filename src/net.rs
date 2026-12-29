//! Small blocking HTTP helpers (always called from background threads).

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

pub const USER_AGENT: &str = "Rukh/0.1 (offline chess analyzer; contact: local-user)";

/// Global privacy gate synced with `AppSettings::allow_internet`.
static NET_ALLOWED: AtomicBool = AtomicBool::new(false);

static SHARED_AGENT: OnceLock<ureq::Agent> = OnceLock::new();

pub fn set_net_allowed(allowed: bool) {
    NET_ALLOWED.store(allowed, Ordering::Relaxed);
}

pub fn is_net_allowed() -> bool {
    NET_ALLOWED.load(Ordering::Relaxed)
}

pub fn agent() -> &'static ureq::Agent {
    SHARED_AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout_read(Duration::from_secs(60))
            .timeout(Duration::from_secs(90))
            .user_agent(USER_AGENT)
            .build()
    })
}

fn check_allowed() -> Result<(), String> {
    if !is_net_allowed() {
        return Err("Internet access is disabled in Settings (offline mode).".to_string());
    }
    Ok(())
}

fn map_err(url: &str, e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(404, _) => format!("Not found (404): {url}"),
        ureq::Error::Status(429, _) => {
            "Rate limited by server (429). Wait a minute and retry.".to_string()
        }
        ureq::Error::Status(code, _) => format!("HTTP {code} for {url}"),
        ureq::Error::Transport(t) => format!("Network error: {t}"),
    }
}

pub fn get_string_limited(
    url: &str,
    accept: Option<&str>,
    max_bytes: u64,
) -> Result<String, String> {
    check_allowed()?;
    let mut req = agent()
        .get(url)
        .set("Cache-Control", "no-cache")
        .set("Pragma", "no-cache");
    if let Some(a) = accept {
        req = req.set("Accept", a);
    }
    let resp = req.call().map_err(|e| map_err(url, e))?;
    let mut s = String::new();
    resp.into_reader()
        .take(max_bytes)
        .read_to_string(&mut s)
        .map_err(|e| format!("Read error: {e}"))?;
    Ok(s)
}

pub fn get_string(url: &str, accept: Option<&str>) -> Result<String, String> {
    get_string_limited(url, accept, 200 * 1024 * 1024)
}

pub fn get_bytes_limited(url: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
    check_allowed()?;
    let resp = agent().get(url).call().map_err(|e| map_err(url, e))?;
    let mut v = Vec::new();
    resp.into_reader()
        .take(max_bytes)
        .read_to_end(&mut v)
        .map_err(|e| format!("Read error: {e}"))?;
    Ok(v)
}

pub fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    get_bytes_limited(url, 500 * 1024 * 1024)
}
