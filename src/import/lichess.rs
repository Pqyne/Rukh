//! Lichess API client: fetch a user's recent games or a single game by URL/ID.

use super::{parse_pgn_games, ImportedSummary};
use crate::game::GameSource;
use crate::net;

pub fn fetch_user_games(username: &str, max: usize) -> Result<Vec<ImportedSummary>, String> {
    let user = username.trim();
    if user.is_empty() {
        return Err("Enter a Lichess username".into());
    }
    let url = format!(
        "https://lichess.org/api/games/user/{user}?max={}&clocks=true&opening=true&pgnInJson=false",
        max.clamp(1, 50)
    );
    let pgn = net::get_string(&url, Some("application/x-chess-pgn"))?;
    parse_pgn_games(&pgn, GameSource::Lichess)
}

pub fn fetch_by_id(id: &str) -> Result<ImportedSummary, String> {
    let clean = id.trim();
    let url = format!("https://lichess.org/game/export/{clean}?clocks=true&opening=true");
    let pgn = net::get_string(&url, Some("application/x-chess-pgn"))?;
    let games = parse_pgn_games(&pgn, GameSource::Lichess)?;
    games
        .into_iter()
        .next()
        .ok_or_else(|| "Game not found on Lichess".into())
}

pub fn fetch_by_url(url: &str) -> Result<ImportedSummary, String> {
    // Examples:
    // https://lichess.org/abcd1234
    // https://lichess.org/abcd1234/black#24
    let after = url
        .split("lichess.org/")
        .nth(1)
        .ok_or("Invalid Lichess URL")?;
    let id = after
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .chars()
        .take(8)
        .collect::<String>();
    if id.len() < 8 {
        return Err("Could not extract Lichess game ID from URL".into());
    }
    fetch_by_id(&id)
}
