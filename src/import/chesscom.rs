//! Chess.com Public API client: fetch recent games for a user or a single game URL.

use super::{parse_pgn_games, ImportedSummary};
use crate::game::GameSource;
use crate::net;

fn is_valid_username(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn fetch_user_games(username: &str, max: usize) -> Result<Vec<ImportedSummary>, String> {
    let user = username.trim().to_lowercase();
    if !is_valid_username(&user) {
        return Err("Enter a valid Chess.com username (letters, digits, _ or -).".into());
    }
    let archives_url = format!("https://api.chess.com/pub/player/{user}/games/archives");
    let raw = net::get_string(&archives_url, Some("application/json"))?;
    let v: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("Bad Chess.com JSON: {e}"))?;
    let archives = v
        .get("archives")
        .and_then(|a| a.as_array())
        .ok_or("No game archives found for this user")?;
    if archives.is_empty() {
        return Err("User has no archived games".into());
    }

    let mut out = Vec::new();
    // Iterate newest month first until we collect `max` games.
    for arch in archives.iter().rev() {
        let Some(month_url) = arch.as_str() else { continue };
        let body = net::get_string(month_url, Some("application/json"))?;
        let mv: serde_json::Value =
            serde_json::from_str(&body).map_err(|e| format!("Bad month JSON: {e}"))?;
        let Some(games) = mv.get("games").and_then(|g| g.as_array()) else { continue };
        for g in games.iter().rev() {
            let Some(pgn) = g.get("pgn").and_then(|p| p.as_str()) else { continue };
            if let Ok(mut parsed) = parse_pgn_games(pgn, GameSource::ChessCom) {
                if let Some(item) = parsed.pop() {
                    out.push(item);
                    if out.len() >= max.clamp(1, 50) {
                        return Ok(out);
                    }
                }
            }
        }
    }
    if out.is_empty() {
        return Err("No standard PGN games found for this Chess.com user".into());
    }
    Ok(out)
}

pub fn fetch_by_url(url: &str) -> Result<ImportedSummary, String> {
    // Pattern: https://www.chess.com/game/live/123456789 or /game/daily/123456789
    let kind = if url.to_lowercase().contains("/daily/") {
        "daily"
    } else {
        "live"
    };
    let game_id = url
        .split(['/', '?', '#', '&'])
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
        .last()
        .ok_or("Could not extract Chess.com game ID from URL.")?;

    let api = format!("https://www.chess.com/callback/{kind}/game/{game_id}");
    if let Ok(raw) = net::get_string(&api, Some("application/json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
            let headers = v.get("game").and_then(|g| g.get("pgnHeaders"));
            let user_opt = headers
                .and_then(|h| h.get("White").or_else(|| h.get("Black")))
                .and_then(|s| s.as_str())
                .map(|s| s.trim().to_lowercase())
                .filter(|s| is_valid_username(s));
            let date_opt = headers
                .and_then(|h| h.get("Date"))
                .and_then(|s| s.as_str());

            if let Some(user_lower) = user_opt {
                let mut candidate_urls = Vec::new();
                if let Some(date) = date_opt {
                    let parts: Vec<&str> = date.split('.').collect();
                    if parts.len() >= 2
                        && parts[0].len() == 4
                        && parts[0].chars().all(|c| c.is_ascii_digit())
                        && parts[1].len() == 2
                        && parts[1].chars().all(|c| c.is_ascii_digit())
                    {
                        candidate_urls.push(format!(
                            "https://api.chess.com/pub/player/{user_lower}/games/{}/{}",
                            parts[0], parts[1]
                        ));
                    }
                }
                // Fallback: latest monthly archive if date header was absent or mismatched.
                let archives_url = format!("https://api.chess.com/pub/player/{user_lower}/games/archives");
                if let Ok(arch_raw) = net::get_string(&archives_url, Some("application/json")) {
                    if let Ok(av) = serde_json::from_str::<serde_json::Value>(&arch_raw) {
                        if let Some(last_url) = av
                            .get("archives")
                            .and_then(|a| a.as_array())
                            .and_then(|a| a.last())
                            .and_then(|u| u.as_str())
                        {
                            let s = last_url.to_string();
                            if !candidate_urls.contains(&s) {
                                candidate_urls.push(s);
                            }
                        }
                    }
                }

                let needle = format!("/{game_id}");
                for month_url in candidate_urls {
                    if let Ok(body) = net::get_string(&month_url, Some("application/json")) {
                        if let Ok(mv) = serde_json::from_str::<serde_json::Value>(&body) {
                            if let Some(games) = mv.get("games").and_then(|g| g.as_array()) {
                                for g in games.iter().rev() {
                                    let matches = g
                                        .get("url")
                                        .and_then(|u| u.as_str())
                                        .map(|u| u.ends_with(&needle) || u.contains(&format!("{needle}?")))
                                        .unwrap_or(false);
                                    if matches {
                                        if let Some(pgn) = g.get("pgn").and_then(|p| p.as_str()) {
                                            if let Ok(mut parsed) = parse_pgn_games(pgn, GameSource::ChessCom) {
                                                if let Some(item) = parsed.pop() {
                                                    return Ok(item);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Err("Could not fetch this Chess.com game by URL. Paste its PGN or fetch by Chess.com username.".into())
}
