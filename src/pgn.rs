//! Tolerant PGN reader: headers, mainline SAN moves, %clk clock annotations.
//! Variations, NAGs and other comments are skipped.

#[derive(Clone, Debug, Default)]
pub struct PgnMove {
    pub san: String,
    /// Remaining clock in seconds after this move, from `[%clk h:mm:ss]`.
    pub clock: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct PgnGame {
    pub headers: Vec<(String, String)>,
    pub moves: Vec<PgnMove>,
}

impl PgnGame {
    pub fn header(&self, key: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
}

/// Parse "[%clk 0:03:12.5]" style clock tags inside a comment.
pub fn parse_clock(comment: &str) -> Option<f32> {
    let idx = comment.find("%clk")?;
    let rest = comment.get(idx + 4..)?.trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == ':' || c == '.'))
        .unwrap_or(rest.len());
    let t = rest.get(..end)?;
    let mut total = 0f32;
    for part in t.split(':') {
        let v: f32 = part.parse().ok()?;
        total = total * 60.0 + v;
    }
    Some(total)
}

fn is_result(tok: &str) -> bool {
    matches!(tok, "1-0" | "0-1" | "1/2-1/2" | "*" | "½-½")
}

/// Parse one or many games from PGN text.
pub fn parse_pgn(text: &str) -> Vec<PgnGame> {
    let mut games = Vec::new();
    let mut cur = PgnGame::default();
    let mut in_moves = false;
    let text = text.trim_start_matches('\u{feff}');
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let n = chars.len();
    let mut var_depth = 0usize;

    let flush = |cur: &mut PgnGame, games: &mut Vec<PgnGame>| {
        if !cur.headers.is_empty() || !cur.moves.is_empty() {
            games.push(std::mem::take(cur));
        }
    };

    while i < n {
        let c = chars[i];
        match c {
            '[' if var_depth == 0 => {
                // A header line. If we were in movetext, a new game starts.
                if in_moves {
                    flush(&mut cur, &mut games);
                    in_moves = false;
                }
                let start = i + 1;
                let mut j = start;
                let mut in_quotes = false;
                while j < n {
                    if chars[j] == '"' && (j == 0 || chars[j - 1] != '\\') {
                        in_quotes = !in_quotes;
                    }
                    if chars[j] == ']' && !in_quotes {
                        break;
                    }
                    j += 1;
                }
                let inner: String = chars[start..j.min(n)].iter().collect();
                if let Some(sp) = inner.find(char::is_whitespace) {
                    let key = inner[..sp].trim().to_string();
                    let val = inner[sp..].trim().trim_matches('"').replace("\\\"", "\"");
                    if !key.is_empty() {
                        cur.headers.push((key, val));
                    }
                }
                i = j + 1;
            }
            '{' => {
                let start = i + 1;
                let mut j = start;
                while j < n && chars[j] != '}' {
                    j += 1;
                }
                if var_depth == 0 {
                    let comment: String = chars[start..j.min(n)].iter().collect();
                    if let Some(clk) = parse_clock(&comment) {
                        if let Some(last) = cur.moves.last_mut() {
                            last.clock = Some(clk);
                        }
                    }
                }
                i = j + 1;
            }
            ';' => {
                while i < n && chars[i] != '\n' {
                    i += 1;
                }
            }
            '(' => {
                var_depth += 1;
                i += 1;
            }
            ')' => {
                var_depth = var_depth.saturating_sub(1);
                i += 1;
            }
            c if c.is_whitespace() => i += 1,
            _ => {
                let start = i;
                while i < n {
                    let ch = chars[i];
                    if ch.is_whitespace() || matches!(ch, '{' | '(' | ')' | ';' | '[') {
                        break;
                    }
                    i += 1;
                }
                let tok: String = chars[start..i].iter().collect();
                in_moves = true;
                if var_depth > 0 {
                    continue;
                }
                if is_result(&tok) {
                    flush(&mut cur, &mut games);
                    in_moves = false;
                    continue;
                }
                if tok.starts_with('$') {
                    continue;
                }
                // Strip move numbers like "12." or "12..." possibly glued to the move ("12.e4").
                let mut t = tok.as_str();
                let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
                if digits > 0 && t[digits..].starts_with('.') {
                    t = t[digits..].trim_start_matches('.');
                }
                if t.is_empty() || t.chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                let cleaned = t.trim_end_matches(['!', '?', '+', '#']);
                if cleaned.eq_ignore_ascii_case("e.p.") || cleaned.eq_ignore_ascii_case("ep") {
                    continue;
                }
                let san: String = if cleaned.eq_ignore_ascii_case("o-o-o") || cleaned == "0-0-0" {
                    "O-O-O".to_string()
                } else if cleaned.eq_ignore_ascii_case("o-o") || cleaned == "0-0" {
                    "O-O".to_string()
                } else {
                    cleaned.to_string()
                };
                if san == "--" || san.is_empty() {
                    continue;
                }
                cur.moves.push(PgnMove { san, clock: None });
            }
        }
    }
    flush(&mut cur, &mut games);
    games
}

/// Escape a header value for PGN output.
pub fn escape(v: &str) -> String {
    v.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headers_moves_and_clocks() {
        let pgn = r#"[Event "Test"]
[White "A"]
[Black "B"]

1. e4 { [%clk 0:05:00] } 1... e5 { [%clk 0:04:58.5] } 2. Nf3 (2. f4 exf4) 2... Nc6 $1 3. Bb5!? a6 1-0

[Event "Second"]

1. d4 d5 *"#;
        let games = parse_pgn(pgn);
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].header("White"), Some("A"));
        let sans: Vec<_> = games[0].moves.iter().map(|m| m.san.as_str()).collect();
        assert_eq!(sans, vec!["e4", "e5", "Nf3", "Nc6", "Bb5", "a6"]);
        assert_eq!(games[0].moves[0].clock, Some(300.0));
        assert_eq!(games[0].moves[1].clock, Some(298.5));
        assert_eq!(games[1].moves.len(), 2);
    }

    #[test]
    fn castling_with_zeros() {
        let g = parse_pgn("1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. 0-0 0-0-0 *");
        assert_eq!(g[0].moves[6].san, "O-O");
        assert_eq!(g[0].moves[7].san, "O-O-O");
    }
}
