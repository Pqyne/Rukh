//! Small blocking HTTP helpers (always called from background threads).

use std::io::Read;
use std::time::Duration;

pub const USER_AGENT: &str = "Rukh/0.1 (offline chess analyzer; contact: local-user)";

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .user_agent(USER_AGENT)
        .build()
}

fn map_err(url: &str, e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(404, _) => format!("Not found (404): {url}"),
        ureq::Error::Status(429, _) => "Rate limited by server (429). Wait a minute and retry.".to_string(),
        ureq::Error::Status(code, _) => format!("HTTP {code} for {url}"),
        ureq::Error::Transport(t) => format!("Network error: {t}"),
    }
}

pub fn get_string(url: &str, accept: Option<&str>) -> Result<String, String> {
    let mut req = agent().get(url);
    if let Some(a) = accept {
        req = req.set("Accept", a);
    }
    let resp = req.call().map_err(|e| map_err(url, e))?;
    let mut s = String::new();
    resp.into_reader()
        .take(200 * 1024 * 1024)
        .read_to_string(&mut s)
        .map_err(|e| format!("Read error: {e}"))?;
    Ok(s)
}

pub fn get_bytes(url: &str) -> Result<Vec<u8>, String> {
    let resp = agent().get(url).call().map_err(|e| map_err(url, e))?;
    let mut v = Vec::new();
    resp.into_reader()
        .take(500 * 1024 * 1024)
        .read_to_end(&mut v)
        .map_err(|e| format!("Read error: {e}"))?;
    Ok(v)
}
