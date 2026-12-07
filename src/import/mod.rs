//! Game importers for Lichess, Chess.com, URLs and raw PGN.

pub mod chesscom;
pub mod lichess;

use crate::game::{GameRecord, GameSource};
use crate::pgn::parse_pgn;

#[derive(Clone, Debug)]
pub struct ImportedSummary {
    pub title: String,
    pub subtitle: String,
    pub game: GameRecord,
}

pub fn parse_pgn_games(text: &str, source: GameSource) -> Result<Vec<ImportedSummary>, String> {
    let parsed = parse_pgn(text);
    if parsed.is_empty() {
        return Err("No valid PGN games found".into());
    }
    let mut out = Vec::new();
    for g in parsed {
        if let Ok(rec) = GameRecord::from_pgn(&g, source.clone()) {
            let w = rec.player(shakmaty::Color::White);
            let b = rec.player(shakmaty::Color::Black);
            let res = rec.result();
            let tc = rec.header("TimeControl").unwrap_or("?");
            let date = rec.header("UTCDate").or_else(|| rec.header("Date")).unwrap_or("");
            out.push(ImportedSummary {
                title: format!("{w} vs {b} ({res})"),
                subtitle: format!("{date} | {tc} | {} plies", rec.len()),
                game: rec,
            });
        }
    }
    if out.is_empty() {
        return Err("Could not parse any legal games from the PGN".into());
    }
    Ok(out)
}

/// Detect whether the user pasted a Lichess URL/ID or a Chess.com URL.
pub fn import_url_or_pgn(input: &str) -> Result<Vec<ImportedSummary>, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Input is empty".into());
    }
    if trimmed.contains("lichess.org/") {
        return lichess::fetch_by_url(trimmed).map(|g| vec![g]);
    }
    if trimmed.contains("chess.com/") {
        return chesscom::fetch_by_url(trimmed).map(|g| vec![g]);
    }
    // Check if it looks like a bare 8-char Lichess game ID.
    if (trimmed.len() == 8 || trimmed.len() == 12)
        && trimmed.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return lichess::fetch_by_id(&trimmed[..8]).map(|g| vec![g]);
    }
    parse_pgn_games(trimmed, GameSource::Pgn)
}
