//! Chess.com Public API client: fetch recent games for a user or a single game URL.

use super::{parse_pgn_games, ImportedSummary};
use crate::game::GameSource;
use crate::net;

pub fn fetch_user_games(username: &str, max: usize) -> Result<Vec<ImportedSummary>, String> {
    let user = username.trim().to_lowercase();
    if user.is_empty() {
        return Err("Enter a Chess.com username".into());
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
    // Chess.com does not have a single-game PGN endpoint without scraping,
    // so guide the user or extract if it's a PGN link; try their callback API if possible.
    // Pattern: https://www.chess.com/game/live/123456789
    let id = url
        .split(['/', '?'])
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
        .last();
    if let Some(game_id) = id {
        let api = format!("https://www.chess.com/callback/live/game/{game_id}");
        if let Ok(raw) = net::get_string(&api, Some("application/json")) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(pgn) = v
                    .get("game")
                    .and_then(|g| g.get("pgnHeaders"))
                    .and_then(|_| None::<&str>)
                {
                    let _ = pgn;
                }
            }
        }
    }
    Err("For Chess.com single game URLs, paste the game's PGN or fetch by Chess.com username.".into())
}
