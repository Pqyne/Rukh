//! Groq LLM integration for natural-language chess move & game explanations.

use crate::net;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const GROQ_URL: &str = "https://api.groq.com/openai/v1/chat/completions";

pub const GROQ_MODELS: &[&str] = &[
    "openai/gpt-oss-120b",
    "llama-3.3-70b-versatile",
    "llama-3.1-8b-instant",
    "gemma2-9b-it",
];

#[derive(Clone, Serialize, Deserialize)]
pub struct AiConfig {
    pub api_key: String,
    pub model: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        AiConfig {
            api_key: String::new(),
            model: GROQ_MODELS[0].to_string(),
        }
    }
}

impl AiConfig {
    fn path() -> PathBuf {
        PathBuf::from("assets/ai_config.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = Self::path().parent() {
            let _ = std::fs::create_dir_all(p);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), json);
        }
    }
}

use shakmaty::{Chess, Color, Position};

pub fn board_pieces_summary(pos: &Chess) -> String {
    let board = pos.board();
    let mut w = Vec::new();
    let mut b = Vec::new();
    for (sq, piece) in board.iter() {
        let s = format!("{}{}", piece.role.upper_char(), sq);
        if piece.color == Color::White {
            w.push(s);
        } else {
            b.push(s);
        }
    }
    format!("White pieces: [{}] | Black pieces: [{}]", w.join(", "), b.join(", "))
}

pub fn explain_move(
    cfg: &AiConfig,
    fen: &str,
    pieces_summary: &str,
    mover_color: &str,
    played_san: Option<&str>,
    class_label: Option<&str>,
    eval_str: &str,
    best_san: Option<&str>,
    reason: Option<&str>,
) -> Result<String, String> {
    let key = cfg.api_key.trim();
    if key.is_empty() {
        return Err("Enter your Groq API key in Settings first.".into());
    }

    let prompt = format!(
        "STRICT BOARD FACTS (DO NOT HALLUCINATE PIECES):\n\
         Move played by: {mover_color}\n\
         Played move: {} (Classification: {})\n\
         Resulting Position FEN: {fen}\n\
         Exact Pieces on Board NOW: {pieces_summary}\n\
         Engine Eval (White POV): {eval_str}\n\
         Engine Best Move (before this move): {}\n\
         Technical note: {}\n\
         Speak as Rukh in STRICTLY 1-2 crisp lines (max 28 words total). State directly why {mover_color}'s move is good or bad and name the exact better move/threat using ONLY the listed pieces and squares. No intro, no reasoning, no extra text.",
        played_san.unwrap_or("None"),
        class_label.unwrap_or("N/A"),
        best_san.unwrap_or("N/A"),
        reason.unwrap_or("N/A")
    );

    let mut body = serde_json::json!({
        "model": cfg.model,
        "messages": [
            { "role": "system", "content": "You are Rukh, a sharp chess coach. Output STRICTLY 1-2 short lines (under 28 words total). Be concrete and direct: state the exact tactical/positional point and exact piece/square. Never confuse White and Black. Never show thinking or preamble." },
            { "role": "user", "content": prompt }
        ],
        "temperature": 0.2,
        "max_tokens": if cfg.model.contains("gpt-oss") { 512 } else { 200 }
    });
    if cfg.model.contains("gpt-oss") {
        body["reasoning_effort"] = serde_json::json!("low");
    }

    let resp = net::agent()
        .post(GROQ_URL)
        .set("Authorization", &format!("Bearer {key}"))
        .set("Content-Type", "application/json")
        .send_json(body)
        .map_err(|e| match e {
            ureq::Error::Status(code, r) => {
                let detail = r.into_string().unwrap_or_default();
                let short: String = detail.chars().take(180).collect();
                format!("Groq API HTTP {code}: {short}")
            }
            other => format!("Groq API error: {other}"),
        })?;

    let v: serde_json::Value = resp
        .into_json()
        .map_err(|e| format!("Invalid Groq JSON: {e}"))?;
    let text = v
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("Empty response from Groq")?;
    Ok(text.to_string())
}
