//! Custom `rukh://` URI scheme parser and Windows HKCU protocol registration helper.

#[cfg(windows)]
const PROTO_KEY: &str = r"HKCU\Software\Classes\rukh";
#[cfg(windows)]
const CMD_KEY: &str = r"HKCU\Software\Classes\rukh\shell\open\command";

/// Decode a URL query component (`%XX` hex escapes and `+` as space).
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((h << 4) | l);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[inline]
fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Parse a `rukh://import?url=<encoded>` or `rukh://import?pgn=<encoded>` URI
/// (also accepts `rukh://open?url=...`) into a validated import target string.
pub fn parse_rukh_uri(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"');
    let rest = if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("rukh://") {
        &trimmed[7..]
    } else {
        return None;
    };

    let (action, query) = rest.split_once('?')?;
    let action_norm = action.trim_matches('/').to_ascii_lowercase();
    if action_norm != "import" && action_norm != "open" {
        return None;
    }

    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        if key == "url" {
            let decoded = percent_decode(v.trim());
            let target = decoded.trim();
            if target.is_empty() {
                return None;
            }
            let lower = target.to_ascii_lowercase();
            let valid_http = lower.starts_with("https://") || lower.starts_with("http://");
            let valid_site = lower.contains("lichess.org/") || lower.contains("chess.com/");
            let valid_id = (target.len() == 8 || target.len() == 12)
                && target.chars().all(|c| c.is_ascii_alphanumeric());
            if (valid_http && valid_site) || valid_id {
                return Some(target.to_string());
            }
            return None;
        }
        if key == "pgn" {
            let decoded = percent_decode(v.trim());
            let target = decoded.trim();
            if !target.is_empty() {
                return Some(target.to_string());
            }
            return None;
        }
    }
    None
}

/// Returns true if the `rukh://` URI scheme is registered for the current user on Windows.
pub fn is_protocol_registered() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("reg.exe")
            .args(["query", CMD_KEY, "/ve"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Registers or removes the `rukh://` URI scheme under `HKCU\Software\Classes\rukh` on Windows
/// (no administrator privileges required).
pub fn set_protocol_registered(enable: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if enable {
            let exe = std::env::current_exe()
                .map_err(|e| format!("cannot resolve exe path: {e}"))?;
            let cmd = format!("\"{}\" \"%1\"", exe.display());

            let steps: [(&[&str], &str); 3] = [
                (
                    &["add", PROTO_KEY, "/ve", "/t", "REG_SZ", "/d", "URL:Rukh Protocol", "/f"],
                    "protocol root key",
                ),
                (
                    &["add", PROTO_KEY, "/v", "URL Protocol", "/t", "REG_SZ", "/d", "", "/f"],
                    "URL Protocol marker",
                ),
                (
                    &["add", CMD_KEY, "/ve", "/t", "REG_SZ", "/d", &cmd, "/f"],
                    "open command key",
                ),
            ];
            for (args, label) in steps {
                let status = Command::new("reg.exe")
                    .args(args)
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map_err(|e| format!("reg.exe failed for {label}: {e}"))?;
                if !status.success() {
                    return Err(format!("could not register {label}"));
                }
            }
        } else {
            // INTENTIONAL: ignore error if the registry key does not already exist
            let _ = Command::new("reg.exe")
                .args(["delete", PROTO_KEY, "/f"])
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = enable;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lichess_and_chesscom_import_uris() {
        let li = parse_rukh_uri("rukh://import?url=https%3A%2F%2Flichess.org%2Fabcd1234%2Fblack");
        assert_eq!(li.as_deref(), Some("https://lichess.org/abcd1234/black"));

        let cc = parse_rukh_uri(
            "rukh://open/?url=https%3A%2F%2Fwww.chess.com%2Fgame%2Flive%2F1234567890",
        );
        assert_eq!(
            cc.as_deref(),
            Some("https://www.chess.com/game/live/1234567890")
        );

        let id = parse_rukh_uri("rukh://import?url=AbCd1234");
        assert_eq!(id.as_deref(), Some("AbCd1234"));
    }

    #[test]
    fn parses_pgn_import_uri() {
        let pgn = parse_rukh_uri("rukh://import?pgn=1.+e4+e5+2.+Nf3+Nc6");
        assert_eq!(pgn.as_deref(), Some("1. e4 e5 2. Nf3 Nc6"));
    }

    #[test]
    fn rejects_invalid_schemes_hosts_and_empty_params() {
        assert_eq!(parse_rukh_uri("https://lichess.org/abcd1234"), None);
        assert_eq!(parse_rukh_uri("rukh://unknown?url=https%3A%2F%2Flichess.org%2Fabcd1234"), None);
        assert_eq!(parse_rukh_uri("rukh://import?url=https%3A%2F%2Fexample.com%2Fgame"), None);
        assert_eq!(parse_rukh_uri("rukh://import?url=javascript%3Aalert(1)"), None);
        assert_eq!(parse_rukh_uri("rukh://import?url="), None);
        assert_eq!(parse_rukh_uri("rukh://import"), None);
    }
}
