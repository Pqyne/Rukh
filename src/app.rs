//! Main egui application: board + eval bar + analysis/review panels + import/engine modals.

use rukh::ai::{board_pieces_summary, explain_move, AiConfig, GROQ_MODELS};
use rukh::avatars::AvatarCache;
use rukh::badges::{app_icon_texture, BadgeAtlas, MenuIcons};
use rukh::board_view::{draw_board, draw_eval_bar, BoardAction, BoardInput, BoardState};
use rukh::engine::jobs::{LiveEvent, LiveWorker, ReviewEvent, ReviewRunner, ReviewTask, ThreatResult};
use rukh::engine::{hash_position, stockfish_dl, EngineChoice, Limits, PvLine};
use rukh::game::{move_squares, GameRecord};
use rukh::hardware::HardwareProfile;
use rukh::history::ReviewHistory;
use rukh::import::{chesscom, import_url_or_pgn, lichess, ImportedSummary};
use rukh::openings::OpeningBook;
use rukh::pieces::{PieceAtlas, PIECE_SETS};
use rukh::review::{GameReview, MoveClass};
use rukh::sound::{SoundKind, SoundPlayer};
use rukh::theme::{theme_by_name, ACCENT, PANEL_BG, PANEL_BG_DARK, TEXT_DIM, THEMES};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Key, Layout, Pos2, RichText, ScrollArea,
    Sense, Stroke, Ui, Vec2,
};
use shakmaty::san::San;
use shakmaty::{Chess, Color, Move, Position, Square};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct InternetPref {
    asked: bool,
    online_enabled: bool,
}

impl InternetPref {
    fn path() -> PathBuf {
        PathBuf::from("assets/internet_pref.json")
    }
    fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Self {
                asked: false,
                online_enabled: false,
            })
    }
    fn save(&self) {
        if let Some(p) = Self::path().parent() {
            let _ = std::fs::create_dir_all(p);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), json);
        }
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct StarredUsers {
    lichess: Option<String>,
    chesscom: Option<String>,
}

impl StarredUsers {
    fn path() -> PathBuf {
        PathBuf::from("assets/starred_users.json")
    }
    fn load() -> Self {
        if let Ok(s) = std::fs::read_to_string(Self::path()) {
            if let Ok(parsed) = serde_json::from_str::<Self>(&s) {
                return parsed;
            }
        }
        // Migrate legacy single-user file if present.
        let mut out = Self::default();
        if let Ok(raw) = std::fs::read_to_string("assets/starred_user.txt") {
            if let Some((plat, uname)) = raw.trim().split_once(':') {
                let u = uname.trim();
                if !u.is_empty() {
                    if plat.eq_ignore_ascii_case("lichess") {
                        out.lichess = Some(u.to_string());
                    } else if plat.eq_ignore_ascii_case("chesscom") {
                        out.chesscom = Some(u.to_string());
                    }
                }
            }
        }
        out
    }
    fn save(&self) {
        if let Some(p) = Self::path().parent() {
            let _ = std::fs::create_dir_all(p);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), json);
        }
    }
    fn is_starred(&self, is_lichess: bool, user: &str) -> bool {
        let slot = if is_lichess { &self.lichess } else { &self.chesscom };
        slot.as_deref().map(|s| s.eq_ignore_ascii_case(user.trim())).unwrap_or(false)
    }
    fn toggle(&mut self, is_lichess: bool, user: &str) {
        let clean = user.trim();
        if clean.is_empty() {
            return;
        }
        let slot = if is_lichess { &mut self.lichess } else { &mut self.chesscom };
        if slot.as_deref().map(|s| s.eq_ignore_ascii_case(clean)).unwrap_or(false) {
            *slot = None;
        } else {
            *slot = Some(clean.to_string());
        }
        self.save();
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct RecentUsers {
    lichess: Vec<String>,
    chesscom: Vec<String>,
}

impl RecentUsers {
    fn path() -> PathBuf {
        PathBuf::from("assets/recent_users.json")
    }
    fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    fn push(&mut self, is_lichess: bool, name: &str) {
        let clean = name.trim().to_string();
        if clean.is_empty() {
            return;
        }
        let list = if is_lichess { &mut self.lichess } else { &mut self.chesscom };
        list.retain(|x| !x.eq_ignore_ascii_case(&clean));
        list.insert(0, clean);
        list.truncate(8);
        if let Some(p) = Self::path().parent() {
            let _ = std::fs::create_dir_all(p);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), json);
        }
    }
}

#[derive(Clone)]
struct EngineMatchConfig {
    white: EngineChoice,
    black: EngineChoice,
    white_depth: u32,
    black_depth: u32,
    white_ms: u64,
    black_ms: u64,
    human_delay_s: f32,
    paused: bool,
    next_move_at: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Home,
    ReviewHub,
    Workspace,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RightTab {
    Moves,
    Review,
    Engine,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImportTab {
    Lichess,
    ChessCom,
    PgnOrUrl,
}

pub struct RukhApp {
    hw: HardwareProfile,
    data_dir: PathBuf,
    atlas: PieceAtlas,
    badges: BadgeAtlas,
    avatars: AvatarCache,
    app_icon_tex: Option<egui::TextureHandle>,
    menu_icons: MenuIcons,
    book: OpeningBook,
    book_dl: Option<Receiver<Result<OpeningBook, String>>>,
    sound: SoundPlayer,

    // Board & game state.
    game: GameRecord,
    ply: usize,
    /// When the user plays an exploration move off the mainline, we branch temporarily.
    explore: Option<(usize, GameRecord)>,
    explore_review: Option<GameReview>,
    board_state: BoardState,
    flipped: bool,
    theme_name: String,
    show_best_arrow: bool,
    show_heatmap: bool,
    show_hanging: bool,
    show_threat: bool,
    threat_rx: Option<Receiver<ThreatResult>>,
    threat_cache: Option<ThreatResult>,

    // Engine & live analysis.
    engine_choice: EngineChoice,
    available_engines: Vec<EngineChoice>,
    live: LiveWorker,
    live_enabled: bool,
    multipv: usize,
    live_lines: Vec<PvLine>,
    live_depth: u32,
    live_nps: u64,
    live_engine_name: String,

    // Full game review.
    review: GameReview,
    prev_review: Option<(String, GameReview)>,
    review_runner: Option<ReviewRunner>,
    review_depth: u32,
    review_workers: usize,
    review_status: Option<String>,
    review_engine_label: Option<String>,
    reviewed_engines: Vec<String>,
    replay_playing: bool,
    replay_speed: f32,
    replay_next_at: Option<f64>,
    replay_step_start: Option<f64>,

    // Stockfish download.
    sf_dl_rx: Option<Receiver<Result<PathBuf, String>>>,
    sf_dl_status: Option<String>,

    // Modals & tabs.
    screen: Screen,
    home_active_card: Option<usize>,
    home_popup_rects: [Option<egui::Rect>; 5],
    play_vs_engine: Option<Color>,
    play_engine_depth: u32,
    engine_move_rx: Option<Receiver<(u64, Option<Move>)>>,
    engine_move_gen: u64,
    engine_match: Option<EngineMatchConfig>,
    show_ev_e_modal: bool,
    eve_cfg: EngineMatchConfig,
    eve_sim_rx: Option<Receiver<GameRecord>>,
    show_custom_pos: bool,
    custom_board: shakmaty::Board,
    custom_turn: Color,
    custom_brush: Option<shakmaty::Piece>,
    show_arrow_confirm: bool,
    show_game_over: bool,
    show_resign_confirm: Option<bool>,
    manual_outcome: Option<(&'static str, Color32, &'static str)>,
    show_review_picker: bool,
    show_missed_best: bool,
    premove_queue: Vec<(Square, Square)>,
    allow_premove: bool,
    allow_multipremove: bool,
    hold_and_release: bool,
    resign_armed: bool,
    analysis_mode: bool,
    right_tab: RightTab,
    show_import: bool,
    import_tab: ImportTab,
    import_user: String,
    import_pgn: String,
    import_results: Vec<ImportedSummary>,
    import_history: Vec<(ImportTab, String, Vec<ImportedSummary>)>,
    import_last_query: (ImportTab, String),
    import_limit: usize,
    import_no_more: bool,
    import_err: Option<String>,
    import_rx: Option<Receiver<Result<Vec<ImportedSummary>, String>>>,
    recent_users: RecentUsers,
    starred_users: StarredUsers,

    show_settings: bool,
    settings_tab: usize,
    online_enabled: bool,
    show_internet_prompt: bool,
    show_feedback: bool,
    feedback_text: String,
    feedback_status: Option<String>,
    feedback_rx: Option<Receiver<Result<(), String>>>,
    show_history: bool,
    review_history: ReviewHistory,
    ai_cfg: AiConfig,
    ai_rx: Option<Receiver<(usize, Result<String, String>)>>,
    ai_reply: Option<String>,
    ai_move_notes: std::collections::HashMap<usize, String>,
    ai_auto_explain: bool,
    fen_input: String,
    status_msg: Option<String>,
}

impl RukhApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_style(&cc.egui_ctx);
        let hw = HardwareProfile::detect();
        let data_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        let assets_dir = if PathBuf::from("assets").exists() || !data_dir.join("assets").exists() {
            PathBuf::from("assets")
        } else {
            data_dir.join("assets")
        };
        let engines_dir = PathBuf::from("engines");

        let mut available_engines = Vec::new();
        let local = stockfish_dl::find_local_engines(&engines_dir);
        for p in &local {
            if p.file_stem().map(|s| s.to_string_lossy().to_lowercase().contains("stockfish")).unwrap_or(false) {
                available_engines.push(EngineChoice::Uci(p.clone()));
            }
        }
        available_engines.push(EngineChoice::Pro);
        available_engines.push(EngineChoice::Lite);
        for p in local {
            let c = EngineChoice::Uci(p);
            if !available_engines.contains(&c) {
                available_engines.push(c);
            }
        }
        let engine_choice = available_engines[0].clone();

        let internet_pref = InternetPref::load();
        let online_enabled = internet_pref.online_enabled;
        let show_internet_prompt = !internet_pref.asked;

        let book = OpeningBook::load_local(&assets_dir.join("openings"));
        let book_dl = if online_enabled && !assets_dir.join("openings/a.tsv").exists() {
            let dir = assets_dir.join("openings");
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(OpeningBook::download_and_load(&dir));
            });
            Some(rx)
        } else {
            None
        };

        let has_stockfish = available_engines.iter().any(|c| {
            matches!(c, EngineChoice::Uci(p) if p
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase().contains("stockfish"))
                .unwrap_or(false))
        });
        let (sf_dl_rx, sf_dl_status) = if !has_stockfish {
            let dir = engines_dir.clone();
            let hw_clone = hw.clone();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(stockfish_dl::download_stockfish(&dir, &hw_clone, &|_| {}));
            });
            (Some(rx), Some("Downloading Stockfish (default engine)...".into()))
        } else {
            (None, None)
        };

        let threads = if hw.is_low_end() { 1 } else { (hw.logical_cores / 2).clamp(1, 4) };
        let hash_mb = if hw.is_low_end() { 32 } else { 128 };
        let live = LiveWorker::spawn(engine_choice.clone(), threads, hash_mb);

        let mut app = RukhApp {
            review_workers: hw.default_workers(),
            review_depth: if hw.is_low_end() { 10 } else { 14 },
            hw,
            data_dir,
            atlas: PieceAtlas::new(assets_dir.clone(), "cburnett"),
            badges: BadgeAtlas::new(),
            avatars: AvatarCache::new(),
            app_icon_tex: app_icon_texture(&cc.egui_ctx),
            menu_icons: MenuIcons::load(&cc.egui_ctx),
            sound: SoundPlayer::new(assets_dir),
            book,
            book_dl,
            game: GameRecord::default(),
            ply: 0,
            explore: None,
            explore_review: None,
            board_state: BoardState::default(),
            flipped: false,
            theme_name: "Green".into(),
            show_best_arrow: true,
            show_heatmap: false,
            show_hanging: false,
            show_threat: false,
            threat_rx: None,
            threat_cache: None,
            live_engine_name: engine_choice.label(),
            engine_choice: engine_choice.clone(),
            available_engines,
            live,
            live_enabled: true,
            multipv: 3,
            live_lines: Vec::new(),
            live_depth: 0,
            live_nps: 0,
            review: GameReview::empty(0),
            prev_review: None,
            review_runner: None,
            review_status: None,
            review_engine_label: None,
            reviewed_engines: Vec::new(),
            replay_playing: false,
            replay_speed: 1.0,
            replay_next_at: None,
            replay_step_start: None,
            sf_dl_rx,
            sf_dl_status,
            screen: Screen::Home,
            home_active_card: None,
            home_popup_rects: [None; 5],
            play_vs_engine: None,
            play_engine_depth: 8,
            engine_move_rx: None,
            engine_move_gen: 0,
            engine_match: None,
            show_ev_e_modal: false,
            eve_cfg: EngineMatchConfig {
                white: engine_choice.clone(),
                black: engine_choice.clone(),
                white_depth: 10,
                black_depth: 10,
                white_ms: 800,
                black_ms: 800,
                human_delay_s: 0.9,
                paused: false,
                next_move_at: None,
            },
            eve_sim_rx: None,
            show_custom_pos: false,
            custom_board: shakmaty::Board::default(),
            custom_turn: Color::White,
            custom_brush: Some(Color::White.queen()),
            show_arrow_confirm: false,
            show_game_over: false,
            show_resign_confirm: None,
            manual_outcome: None,
            show_review_picker: false,
            show_missed_best: false,
            premove_queue: Vec::new(),
            allow_premove: true,
            allow_multipremove: false,
            hold_and_release: true,
            resign_armed: false,
            analysis_mode: false,
            right_tab: RightTab::Moves,
            show_import: false,
            import_tab: ImportTab::Lichess,
            import_user: String::new(),
            import_pgn: String::new(),
            import_results: Vec::new(),
            import_history: Vec::new(),
            import_last_query: (ImportTab::Lichess, String::new()),
            import_limit: 20,
            import_no_more: false,
            import_err: None,
            import_rx: None,
            recent_users: RecentUsers::load(),
            starred_users: StarredUsers::load(),
            show_settings: false,
            settings_tab: 0,
            online_enabled,
            show_internet_prompt,
            show_feedback: false,
            feedback_text: String::new(),
            feedback_status: None,
            feedback_rx: None,
            show_history: false,
            review_history: ReviewHistory::load(),
            ai_cfg: AiConfig::load(),
            ai_rx: None,
            ai_reply: None,
            ai_move_notes: std::collections::HashMap::new(),
            ai_auto_explain: true,
            fen_input: String::new(),
            status_msg: None,
        };
        app.trigger_live();
        app
    }

    fn active_pos(&self) -> &Chess {
        if let Some((eply, eg)) = &self.explore {
            &eg.positions[*eply]
        } else {
            &self.game.positions[self.ply]
        }
    }

    fn active_history(&self) -> Vec<u64> {
        if let Some((eply, eg)) = &self.explore {
            eg.history_before(*eply)
        } else {
            self.game.history_before(self.ply)
        }
    }

    fn active_last_move(&self) -> Option<(Square, Square)> {
        if let Some((eply, eg)) = &self.explore {
            (*eply > 0).then(|| move_squares(&eg.moves[*eply - 1]))
        } else {
            (self.ply > 0).then(|| move_squares(&self.game.moves[self.ply - 1]))
        }
    }

    fn play_move_sound(&self, pos_after: &Chess, m: &Move) {
        if pos_after.is_game_over() {
            self.sound.play(SoundKind::Notify);
        } else if m.capture().is_some() {
            self.sound.play(SoundKind::Capture);
        } else {
            self.sound.play(SoundKind::Move);
        }
    }

    fn goto_ply(&mut self, p: usize) {
        let clamped = p.min(self.game.len());
        let was_explore = self.explore.is_some();
        let prev_ply = self.ply;
        self.explore = None;
        self.explore_review = None;
        if clamped != prev_ply || was_explore {
            self.ply = clamped;
            self.show_missed_best = false;
            if clamped > prev_ply && clamped > 0 {
                let m = &self.game.moves[clamped - 1];
                let pos_after = &self.game.positions[clamped];
                self.play_move_sound(pos_after, m);
            }
            self.board_state.reset_selection();
            self.board_state.clear_annotations();
            self.trigger_live();
            if self.show_threat {
                self.trigger_threat();
            }
            if self.ai_auto_explain && clamped > 0 {
                self.request_ai_explain(clamped);
            }
        }
    }

    fn request_ai_explain(&mut self, target_ply: usize) {
        if self.ai_cfg.api_key.trim().is_empty() || self.ai_rx.is_some() {
            return;
        }
        if target_ply > 0 && self.ai_move_notes.contains_key(&target_ply) {
            return;
        }
        let cfg = self.ai_cfg.clone();
        let pos = if let Some((eply, eg)) = &self.explore {
            eg.positions[*eply].clone()
        } else {
            self.game.positions[target_ply].clone()
        };
        let fen = if let Some((eply, eg)) = &self.explore {
            eg.fen_at(*eply)
        } else {
            self.game.fen_at(target_ply)
        };
        let pieces = board_pieces_summary(&pos);
        let played_san = if self.explore.is_none() && target_ply > 0 {
            self.game.sans.get(target_ply - 1).cloned()
        } else {
            None
        };
        let ev = if self.explore.is_none() && target_ply > 0 {
            self.review.moves.get(target_ply - 1).and_then(|o| o.clone())
        } else {
            None
        };
        let eval_str = self
            .live_lines
            .first()
            .map(|l| l.score.display())
            .or_else(|| self.review.white_score_at(&self.game, target_ply).map(|s| s.display()))
            .unwrap_or_else(|| "0.00".into());
        let mover_color = if target_ply > 0 {
            if self
                .game
                .positions
                .get(target_ply - 1)
                .map(|p| p.turn() == Color::White)
                .unwrap_or(pos.turn() == Color::Black)
            {
                "White"
            } else {
                "Black"
            }
        } else if pos.turn() == Color::White {
            "White"
        } else {
            "Black"
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = explain_move(
                &cfg,
                &fen,
                &pieces,
                mover_color,
                played_san.as_deref(),
                ev.as_ref().map(|e| e.class.label()),
                &eval_str,
                ev.as_ref().map(|e| e.best_san.as_str()),
                ev.as_ref().map(|e| e.reason.as_str()),
            );
            let _ = tx.send((target_ply, res));
        });
        self.ai_rx = Some(rx);
    }

    fn cancel_engine_move(&mut self) {
        self.engine_move_gen = self.engine_move_gen.wrapping_add(1);
        self.engine_move_rx = None;
    }

    fn maybe_trigger_engine_move(&mut self) {
        let Some(human_color) = self.play_vs_engine else { return };
        if self.explore.is_some() || self.ply != self.game.len() {
            return;
        }
        let pos = self.game.positions[self.ply].clone();
        if pos.is_game_over() || pos.turn() == human_color {
            return;
        }
        if self.engine_move_rx.is_some() {
            return;
        }
        let choice = self.engine_choice.clone();
        let hist = self.game.history_before(self.ply);
        let depth = self.play_engine_depth;
        let gen = self.engine_move_gen;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let stop = std::sync::atomic::AtomicBool::new(false);
            let mv = match choice.create(1, 32) {
                Ok(mut eng) => eng
                    .analyze(&pos, &hist, &Limits::depth(depth).with_movetime(1200), 1, &stop, &mut |_| {})
                    .ok()
                    .and_then(|lines| lines.into_iter().next())
                    .and_then(|l| l.pv.into_iter().next()),
                Err(_) => None,
            };
            let _ = tx.send((gen, mv));
        });
        self.engine_move_rx = Some(rx);
    }

    /// Stores current live lines for the current ply only when deep enough and not shallower
    /// than what is already stored (keeps move grades stable instead of flickering).
    fn store_live_lines_stable(&mut self) {
        let n = self.game.len();
        if self.review.positions.len() < n + 1 {
            self.review.positions.resize(n + 1, None);
        }
        if self.review.moves.len() < n {
            self.review.moves.resize(n, None);
        }
        if self.ply >= self.review.positions.len() {
            return;
        }
        let new_depth = self.live_lines.first().map(|l| l.depth).unwrap_or(0);
        let old_depth = self.review.positions[self.ply]
            .as_ref()
            .and_then(|v| v.first())
            .map(|l| l.depth)
            .unwrap_or(0);
        if new_depth >= 10 && new_depth >= old_depth {
            self.review.positions[self.ply] = Some(self.live_lines.clone());
        }
    }

    /// Smart Analysis grades only the player's own moves, never the engine's.
    fn strip_engine_moves(&mut self) {
        let Some(human) = self.play_vs_engine else { return };
        for i in 0..self.game.len().min(self.review.moves.len()) {
            if self.game.positions[i].turn() != human {
                self.review.moves[i] = None;
            }
        }
    }

    fn live_review_update(&mut self) {
        self.store_live_lines_stable();
        self.review.recompute(&self.game, &self.book);
        self.strip_engine_moves();
    }

    /// Appends a move to the live game. In Smart Analysis the review is kept (not wiped)
    /// so every played move gets its classification badge live.
    fn commit_live_move(&mut self, m: Move) {
        if self.play_vs_engine.is_some() && self.analysis_mode {
            let n = self.game.len();
            if self.review.positions.len() < n + 1 {
                self.review.positions.resize(n + 1, None);
            }
            if self.review.moves.len() < n {
                self.review.moves.resize(n, None);
            }
            self.store_live_lines_stable();
            // Pre-evaluated candidates: if the played move is one of the analysed top lines,
            // its score is already known, so grade it instantly without re-searching.
            let seed: Option<PvLine> = self
                .live_lines
                .iter()
                .find(|l| l.pv.first() == Some(&m) && l.depth >= 10)
                .map(|l| PvLine {
                    score: l.score.negate(),
                    depth: l.depth,
                    pv: l.pv.iter().skip(1).cloned().collect(),
                });
            self.game.push_move(m);
            let n2 = self.game.len();
            self.review.positions.resize(n2 + 1, None);
            self.review.moves.resize(n2, None);
            if let Some(s) = seed {
                if self.review.positions[n2].is_none() {
                    self.review.positions[n2] = Some(vec![s]);
                }
            }
            self.review.recompute(&self.game, &self.book);
            self.strip_engine_moves();
        } else {
            self.game.push_move(m);
            self.review = GameReview::empty(self.game.len());
        }
    }

    fn play_user_move(&mut self, m: Move) {
        // If we are in mainline and the user plays the exact mainline move, advance mainline.
        if self.explore.is_none() && self.ply < self.game.len() && self.game.moves[self.ply] == m {
            self.goto_ply(self.ply + 1);
            return;
        }
        if self.explore.is_none() && self.ply == self.game.len() && self.game.source == rukh::game::GameSource::Free {
            self.commit_live_move(m.clone());
            self.ply += 1;
            self.play_move_sound(&self.game.positions[self.ply], &m);
            if self.game.positions[self.ply].is_game_over() && self.play_vs_engine.is_some() {
                self.show_game_over = true;
            }
            self.trigger_live();
            self.maybe_trigger_engine_move();
            if self.ai_auto_explain {
                self.request_ai_explain(self.ply);
            }
            return;
        }
        // Otherwise create/extend temporary exploration branch.
        let (eply, mut eg) = match self.explore.take() {
            Some((ep, g)) => (ep, g),
            None => {
                let mut g = self.game.clone();
                g.truncate(self.ply);
                let mut er = GameReview::empty(g.len());
                for i in 0..=self.ply {
                    if let Some(lines) = self.review.positions.get(i).and_then(|o| o.as_ref()) {
                        er.positions[i] = Some(lines.clone());
                    }
                }
                self.explore_review = Some(er);
                (self.ply, g)
            }
        };
        eg.truncate(eply);
        eg.push_move(m.clone());
        if let Some(er) = &mut self.explore_review {
            er.positions.truncate(eply + 1);
            er.positions.push(None);
            er.moves.truncate(eply);
            er.moves.push(None);
            if !self.live_lines.is_empty() && er.positions[eply].is_none() {
                er.positions[eply] = Some(self.live_lines.clone());
            }
            er.recompute(&eg, &self.book);
        }
        self.play_move_sound(&eg.positions[eply + 1], &m);
        self.explore = Some((eply + 1, eg));
        self.board_state.reset_selection();
        self.trigger_live();
        if self.show_threat {
            self.trigger_threat();
        }
        if self.ai_auto_explain {
            self.request_ai_explain(eply + 1);
        }
    }

    fn set_analysis_mode(&mut self, on: bool) {
        self.analysis_mode = on;
        self.live_enabled = on;
        self.show_best_arrow = on;
        if !on {
            self.show_threat = false;
            self.show_heatmap = false;
            self.show_hanging = false;
        }
        self.trigger_live();
    }

    fn load_game(&mut self, g: GameRecord) {
        if let Some(r) = self.review_runner.take() {
            r.cancel();
        }
        self.replay_playing = false;
        self.replay_next_at = None;
        self.replay_step_start = None;
        self.cancel_engine_move();
        self.premove_queue.clear();
        self.resign_armed = false;
        self.explore = None;
        self.explore_review = None;
        self.game = g;
        self.ply = 0;
        self.manual_outcome = None;
        self.prev_review = None;
        self.review_engine_label = None;
        self.reviewed_engines.clear();
        self.ai_move_notes.clear();
        self.ai_reply = None;
        self.replay_playing = false;
        self.replay_next_at = None;
        self.replay_step_start = None;
        self.review = GameReview::empty(self.game.len());
        self.review.recompute(&self.game, &self.book);
        self.board_state.reset_selection();
        self.board_state.clear_annotations();
        self.flipped = false;
        self.trigger_live();
        if self.show_threat {
            self.trigger_threat();
        }
    }

    fn trigger_live(&mut self) {
        self.live_lines.clear();
        self.live_depth = 0;
        self.live_nps = 0;
        if !self.live_enabled && self.explore.is_none() {
            self.live.stop();
            return;
        }
        let pos = self.active_pos().clone();
        let hist = self.active_history();
        let limits = Limits::infinite();
        let smart = self.play_vs_engine.is_some() && self.analysis_mode;
        let mpv = if smart {
            10
        } else if self.explore.is_some() {
            self.multipv.max(2)
        } else {
            self.multipv
        };
        self.live.analyze(&pos, hist, limits, mpv);
    }

    fn trigger_threat(&mut self) {
        let pos = self.active_pos().clone();
        let key = hash_position(&pos);
        if self.threat_cache.as_ref().map(|t| t.key == key).unwrap_or(false) {
            return;
        }
        self.threat_rx = Some(rukh::engine::jobs::spawn_threat(pos, key));
    }

    fn switch_engine(&mut self, choice: EngineChoice) {
        self.engine_choice = choice.clone();
        self.live_engine_name = choice.label();
        let threads = if self.hw.is_low_end() { 1 } else { (self.hw.logical_cores / 2).clamp(1, 4) };
        let hash_mb = if self.hw.is_low_end() { 32 } else { 128 };
        self.live = LiveWorker::spawn(choice, threads, hash_mb);
        self.trigger_live();
    }

    fn refresh_available_engines(&mut self) {
        let engines_dir = self.data_dir.join("engines");
        let local = stockfish_dl::find_local_engines(&engines_dir);
        let mut next = Vec::new();
        for p in &local {
            if p.file_stem()
                .map(|s| s.to_string_lossy().to_lowercase().contains("stockfish"))
                .unwrap_or(false)
            {
                next.push(EngineChoice::Uci(p.clone()));
            }
        }
        next.push(EngineChoice::Pro);
        next.push(EngineChoice::Lite);
        for p in local {
            let c = EngineChoice::Uci(p);
            if !next.contains(&c) {
                next.push(c);
            }
        }
        self.available_engines = next;
    }

    fn preferred_review_engine(&self) -> EngineChoice {
        self.available_engines
            .iter()
            .find(|c| {
                matches!(c, EngineChoice::Uci(p) if p
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_lowercase().contains("stockfish"))
                    .unwrap_or(false))
            })
            .cloned()
            .unwrap_or_else(|| self.engine_choice.clone())
    }

    fn start_review(&mut self) {
        let eng = self.preferred_review_engine();
        self.start_review_with(eng);
    }

    fn start_review_with(&mut self, eng: EngineChoice) {
        if self.game.is_empty() {
            self.status_msg = Some("Load or play a game first".into());
            return;
        }
        if let Some(r) = self.review_runner.take() {
            r.cancel();
        }
        self.replay_playing = false;
        self.replay_next_at = None;
        self.replay_step_start = None;
        let eng_lbl = eng.label();
        if let Some(prev_eng) = self.review_engine_label.clone() {
            if prev_eng != eng_lbl && self.review.positions.iter().any(|p| p.is_some()) {
                self.prev_review = Some((prev_eng, self.review.clone()));
            }
        }
        self.goto_ply(0);
        self.review = GameReview::empty(self.game.len());
        self.review.recompute(&self.game, &self.book);

        let mut tasks = Vec::with_capacity(self.game.len() + 1);
        for i in 0..=self.game.len() {
            tasks.push(ReviewTask {
                index: i,
                pos: self.game.positions[i].clone(),
                history: self.game.history_before(i),
            });
        }
        let depth = match eng {
            EngineChoice::Lite => self.review_depth.min(10),
            EngineChoice::Pro => self.review_depth.min(14),
            EngineChoice::Uci(_) => self.review_depth,
        };
        let limits = Limits::depth(depth).with_movetime(if self.hw.is_low_end() { 800 } else { 2000 });
        let hash_mb = if self.hw.is_low_end() { 16 } else { 64 };
        self.review_runner = Some(ReviewRunner::start(
            eng,
            self.review_workers,
            hash_mb,
            tasks,
            limits,
            2, // MultiPV 2 so we can measure sharpness / only-moves!
        ));
        self.review_status = Some(format!("Reviewing with {eng_lbl} on {} workers...", self.review_workers));
        self.review_engine_label = Some(eng_lbl.clone());
        if !self.reviewed_engines.contains(&eng_lbl) {
            self.reviewed_engines.push(eng_lbl);
        }
        self.right_tab = RightTab::Review;
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        let mut need_repaint = false;
        self.avatars.poll(ctx);

        // Live analysis events.
        while let Ok(ev) = self.live.rx.try_recv() {
            match ev {
                LiveEvent::EngineName(n) => self.live_engine_name = n,
                LiveEvent::Info { job, info } if job == self.live.current_job => {
                    self.live_depth = info.depth;
                    self.live_nps = info.nps;
                    let idx = info.multipv.saturating_sub(1);
                    if idx >= self.live_lines.len() {
                        self.live_lines.resize_with(idx + 1, || PvLine {
                            score: info.score,
                            depth: info.depth,
                            pv: vec![],
                        });
                    }
                    self.live_lines[idx] = PvLine {
                        score: info.score,
                        depth: info.depth,
                        pv: info.pv,
                    };
                    if info.depth >= 1 {
                        if let (Some((eply, eg)), Some(er)) = (&self.explore, &mut self.explore_review) {
                            if *eply < er.positions.len() {
                                er.positions[*eply] = Some(self.live_lines.clone());
                                er.recompute(eg, &self.book);
                            }
                        } else if self.play_vs_engine.is_some() && self.analysis_mode {
                            self.live_review_update();
                        }
                    }
                    need_repaint = true;
                }
                LiveEvent::Done { job, lines } if job == self.live.current_job => {
                    self.live_lines = lines;
                    if let (Some((eply, eg)), Some(er)) = (&self.explore, &mut self.explore_review) {
                        if *eply < er.positions.len() {
                            er.positions[*eply] = Some(self.live_lines.clone());
                            er.recompute(eg, &self.book);
                        }
                    } else if self.play_vs_engine.is_some() && self.analysis_mode {
                        self.live_review_update();
                    }
                    need_repaint = true;
                }
                LiveEvent::Error { msg, .. } => {
                    self.status_msg = Some(msg);
                    need_repaint = true;
                }
                _ => {}
            }
        }

        // Review runner events.
        let mut finished = false;
        let mut latest_ply: Option<usize> = None;
        if let Some(runner) = &mut self.review_runner {
            let mut updated = false;
            while let Ok(ev) = runner.rx.try_recv() {
                match ev {
                    ReviewEvent::Result { index, lines } => {
                        if index < self.review.positions.len() {
                            self.review.positions[index] = Some(lines);
                        }
                        runner.done += 1;
                        latest_ply = Some(index);
                        updated = true;
                    }
                    ReviewEvent::Error(e) => {
                        self.review_status = Some(format!("Review error: {e}"));
                    }
                    ReviewEvent::Finished => {
                        finished = true;
                    }
                }
            }
            if updated {
                self.review.recompute(&self.game, &self.book);
                need_repaint = true;
            }
            if finished {
                let secs = runner.started.elapsed().as_secs_f32();
                self.review_status = Some(format!("Review finished in {secs:.1}s"));
                self.review.recompute(&self.game, &self.book);
                need_repaint = true;
            }
        }
        if let Some(_idx) = latest_ply {
            if !finished {
                let mut seq = 0usize;
                while seq < self.review.positions.len() && self.review.positions[seq].is_some() {
                    seq += 1;
                }
                let target = seq.saturating_sub(1).min(self.game.len());
                if target > self.ply {
                    self.goto_ply(target);
                }
            }
        }
        if finished {
            self.review_runner = None;
            let eng_label = self
                .review_engine_label
                .clone()
                .unwrap_or_else(|| self.engine_choice.label());
            self.review_history.record(&self.game, &self.review, &eng_label);
            self.goto_ply(0);
            if self.ai_auto_explain && self.ply > 0 {
                self.request_ai_explain(self.ply);
            }
        }

        // Groq AI explanation response.
        if let Some(rx) = &self.ai_rx {
            if let Ok((p, res)) = rx.try_recv() {
                self.ai_rx = None;
                match res {
                    Ok(txt) if !txt.trim().is_empty() => {
                        self.ai_reply = Some(txt.clone());
                        if p > 0 {
                            self.ai_move_notes.insert(p, txt);
                        }
                    }
                    Ok(_) => {
                        self.ai_reply = Some("Rukh had no comment for this move.".into());
                    }
                    Err(e) => {
                        self.ai_reply = Some(format!("AI Error: {e}"));
                    }
                }
                need_repaint = true;
            }
        }

        // Full Engine vs Engine background simulation finished.
        if let Some(rx) = &self.eve_sim_rx {
            if let Ok(sim_game) = rx.try_recv() {
                self.eve_sim_rx = None;
                self.load_game(sim_game);
                self.goto_ply(0);
                self.status_msg = Some("Engine match simulated. Browse moves from start to end.".into());
                need_repaint = true;
            }
        }

        // Engine reply in Play vs Engine or Engine vs Engine mode.
        if let Some(rx) = &self.engine_move_rx {
            if let Ok((gen, mv_opt)) = rx.try_recv() {
                self.engine_move_rx = None;
                let now = ctx.input(|i| i.time);
                if gen == self.engine_move_gen {
                    if let Some(m) = mv_opt {
                        if self.explore.is_none()
                            && self.ply == self.game.len()
                            && self.game.positions.get(self.ply).is_some_and(|p| p.is_legal(&m))
                        {
                            self.commit_live_move(m.clone());
                            self.ply += 1;
                            if let Some(pos) = self.game.positions.get(self.ply) {
                                self.play_move_sound(pos, &m);
                                if pos.is_game_over() && (self.play_vs_engine.is_some() || self.engine_match.is_some()) {
                                    self.show_game_over = true;
                                }
                            }
                            self.trigger_live();
                            let not_over = self.game.positions.get(self.ply).is_some_and(|p| !p.is_game_over());
                            if !self.premove_queue.is_empty() && not_over {
                                let (pf, pt) = self.premove_queue.remove(0);
                                let legal = self
                                    .game
                                    .positions
                                    .get(self.ply)
                                    .map(|p| p.legal_moves())
                                    .unwrap_or_default();
                                let matches: Vec<Move> = legal
                                    .into_iter()
                                    .filter(|lm| {
                                        let (lf, lt) = move_squares(lm);
                                        (lf == pf && lt == pt) || (lm.from() == Some(pf) && lm.to() == pt)
                                    })
                                    .collect();
                                let chosen = matches
                                    .iter()
                                    .find(|lm| lm.promotion() == Some(shakmaty::Role::Queen))
                                    .or_else(|| matches.first())
                                    .cloned();
                                if let Some(pm) = chosen {
                                    self.play_user_move(pm);
                                } else {
                                    self.premove_queue.clear();
                                }
                            }
                        }
                    }
                    if let Some(em) = &mut self.engine_match {
                        em.next_move_at = Some(now + em.human_delay_s as f64);
                    }
                }
                need_repaint = true;
            }
        }

        // Engine vs Engine turn scheduler with human-like delay.
        if self.engine_move_rx.is_none() && self.explore.is_none() && self.ply == self.game.len() {
            if let Some(em) = &mut self.engine_match {
                let pos = self.game.positions[self.ply].clone();
                if !em.paused && !pos.is_game_over() {
                    let now = ctx.input(|i| i.time);
                    let due = em.next_move_at.unwrap_or(now);
                    if now >= due {
                        let (choice, depth, ms) = if pos.turn() == Color::White {
                            (em.white.clone(), em.white_depth, em.white_ms)
                        } else {
                            (em.black.clone(), em.black_depth, em.black_ms)
                        };
                        let hist = self.game.history_before(self.ply);
                        let gen = self.engine_move_gen;
                        let (tx, rx) = mpsc::channel();
                        std::thread::spawn(move || {
                            let stop = std::sync::atomic::AtomicBool::new(false);
                            let mv = match choice.create(1, 32) {
                                Ok(mut eng) => eng
                                    .analyze(&pos, &hist, &Limits::depth(depth).with_movetime(ms), 1, &stop, &mut |_| {})
                                    .ok()
                                    .and_then(|lines| lines.into_iter().next())
                                    .and_then(|l| l.pv.into_iter().next()),
                                Err(_) => None,
                            };
                            let _ = tx.send((gen, mv));
                        });
                        self.engine_move_rx = Some(rx);
                        need_repaint = true;
                    }
                }
            }
        }

        // Threat arrow.
        if let Some(rx) = &self.threat_rx {
            if let Ok(t) = rx.try_recv() {
                self.threat_cache = Some(t);
                self.threat_rx = None;
                need_repaint = true;
            }
        }

        // Opening book download.
        if let Some(rx) = &self.book_dl {
            if let Ok(res) = rx.try_recv() {
                if let Ok(book) = res {
                    self.book = book;
                    self.review.recompute(&self.game, &self.book);
                }
                self.book_dl = None;
                need_repaint = true;
            }
        }

        // Game import.
        if let Some(rx) = &self.import_rx {
            if let Ok(res) = rx.try_recv() {
                match res {
                    Ok(list) => {
                        if list.len() == 1 {
                            let g = list[0].game.clone();
                            let searched = self.import_user.trim().to_lowercase();
                            let flip_to_black = !searched.is_empty()
                                && g.headers
                                    .iter()
                                    .any(|(k, v)| k.eq_ignore_ascii_case("Black") && v.trim().to_lowercase() == searched);
                            self.play_vs_engine = None;
                            self.set_analysis_mode(false);
                            self.load_game(g);
                            self.flipped = flip_to_black;
                            self.screen = Screen::Workspace;
                            self.show_import = false;
                            self.import_results.clear();
                            self.start_review();
                        } else {
                            let cur_user = self.import_user.trim().to_string();
                            let prev_user = self.import_last_query.1.trim().to_string();
                            if !self.import_results.is_empty()
                                && !prev_user.is_empty()
                                && (!prev_user.eq_ignore_ascii_case(&cur_user) || self.import_last_query.0 != self.import_tab)
                            {
                                let prev = std::mem::take(&mut self.import_results);
                                self.import_history.push((self.import_last_query.0, self.import_last_query.1.clone(), prev));
                                if self.import_history.len() > 10 {
                                    self.import_history.remove(0);
                                }
                            }
                            self.import_last_query = (self.import_tab, cur_user);
                            self.import_no_more = list.len() < self.import_limit || self.import_limit >= 200;
                            self.import_results = list;
                        }
                        self.import_err = None;
                    }
                    Err(e) => {
                        self.import_err = Some(e.clone());
                        self.status_msg = Some(e);
                        if self.screen == Screen::Home && !self.show_import {
                            self.show_import = true;
                            self.import_tab = ImportTab::PgnOrUrl;
                        }
                    }
                }
                self.import_rx = None;
                need_repaint = true;
            }
        }

        // Feedback submission response.
        if let Some(rx) = &self.feedback_rx {
            if let Ok(res) = rx.try_recv() {
                self.feedback_rx = None;
                match res {
                    Ok(()) => {
                        self.feedback_text.clear();
                        self.feedback_status = Some("Thank you! Feedback sent.".into());
                    }
                    Err(e) => {
                        self.feedback_status = Some(format!("Failed to send: {e}"));
                    }
                }
                need_repaint = true;
            }
        }

        // Stockfish download.
        if let Some(rx) = &self.sf_dl_rx {
            if let Ok(res) = rx.try_recv() {
                match res {
                    Ok(path) => {
                        let choice = EngineChoice::Uci(path.clone());
                        self.refresh_available_engines();
                        if !self.available_engines.contains(&choice) {
                            self.available_engines.insert(0, choice.clone());
                        }
                        self.switch_engine(choice);
                        self.sf_dl_status = Some("Stockfish installed and activated.".into());
                    }
                    Err(e) => {
                        self.sf_dl_status = Some(format!("Download failed: {e}"));
                    }
                }
                self.sf_dl_rx = None;
                need_repaint = true;
            }
        }

        if self.replay_playing {
            let now = ctx.input(|i| i.time);
            if self.ply >= self.game.len() || self.explore.is_some() {
                self.replay_playing = false;
                self.replay_next_at = None;
                self.replay_step_start = None;
                self.maybe_trigger_engine_move();
            } else {
                let due = self.replay_next_at.unwrap_or(now);
                if now >= due {
                    self.goto_ply(self.ply + 1);
                    if self.ply < self.game.len() {
                        let fallback = if self.play_vs_engine.is_some() { 1.5 } else { 1.2 };
                        let raw_wait = self.game.time_spent(self.ply).unwrap_or(fallback).clamp(0.25, 30.0);
                        let wait = (raw_wait / self.replay_speed.max(0.25)) as f64;
                        self.replay_step_start = Some(now);
                        self.replay_next_at = Some(now + wait);
                    } else {
                        self.replay_playing = false;
                        self.replay_next_at = None;
                        self.replay_step_start = None;
                        self.maybe_trigger_engine_move();
                    }
                    need_repaint = true;
                }
            }
        }

        if need_repaint {
            ctx.request_repaint();
        }
        // Keep polling gently while background workers are active.
        if self.replay_playing
            || self.ai_rx.is_some()
            || self.eve_sim_rx.is_some()
            || self.engine_match.as_ref().map(|e| !e.paused).unwrap_or(false)
            || self.review_runner.is_some()
            || self.import_rx.is_some()
            || self.sf_dl_rx.is_some()
            || self.threat_rx.is_some()
            || self.engine_move_rx.is_some()
            || (self.live_enabled && self.live_depth < 18)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
    }

    fn jump_mistake(&mut self, forward: bool) {
        let n = self.game.len();
        if n == 0 {
            return;
        }
        if forward {
            for i in self.ply..n {
                if let Some(ev) = self.review.moves.get(i).and_then(|o| o.as_ref()) {
                    if ev.class.is_bad() || matches!(ev.class, MoveClass::Brilliant | MoveClass::Great) {
                        self.goto_ply(i + 1);
                        return;
                    }
                }
            }
        } else if self.ply > 1 {
            for i in (0..self.ply - 1).rev() {
                if let Some(ev) = self.review.moves.get(i).and_then(|o| o.as_ref()) {
                    if ev.class.is_bad() || matches!(ev.class, MoveClass::Brilliant | MoveClass::Great) {
                        self.goto_ply(i + 1);
                        return;
                    }
                }
            }
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let any_modal = self.show_import
            || self.show_history
            || self.show_settings
            || self.show_custom_pos
            || self.show_review_picker
            || self.show_game_over
            || self.show_arrow_confirm
            || self.show_resign_confirm.is_some();
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if any_modal {
                self.show_import = false;
                self.show_history = false;
                self.show_settings = false;
                self.show_custom_pos = false;
                self.show_review_picker = false;
                self.show_game_over = false;
                self.show_arrow_confirm = false;
                self.show_resign_confirm = None;
            } else {
                self.board_state.clear_annotations();
                self.board_state.reset_selection();
                self.premove_queue.clear();
                self.resign_armed = false;
            }
            return;
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        let scroll = ctx.input(|i| i.raw_scroll_delta.y);
        if !any_modal {
            if scroll > 0.0 {
                if let Some((ep, _)) = &mut self.explore {
                    if *ep > 0 {
                        *ep -= 1;
                        self.trigger_live();
                    }
                } else if self.ply > 0 {
                    self.goto_ply(self.ply - 1);
                }
            } else if scroll < 0.0 {
                if let Some((ep, eg)) = &mut self.explore {
                    if *ep + 1 < eg.len() {
                        *ep += 1;
                        self.trigger_live();
                    }
                } else if self.ply < self.game.len() {
                    self.goto_ply(self.ply + 1);
                }
            }
        }

        let (left, right, home, end, flip, space, rev, imp, threat, heat, mute) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
                i.key_pressed(Key::F),
                i.key_pressed(Key::Space),
                i.key_pressed(Key::R),
                i.key_pressed(Key::I),
                i.key_pressed(Key::T),
                i.key_pressed(Key::H),
                i.key_pressed(Key::M),
            )
        });

        if ctx.input(|i| i.key_pressed(Key::F8) || (i.modifiers.alt && i.key_pressed(Key::F5))) {
            let id = egui::Id::new("rukh_lite_toggled");
            let now_lite = ctx.data_mut(|d| {
                let cur = d.get_temp::<bool>(id).unwrap_or(false);
                let next = !cur;
                d.insert_temp(id, next);
                next
            });
            if now_lite {
                ctx.send_viewport_cmd(egui::ViewportCommand::Title("Rukh Lite - Quick Review".into()));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(540.0, 420.0)));
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Title("Rukh - Chess Analyzer".into()));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(1180.0, 760.0)));
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
            }
        }

        if left {
            let mut close_explore = false;
            if let Some((ep, _)) = &mut self.explore {
                if *ep > 0 {
                    *ep -= 1;
                    self.trigger_live();
                } else {
                    close_explore = true;
                }
            } else if self.ply > 0 {
                self.goto_ply(self.ply - 1);
            }
            if close_explore {
                self.explore = None;
            }
        } else if right {
            if let Some((ep, eg)) = &mut self.explore {
                if *ep + 1 < eg.len() {
                    *ep += 1;
                    self.trigger_live();
                }
            } else if self.ply < self.game.len() {
                self.goto_ply(self.ply + 1);
            }
        } else if home {
            if let Some((ep, _)) = &mut self.explore {
                *ep = 0;
                self.trigger_live();
            } else {
                self.goto_ply(0);
            }
        } else if end {
            if let Some((ep, eg)) = &mut self.explore {
                *ep = eg.len();
                self.trigger_live();
            } else {
                self.goto_ply(self.game.len());
            }
        } else if flip {
            self.flipped = !self.flipped;
        } else if space {
            self.live_enabled = !self.live_enabled;
            self.trigger_live();
        } else if rev {
            if let Some(r) = self.review_runner.take() {
                r.cancel();
                self.review_status = Some("Review cancelled".into());
            } else if self.play_vs_engine.is_none() || self.active_pos().is_game_over() {
                self.start_review();
            }
        } else if imp {
            self.show_import = !self.show_import;
        } else if threat {
            self.show_threat = !self.show_threat;
            if self.show_threat {
                self.trigger_threat();
            }
        } else if heat {
            self.show_heatmap = !self.show_heatmap;
        } else if mute {
            self.sound.enabled = !self.sound.enabled;
        }
    }
}

impl eframe::App for RukhApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_background(ctx);
        if self.screen == Screen::Home {
            self.draw_home_screen(ctx);
            if self.show_import {
                self.draw_import_modal(ctx);
            }
            if self.show_settings {
                self.draw_settings_modal(ctx);
            }
            if self.show_feedback {
                self.draw_feedback_modal(ctx);
            }
            if self.show_custom_pos {
                self.draw_custom_pos_modal(ctx);
            }
            if self.show_ev_e_modal {
                self.draw_eve_modal(ctx);
            }
            if self.show_internet_prompt {
                self.draw_internet_prompt_modal(ctx);
            }
            return;
        }
        if self.screen == Screen::ReviewHub {
            self.draw_review_hub_screen(ctx);
            if self.show_history {
                self.draw_history_modal(ctx);
            }
            if self.show_settings {
                self.draw_settings_modal(ctx);
            }
            if self.show_feedback {
                self.draw_feedback_modal(ctx);
            }
            if self.show_internet_prompt {
                self.draw_internet_prompt_modal(ctx);
            }
            return;
        }
        self.handle_keys(ctx);

        // Top toolbar.
        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::new()
                    .fill(PANEL_BG_DARK)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(52, 50, 46)))
                    .inner_margin(egui::Margin::symmetric(10, 7)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.spacing_mut().button_padding = Vec2::new(8.0, 4.0);
                ui.horizontal_wrapped(|ui| {
                    let home_btn = if let Some(tex) = &self.menu_icons.home {
                        egui::Button::image_and_text((tex.id(), Vec2::splat(15.0)), "Home")
                    } else {
                        egui::Button::new("Home")
                    };
                    if ui.add(home_btn).on_hover_text("Back to start menu").clicked() {
                        if let Some(r) = self.review_runner.take() {
                            r.cancel();
                        }
                        self.cancel_engine_move();
                        self.replay_playing = false;
                        self.replay_next_at = None;
                        self.replay_step_start = None;
                        self.premove_queue.clear();
                        self.resign_armed = false;
                        self.play_vs_engine = None;
                        self.engine_match = None;
                        self.screen = Screen::Home;
                    }
                    let back_btn = if let Some(tex) = &self.menu_icons.back {
                        egui::Button::image_and_text((tex.id(), Vec2::splat(15.0)), "Back")
                    } else {
                        egui::Button::new("<- Back")
                    };
                    if ui.add(back_btn).on_hover_text("Go back").clicked() {
                        if self.show_import
                            || self.show_history
                            || self.show_settings
                            || self.show_custom_pos
                            || self.show_review_picker
                            || self.show_game_over
                            || self.show_arrow_confirm
                            || self.show_resign_confirm.is_some()
                        {
                            self.show_import = false;
                            self.show_history = false;
                            self.show_settings = false;
                            self.show_custom_pos = false;
                            self.show_review_picker = false;
                            self.show_game_over = false;
                            self.show_arrow_confirm = false;
                            self.show_resign_confirm = None;
                        } else if self.explore.is_some() {
                            self.explore = None;
                            self.explore_review = None;
                            self.board_state.reset_selection();
                            self.trigger_live();
                        } else {
                            let was_review = self.play_vs_engine.is_none()
                                && self.engine_match.is_none()
                                && !self.analysis_mode
                                && !self.game.is_empty();
                            if let Some(r) = self.review_runner.take() {
                                r.cancel();
                            }
                            self.cancel_engine_move();
                            self.replay_playing = false;
                            self.replay_next_at = None;
                            self.replay_step_start = None;
                            self.premove_queue.clear();
                            self.resign_armed = false;
                            self.play_vs_engine = None;
                            self.engine_match = None;
                            if was_review {
                                self.screen = Screen::ReviewHub;
                            } else {
                                self.screen = Screen::Home;
                            }
                        }
                    }
                    if let Some(tex) = &self.app_icon_tex {
                        ui.image((tex.id(), Vec2::splat(22.0)));
                    }
                    ui.label(RichText::new("RUKH").strong().size(17.0).color(ACCENT));
                    ui.separator();
                    if {
                        let btn = if let Some(tex) = &self.menu_icons.review {
                            egui::Button::image_and_text(
                                (tex.id(), Vec2::splat(16.0)),
                                RichText::new("Import Game").strong().size(14.0).color(Color32::WHITE),
                            )
                        } else {
                            egui::Button::new(RichText::new("  Import Game  ").strong().size(14.0).color(Color32::WHITE))
                        };
                        ui.add(btn.fill(Color32::from_rgb(56, 110, 175)).min_size(Vec2::new(118.0, 28.0)))
                            .clicked()
                    } {
                        self.show_import = true;
                    }
                    if {
                        let lbl = RichText::new(format!("History ({})", self.review_history.entries.len()))
                            .size(13.5)
                            .color(Color32::WHITE);
                        let btn = if let Some(tex) = &self.menu_icons.history {
                            egui::Button::image_and_text((tex.id(), Vec2::splat(15.0)), lbl)
                        } else {
                            egui::Button::new(lbl)
                        };
                        ui.add(btn.min_size(Vec2::new(96.0, 28.0))).clicked()
                    } {
                        self.show_history = true;
                    }
                    if self.game.source == rukh::game::GameSource::Free {
                        let nb_btn = if let Some(tex) = &self.menu_icons.custom_pos {
                            egui::Button::image_and_text((tex.id(), Vec2::splat(15.0)), "New Board")
                        } else {
                            egui::Button::new("New Board")
                        };
                        if ui.add(nb_btn).clicked() {
                            self.load_game(GameRecord::default());
                        }
                    }
                    let flip_btn = if let Some(tex) = &self.menu_icons.flip {
                        egui::Button::image_and_text((tex.id(), Vec2::splat(15.0)), "Flip [F]")
                    } else {
                        egui::Button::new("Flip [F]")
                    };
                    if ui.add(flip_btn).clicked() {
                        self.flipped = !self.flipped;
                    }
                    ui.separator();

                    let can_review = self.play_vs_engine.is_none() || self.active_pos().is_game_over();
                    let reviewing = self.review_runner.is_some();
                    if reviewing {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("  Cancel Review  ").strong().size(14.0).color(Color32::WHITE))
                                    .fill(Color32::from_rgb(185, 65, 60))
                                    .min_size(Vec2::new(120.0, 28.0)),
                            )
                            .clicked()
                        {
                            if let Some(r) = self.review_runner.take() {
                                r.cancel();
                            }
                            self.review_status = Some("Review cancelled".into());
                        }
                    } else if can_review {
                        let has_review = self.review_engine_label.is_some()
                            || self.review.positions.iter().any(|p| p.is_some());
                        let (btn_text, btn_fill) = if has_review {
                            ("  Review with other engine  ", Color32::from_rgb(66, 120, 178))
                        } else {
                            ("  Review Game  ", ACCENT)
                        };
                        if ui
                            .add(
                                egui::Button::new(RichText::new(btn_text).strong().size(14.0).color(Color32::WHITE))
                                    .fill(btn_fill)
                                    .min_size(Vec2::new(120.0, 28.0)),
                            )
                            .clicked()
                        {
                            self.show_review_picker = true;
                        }
                    }

                    let in_game_or_review = self.play_vs_engine.is_some()
                        || self.review_runner.is_some()
                        || self.review_engine_label.is_some();
                    if !in_game_or_review {
                    ui.separator();
                    let mut am = self.analysis_mode;
                    let pulse = if !am && !self.game.is_empty() {
                        let t = (ctx.input(|i| i.time) * 2.5).sin() * 0.5 + 0.5;
                        ctx.request_repaint_after(std::time::Duration::from_millis(90));
                        Color32::from_rgba_unmultiplied(129, 182, 76, (70.0 + 90.0 * t) as u8)
                    } else if am {
                        ACCENT
                    } else {
                        Color32::from_gray(85)
                    };
                    let mut ana_btn = egui::Button::new(RichText::new(" Analysis ").strong().size(14.0).color(Color32::WHITE))
                        .fill(if am { ACCENT } else { PANEL_BG })
                        .stroke(Stroke::new(1.5_f32, pulse))
                        .min_size(Vec2::new(100.0, 28.0));
                    if let Some(tex) = &self.menu_icons.analyze {
                        ana_btn = egui::Button::image_and_text(
                            (tex.id(), Vec2::splat(18.0)),
                            RichText::new("Analysis").strong().size(14.0).color(Color32::WHITE),
                        )
                        .fill(if am { ACCENT } else { PANEL_BG })
                        .stroke(Stroke::new(1.5_f32, pulse))
                        .min_size(Vec2::new(108.0, 28.0));
                    }
                    if ui
                        .add(ana_btn)
                        .on_hover_text("Toggle Analysis mode (Live Engine, Best Arrow, Threat, Heatmap)")
                        .clicked()
                    {
                        am = !am;
                        self.set_analysis_mode(am);
                    }
                    }
                    if self.analysis_mode {
                        ui.checkbox(&mut self.live_enabled, "Live Engine").changed().then(|| self.trigger_live());
                        let mut arrow_toggle = self.show_best_arrow;
                        if ui.checkbox(&mut arrow_toggle, "Best Arrow").changed() {
                            if arrow_toggle && self.play_vs_engine.is_some() && !self.active_pos().is_game_over() {
                                self.show_arrow_confirm = true;
                            } else {
                                self.show_best_arrow = arrow_toggle;
                            }
                        }
                        if ui.checkbox(&mut self.show_threat, "Threat").changed() && self.show_threat {
                            self.trigger_threat();
                        }
                        ui.checkbox(&mut self.show_heatmap, "Control Heatmap");
                        ui.checkbox(&mut self.show_hanging, "Hanging Pieces");
                    }
                    if let Some(em) = &mut self.engine_match {
                        ui.separator();
                        let lbl = if em.paused { "Resume Match" } else { "Pause Match" };
                        if ui.button(lbl).clicked() {
                            em.paused = !em.paused;
                        }
                    }
                    if self.play_vs_engine.is_some() && !self.active_pos().is_game_over() && self.manual_outcome.is_none() {
                        ui.separator();
                        let armed = self.resign_armed;
                        let res_label = if armed {
                            RichText::new("Confirm Resign?").strong().color(Color32::WHITE)
                        } else {
                            RichText::new("Resign").color(Color32::from_rgb(235, 115, 115))
                        };
                        let res_btn = if let Some(tex) = &self.menu_icons.resign {
                            egui::Button::image_and_text((tex.id(), Vec2::splat(15.0)), res_label)
                        } else {
                            egui::Button::new(res_label)
                        };
                        let res_btn = if armed {
                            res_btn.fill(Color32::from_rgb(185, 55, 55))
                        } else {
                            res_btn
                        };
                        if ui.add(res_btn).clicked() {
                            if armed {
                                self.resign_armed = false;
                                self.cancel_engine_move();
                                self.premove_queue.clear();
                                self.manual_outcome = Some(("You Resigned", Color32::from_rgb(220, 85, 85), "Resignation"));
                                self.show_game_over = true;
                            } else {
                                self.resign_armed = true;
                            }
                        }
                        let draw_btn = if let Some(tex) = &self.menu_icons.draw {
                            egui::Button::image_and_text((tex.id(), Vec2::splat(15.0)), "Offer Draw")
                        } else {
                            egui::Button::new("Offer Draw")
                        };
                        if ui.add(draw_btn).clicked() {
                            self.show_resign_confirm = Some(false);
                        }
                    }
                    ui.checkbox(&mut self.sound.enabled, "Sound");

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let set_btn = if let Some(tex) = &self.menu_icons.settings {
                            egui::Button::image_and_text((tex.id(), Vec2::splat(15.0)), "Settings")
                        } else {
                            egui::Button::new("Settings")
                        };
                        if ui.add(set_btn).clicked() {
                            self.show_settings = !self.show_settings;
                        }
                        if !self.game.is_empty() && ui.button("Export PGN").on_hover_text("Copy PGN & save to exports/").clicked() {
                            let pgn = self.game.to_pgn();
                            ctx.copy_text(pgn.clone());
                            let _ = std::fs::create_dir_all("exports");
                            let ts = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs())
                                .unwrap_or(0);
                            let path = format!("exports/rukh_game_{ts}.pgn");
                            if std::fs::write(&path, pgn).is_ok() {
                                self.status_msg = Some(format!("PGN copied & saved to {path}"));
                            } else {
                                self.status_msg = Some("PGN copied to clipboard".into());
                            }
                        }
                        ui.label(RichText::new(&self.live_engine_name).small().color(TEXT_DIM));
                    });
                });
            });

        // Bottom status strip removed for a cleaner, taller board view.

        // Right panel: moves, review, live engine lines, eval graph.
        egui::SidePanel::right("side_panel")
            .default_width(400.0)
            .min_width(310.0)
            .frame(
                egui::Frame::new()
                    .fill(PANEL_BG)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(52, 50, 46)))
                    .inner_margin(12.0),
            )
            .show(ctx, |ui| {
                self.draw_side_panel(ui);
            });

        // Center: eval bar + board + player headers + transport.
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::from_rgb(22, 21, 19)).inner_margin(14.0))
            .show(ctx, |ui| {
                self.draw_board_area(ui);
            });

        if self.show_import {
            self.draw_import_modal(ctx);
        }
        if self.show_history {
            self.draw_history_modal(ctx);
        }
        if self.show_settings {
            self.draw_settings_modal(ctx);
        }
        if self.show_feedback {
            self.draw_feedback_modal(ctx);
        }
        if self.show_custom_pos {
            self.draw_custom_pos_modal(ctx);
        }
        if self.show_arrow_confirm {
            self.draw_arrow_confirm_modal(ctx);
        }
        if let Some((done, total, eng_name)) = self
            .review_runner
            .as_ref()
            .map(|r| (r.done, r.total.max(1), self.engine_choice.label()))
        {
            let mut cancel_now = false;
            let frac = (done as f32 / total as f32).clamp(0.0, 1.0);
            let pct = (frac * 100.0) as u32;
            egui::Area::new(egui::Id::new("review_popup_overlay"))
                .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 64.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(24, 24, 22, 242))
                        .stroke(egui::Stroke::new(1.5_f32, ACCENT))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(16, 12))
                        .show(ui, |ui| {
                            ui.set_min_width(340.0);
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new(format!("Reviewing with {eng_name}..."))
                                        .strong()
                                        .size(14.5)
                                        .color(Color32::WHITE),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("Stop").clicked() {
                                        cancel_now = true;
                                    }
                                    ui.label(
                                        RichText::new(format!("{pct}%"))
                                            .strong()
                                            .size(13.5)
                                            .color(ACCENT),
                                    );
                                });
                            });
                            ui.add_space(6.0);
                            ui.add(
                                egui::ProgressBar::new(frac)
                                    .desired_width(340.0)
                                    .fill(ACCENT)
                                    .animate(true)
                                    .text(format!("Position {done} / {total}")),
                            );
                        });
                });
            if cancel_now {
                if let Some(r) = self.review_runner.take() {
                    r.cancel();
                }
                self.review_status = Some("Review cancelled".into());
            }
        }
        if self.show_game_over {
            self.draw_game_over_modal(ctx);
        }
        if self.show_review_picker {
            self.draw_review_picker_modal(ctx);
        }
        if self.show_resign_confirm.is_some() {
            self.draw_resign_confirm_modal(ctx);
        }
    }
}

impl RukhApp {
    fn draw_home_screen(&mut self, ctx: &egui::Context) {
        if self.import_rx.is_some() {
            egui::Area::new(egui::Id::new("home_import_busy"))
                .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 14.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(24, 24, 22, 240))
                        .stroke(egui::Stroke::new(1.0_f32, ACCENT))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(14, 7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(RichText::new("Importing game...").strong().color(Color32::WHITE));
                            });
                        });
                });
        }
        let modal_open = self.show_import
            || self.show_settings
            || self.show_custom_pos
            || self.show_ev_e_modal
            || self.show_internet_prompt;

        let accents: [Color32; 5] = [
            ACCENT,
            Color32::from_rgb(92, 168, 120),
            Color32::from_rgb(66, 130, 205),
            Color32::from_rgb(148, 106, 196),
            Color32::from_rgb(205, 125, 52),
        ];
        let titles: [&str; 5] = [
            "Play vs Engine",
            "Analyze Board",
            "Review Game",
            "Custom Position",
            "Engine vs Engine",
        ];
        let subtitles: [&str; 5] = [
            "Challenge built-in or UCI engines",
            "Live lines, threat arrows & heatmap",
            "Import Lichess, Chess.com or PGN",
            "Paste or build any FEN setup",
            "Pit two engines at human pace",
        ];

        let mut card_rects = [egui::Rect::NOTHING; 5];

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::from_rgb(22, 21, 19)).inner_margin(24.0))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(18.0);
                    if let Some(tex) = &self.app_icon_tex {
                        ui.image((tex.id(), Vec2::splat(68.0)));
                        ui.add_space(6.0);
                    }
                    ui.label(RichText::new("RUKH").strong().size(42.0).color(ACCENT));
                    ui.label(
                        RichText::new("Fast Offline Chess Analyzer & Tools")
                            .size(15.0)
                            .color(TEXT_DIM),
                    );
                    ui.add_space(26.0);

                    let grid_w = (ui.available_width() - 32.0).max(500.0);
                    let gap = 14.0_f32;
                    let card_w = (grid_w - gap) * 0.5;
                    let avail_h = (ui.available_height() - 68.0).max(240.0);
                    let card_h = ((avail_h - gap * 2.0) / 3.0).clamp(76.0, 140.0);

                    let icons: [Option<egui::TextureId>; 5] = [
                        self.menu_icons.play_engine.as_ref().map(|t| t.id()),
                        self.menu_icons.analyze.as_ref().map(|t| t.id()),
                        self.menu_icons.review.as_ref().map(|t| t.id()),
                        self.menu_icons.custom_pos.as_ref().map(|t| t.id()),
                        self.menu_icons.engine_match.as_ref().map(|t| t.id()),
                    ];

                    ui.allocate_ui(Vec2::new(grid_w, card_h * 3.0 + gap * 2.0), |ui| {
                        // Row 1: Play vs Engine (0), Analyze Board (1)
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            card_rects[0] = draw_home_trigger_card(
                                ui,
                                ctx,
                                0,
                                Vec2::new(card_w, card_h),
                                titles[0],
                                subtitles[0],
                                icons[0],
                                accents[0],
                                self.home_active_card == Some(0),
                            );
                            card_rects[1] = draw_home_trigger_card(
                                ui,
                                ctx,
                                1,
                                Vec2::new(card_w, card_h),
                                titles[1],
                                subtitles[1],
                                icons[1],
                                accents[1],
                                self.home_active_card == Some(1),
                            );
                        });
                        ui.add_space(gap);
                        // Row 2: Review Game (2), Custom Position (3)
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            card_rects[2] = draw_home_trigger_card(
                                ui,
                                ctx,
                                2,
                                Vec2::new(card_w, card_h),
                                titles[2],
                                subtitles[2],
                                icons[2],
                                accents[2],
                                self.home_active_card == Some(2),
                            );
                            card_rects[3] = draw_home_trigger_card(
                                ui,
                                ctx,
                                3,
                                Vec2::new(card_w, card_h),
                                titles[3],
                                subtitles[3],
                                icons[3],
                                accents[3],
                                self.home_active_card == Some(3),
                            );
                        });
                        ui.add_space(gap);
                        // Row 3: Engine vs Engine (4) centered
                        ui.horizontal(|ui| {
                            let pad = (grid_w - card_w) * 0.5;
                            ui.add_space(pad);
                            card_rects[4] = draw_home_trigger_card(
                                ui,
                                ctx,
                                4,
                                Vec2::new(card_w, card_h),
                                titles[4],
                                subtitles[4],
                                icons[4],
                                accents[4],
                                self.home_active_card == Some(4),
                            );
                        });
                    });

                    ui.add_space(20.0);
                    ui.horizontal(|ui| {
                        if ui.button("Settings & Engines").clicked() {
                            self.show_settings = true;
                        }
                        ui.label(RichText::new(self.hw.summary()).small().color(TEXT_DIM));
                    });
                });
            });

        // Hover & auto-close state machine.
        if modal_open {
            self.home_active_card = None;
        } else {
            let pointer_pos = ctx.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()));
            let pointer_down = ctx.input(|i| i.pointer.any_down());
            let inner_lock = self.home_active_card.is_some()
                && (ctx.memory(|m| m.any_popup_open())
                    || pointer_down
                    || ctx.wants_keyboard_input());

            if !inner_lock {
                if let Some(pos) = pointer_pos {
                    // If pointer is inside the currently active popup (or bridge between card and popup), keep it open first
                    // so floating overlays on top of lower cards never lose focus to cards underneath!
                    let stay_in_current = self.home_active_card.and_then(|cur| {
                        let c_rect = card_rects[cur].expand(3.0);
                        if c_rect.contains(pos) {
                            return Some(cur);
                        }
                        if let Some(p_rect) = self.home_popup_rects[cur] {
                            let bridge = c_rect.union(p_rect).expand(6.0);
                            let in_popup = p_rect.expand(6.0).contains(pos);
                            let in_gap = pos.x >= c_rect.left() - 6.0
                                && pos.x <= c_rect.right() + 6.0
                                && ((pos.y >= c_rect.bottom() - 2.0 && pos.y <= p_rect.top() + 4.0)
                                    || (pos.y <= c_rect.top() + 2.0 && pos.y >= p_rect.bottom() - 4.0));
                            if in_popup || (in_gap && bridge.contains(pos)) {
                                return Some(cur);
                            }
                        }
                        None
                    });

                    if let Some(cur) = stay_in_current {
                        self.home_active_card = Some(cur);
                    } else {
                        let hovered = (0..5).find(|&i| card_rects[i].expand(2.0).contains(pos));
                        if hovered == Some(2) && ctx.input(|i| i.pointer.primary_clicked()) {
                            self.home_active_card = None;
                            self.play_vs_engine = None;
                            self.engine_match = None;
                            self.screen = Screen::ReviewHub;
                        } else {
                            self.home_active_card = hovered;
                        }
                    }
                } else {
                    self.home_active_card = None;
                }
            }
        }

        // Render floating fluid dropdown popups ABOVE everything else (Order::Foreground).
        let screen_rect = ctx.screen_rect();
        for idx in 0..5 {
            let is_open = self.home_active_card == Some(idx) && !modal_open;
            let raw_t = ctx.animate_bool_with_time(egui::Id::new(("home_float_pop", idx)), is_open, 0.20);
            if raw_t <= 0.004 {
                self.home_popup_rects[idx] = None;
                continue;
            }
            if raw_t < 0.996 {
                ctx.request_repaint();
            }

            // Crisp spring-like cubic ease-out when opening, silky smooth-step when auto-closing.
            let ease = if is_open {
                1.0 - (1.0 - raw_t).powi(3)
            } else {
                raw_t * raw_t * (3.0 - 2.0 * raw_t)
            };

            let c_rect = card_rects[idx];
            let accent = accents[idx];
            let pop_w = c_rect.width();
            // Open upward if too close to bottom of window (e.g. Engine vs Engine card on smaller screens).
            let est_h = match idx {
                0 => 178.0,
                4 => 255.0,
                3 => 150.0,
                _ => 128.0,
            };
            let open_above = c_rect.bottom() + est_h + 16.0 > screen_rect.bottom()
                && c_rect.top() - est_h - 12.0 > screen_rect.top();
            let slide = (1.0 - ease) * if open_above { 14.0 } else { -14.0 };
            let anchor_pos = if open_above {
                let prev_h = self.home_popup_rects[idx].map(|r| r.height()).unwrap_or(est_h);
                Pos2::new(c_rect.left(), c_rect.top() - prev_h - 8.0 + slide)
            } else {
                Pos2::new(c_rect.left(), c_rect.bottom() + 8.0 + slide)
            };

            let area_resp = egui::Area::new(egui::Id::new(("home_popup_area", idx)))
                .order(egui::Order::Foreground)
                .fixed_pos(anchor_pos)
                .interactable(is_open)
                .show(ctx, |ui| {
                    ui.multiply_opacity(ease.clamp(0.0, 1.0));
                    let shadow_alpha = (165.0 * ease).round() as u8;
                    egui::Frame::new()
                        .fill(Color32::from_rgb(31, 30, 28))
                        .stroke(Stroke::new(1.5_f32, accent.gamma_multiply(0.85)))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(16.0)
                        .shadow(egui::Shadow {
                            offset: [0, 12],
                            blur: 28,
                            spread: 2,
                            color: Color32::from_black_alpha(shadow_alpha),
                        })
                        .show(ui, |ui| {
                            ui.set_width((pop_w - 32.0).max(200.0));
                            self.draw_home_popup_body(ui, ctx, idx, accent);
                        });
                });

            self.home_popup_rects[idx] = Some(area_resp.response.rect);
        }
    }

    fn draw_home_popup_body(&mut self, ui: &mut Ui, ctx: &egui::Context, idx: usize, accent: Color32) {
        match idx {
            0 => {
                ui.label(
                    RichText::new("Choose engine strength and color to start playing immediately.")
                        .small()
                        .color(TEXT_DIM),
                );
                ui.add_space(8.0);
                let mut picked = self.engine_choice.clone();
                egui::ComboBox::from_id_salt("home_engine_box")
                    .width(230.0)
                    .selected_text(picked.label())
                    .show_ui(ui, |ui| {
                        for c in &self.available_engines {
                            ui.selectable_value(&mut picked, c.clone(), c.label());
                        }
                    });
                if picked != self.engine_choice {
                    self.switch_engine(picked);
                }
                ui.add(egui::Slider::new(&mut self.play_engine_depth, 2..=18).text("Depth"));
                const FORCED_OPENINGS: &[(&str, &str, Option<Color>)] = &[
                    ("None (Normal Start)", "", None),
                    ("King's Gambit (White)", "e2e4 e7e5 f2f4", Some(Color::White)),
                    ("Italian Game (White, Black)", "e2e4 e7e5 g1f3 b8c6 f1c4", None),
                    ("Evans Gambit (White)", "e2e4 e7e5 g1f3 b8c6 f1c4 f8c5 b2b4", Some(Color::White)),
                    ("Ruy Lopez (White, Black)", "e2e4 e7e5 g1f3 b8c6 f1b5", None),
                    ("Scotch Game (White)", "e2e4 e7e5 g1f3 b8c6 d2d4", Some(Color::White)),
                    ("Vienna Game (White)", "e2e4 e7e5 b1c3", Some(Color::White)),
                    ("Petrov Defense (Black)", "e2e4 e7e5 g1f3 g8f6", Some(Color::Black)),
                    ("Sicilian Defense (Black)", "e2e4 c7c5", Some(Color::Black)),
                    ("French Defense (Black)", "e2e4 e7e6", Some(Color::Black)),
                    ("Caro-Kann Defense (Black)", "e2e4 c7c6", Some(Color::Black)),
                    ("Scandinavian Defense (Black)", "e2e4 d7d5", Some(Color::Black)),
                    ("Queen's Gambit (White, Black)", "d2d4 d7d5 c2c4", None),
                    ("Slav Defense (Black)", "d2d4 d7d5 c2c4 c7c6", Some(Color::Black)),
                    ("London System (White)", "d2d4 d7d5 c1f4", Some(Color::White)),
                    ("King's Indian Defense (Black)", "d2d4 g8f6 c2c4 g7g6", Some(Color::Black)),
                    ("Grunfeld Defense (Black)", "d2d4 g8f6 c2c4 g7g6 b1c3 d7d5", Some(Color::Black)),
                    ("Nimzo-Indian Defense (Black)", "d2d4 g8f6 c2c4 e7e6 b1c3 f8b4", Some(Color::Black)),
                    ("Benoni Defense (Black)", "d2d4 g8f6 c2c4 c7c5 d4d5", Some(Color::Black)),
                    ("English Opening (White)", "c2c4", Some(Color::White)),
                ];
                let op_id = egui::Id::new("forced_opening_idx");
                let mut op_idx = ctx.data_mut(|d| d.get_temp::<usize>(op_id).unwrap_or(0));
                egui::ComboBox::from_id_salt("forced_opening_box")
                    .width(230.0)
                    .selected_text(FORCED_OPENINGS.get(op_idx).map(|x| x.0).unwrap_or("None"))
                    .show_ui(ui, |ui| {
                        for (i, (name, _, _)) in FORCED_OPENINGS.iter().enumerate() {
                            ui.selectable_value(&mut op_idx, i, *name);
                        }
                    });
                ctx.data_mut(|d| d.insert_temp(op_id, op_idx));
                let forced_color = FORCED_OPENINGS.get(op_idx).and_then(|x| x.2);
                let allow_white = forced_color != Some(Color::White);
                let allow_black = forced_color != Some(Color::Black);
                let build_opening_game = || -> GameRecord {
                    let mut g = GameRecord::default();
                    let ucis = FORCED_OPENINGS.get(op_idx).map(|x| x.1).unwrap_or("");
                    for uci_s in ucis.split_whitespace() {
                        if let Ok(uci) = uci_s.parse::<shakmaty::uci::UciMove>() {
                            if let Some(last) = g.positions.last() {
                                if let Ok(mv) = uci.to_move(last) {
                                    g.push_move(mv);
                                }
                            }
                        }
                    }
                    g
                };
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            allow_white,
                            egui::Button::new(
                                RichText::new("Train as White").strong().color(Color32::BLACK),
                            )
                            .fill(Color32::from_rgb(238, 238, 232))
                            .min_size(Vec2::new(124.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.home_active_card = None;
                        self.play_vs_engine = Some(Color::White);
                        self.engine_match = None;
                        self.set_analysis_mode(false);
                        self.show_game_over = false;
                        let g = build_opening_game();
                        let has_opening = g.len() > 0;
                        self.load_game(g);
                        if has_opening {
                            self.goto_ply(0);
                            self.replay_playing = true;
                            self.replay_speed = 1.0;
                            self.replay_next_at = Some(ctx.input(|i| i.time) + 1.5);
                        }
                        self.screen = Screen::Workspace;
                    }
                    if ui
                        .add_enabled(
                            allow_black,
                            egui::Button::new(
                                RichText::new("Train as Black").strong().color(Color32::WHITE),
                            )
                            .fill(Color32::from_rgb(56, 56, 52))
                            .min_size(Vec2::new(124.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.home_active_card = None;
                        self.play_vs_engine = Some(Color::Black);
                        self.engine_match = None;
                        self.set_analysis_mode(false);
                        self.show_game_over = false;
                        let g = build_opening_game();
                        let has_opening = g.len() > 0;
                        self.load_game(g);
                        self.flipped = true;
                        if has_opening {
                            self.goto_ply(0);
                            self.replay_playing = true;
                            self.replay_speed = 1.0;
                            self.replay_next_at = Some(ctx.input(|i| i.time) + 1.5);
                        } else {
                            self.maybe_trigger_engine_move();
                        }
                        self.screen = Screen::Workspace;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Smart Analysis").strong().color(Color32::WHITE),
                            )
                            .fill(ACCENT)
                            .min_size(Vec2::new(130.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.home_active_card = None;
                        // The engine plays the forced opening side; the user trains the opposite color.
                        let user_color = match forced_color {
                            Some(Color::White) => Color::Black,
                            Some(Color::Black) => Color::White,
                            None => Color::White,
                        };
                        self.play_vs_engine = Some(user_color);
                        self.engine_match = None;
                        self.set_analysis_mode(true);
                        self.show_game_over = false;
                        let g = build_opening_game();
                        let has_opening = g.len() > 0;
                        self.load_game(g);
                        self.flipped = user_color == Color::Black;
                        if has_opening {
                            self.goto_ply(0);
                            self.replay_playing = true;
                            self.replay_speed = 1.0;
                            self.replay_next_at = Some(ctx.input(|i| i.time) + 1.5);
                        } else {
                            self.maybe_trigger_engine_move();
                        }
                        self.review_engine_label = Some(self.engine_choice.label());
                        self.screen = Screen::Workspace;
                    }
                });
            }
            1 => {
                ui.label(
                    RichText::new(
                        "Explore variations freely with live MultiPV lines, opponent threat arrows, and square-control heatmap.",
                    )
                    .small()
                    .color(TEXT_DIM),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.show_heatmap, "Heatmap");
                    ui.checkbox(&mut self.show_hanging, "Hanging Pieces");
                });
                ui.add_space(8.0);
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Open Analysis Board")
                                .strong()
                                .size(14.5)
                                .color(Color32::WHITE),
                        )
                        .fill(accent)
                        .min_size(Vec2::new(ui.available_width(), 34.0)),
                    )
                    .clicked()
                {
                    let keep_heat = self.show_heatmap;
                    let keep_hang = self.show_hanging;
                    self.home_active_card = None;
                    self.play_vs_engine = None;
                    self.engine_match = None;
                    self.set_analysis_mode(true);
                    self.show_heatmap = keep_heat;
                    self.show_hanging = keep_hang;
                    self.load_game(GameRecord::default());
                    self.screen = Screen::Workspace;
                }
            }
            2 => {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("  Open Review Hub  ")
                                .strong()
                                .size(14.5)
                                .color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(43, 90, 145))
                        .stroke(egui::Stroke::new(1.2_f32, Color32::from_rgb(78, 134, 198)))
                        .corner_radius(CornerRadius::same(12))
                        .min_size(Vec2::new(ui.available_width(), 36.0)),
                    )
                    .clicked()
                {
                    self.home_active_card = None;
                    self.play_vs_engine = None;
                    self.engine_match = None;
                    self.screen = Screen::ReviewHub;
                }
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Search games by player on Lichess or Chess.com, or paste any game URL / PGN for full review.",
                    )
                    .small()
                    .color(TEXT_DIM),
                );
                ui.add_space(6.0);
                // Platform switcher directly inside Review Game menu.
                let mut cur_li = self.import_tab == ImportTab::Lichess;
                ui.horizontal(|ui| {
                    if ui.selectable_label(!cur_li, "Chess.com").clicked() {
                        self.import_tab = ImportTab::ChessCom;
                        cur_li = false;
                    }
                    if ui.selectable_label(cur_li, "Lichess").clicked() {
                        self.import_tab = ImportTab::Lichess;
                        cur_li = true;
                    }
                });
                ui.add_space(4.0);
                let mut quick_fetch: Option<(bool, String)> = None;
                ui.horizontal(|ui| {
                    let hint = if cur_li { "Lichess username..." } else { "Chess.com username..." };
                    let u_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.import_user)
                            .hint_text(hint)
                            .desired_width((ui.available_width() - 78.0).max(120.0)),
                    );
                    let u_enter = u_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let can_fetch = !self.import_user.trim().is_empty() && self.import_rx.is_none();
                    if ui.add_enabled(can_fetch, egui::Button::new("Fetch")).clicked() || (u_enter && can_fetch) {
                        quick_fetch = Some((cur_li, self.import_user.trim().to_string()));
                    }
                });
                let recents = if cur_li {
                    self.recent_users.lichess.clone()
                } else {
                    self.recent_users.chesscom.clone()
                };
                if !recents.is_empty() {
                    ui.add_space(3.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Recent:").small().color(TEXT_DIM));
                        for name in recents.iter().take(4) {
                            let btn = if let Some(tex) = self.avatars.get(name, !cur_li) {
                                egui::Button::image_and_text((tex.id(), Vec2::splat(16.0)), RichText::new(name).small())
                            } else {
                                egui::Button::new(RichText::new(name).small())
                            };
                            if ui.add_enabled(self.import_rx.is_none(), btn).clicked() {
                                self.import_user = name.clone();
                                quick_fetch = Some((cur_li, name.clone()));
                            }
                        }
                    });
                }
                ui.add_space(6.0);
                // Favorites for BOTH Chess.com and Lichess (cached in memory).
                let favs: [(bool, &str, &Option<String>); 2] = [
                    (false, "Chess.com", &self.starred_users.chesscom),
                    (true, "Lichess", &self.starred_users.lichess),
                ];
                for (is_li, plat_lbl, opt_name) in favs {
                    if let Some(uname) = opt_name {
                        let btn_lbl = format!("★ {plat_lbl}: {uname}");
                        let btn = if let Some(tex) = self.avatars.get(uname, !is_li) {
                            egui::Button::image_and_text(
                                (tex.id(), Vec2::splat(18.0)),
                                RichText::new(btn_lbl).strong().size(13.0).color(Color32::WHITE),
                            )
                        } else {
                            egui::Button::new(
                                RichText::new(btn_lbl).strong().size(13.0).color(Color32::WHITE),
                            )
                        }
                        .fill(if is_li { Color32::from_rgb(70, 115, 165) } else { Color32::from_rgb(175, 130, 42) })
                        .min_size(Vec2::new(ui.available_width(), 28.0));
                        if ui.add(btn).clicked() && self.import_rx.is_none() {
                            quick_fetch = Some((is_li, uname.clone()));
                        }
                        ui.add_space(4.0);
                    }
                }
                if let Some((is_li, user)) = quick_fetch {
                    self.recent_users.push(is_li, &user);
                    self.home_active_card = None;
                    self.play_vs_engine = None;
                    self.engine_match = None;
                    self.import_tab = if is_li { ImportTab::Lichess } else { ImportTab::ChessCom };
                    self.import_user = user.clone();
                    self.import_results.clear();
                    self.import_err = None;
                    self.show_import = false;
                    self.screen = Screen::ReviewHub;
                    let (tx, rx) = mpsc::channel();
                    std::thread::spawn(move || {
                        let res = if is_li {
                            lichess::fetch_user_games(&user, 20)
                        } else {
                            chesscom::fetch_user_games(&user, 20)
                        };
                        let _ = tx.send(res);
                    });
                    self.import_rx = Some(rx);
                }
            }
            3 => {
                ui.label(
                    RichText::new("Paste a FEN string directly or open the custom setup modal:")
                        .small()
                        .color(TEXT_DIM),
                );
                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.fen_input)
                        .hint_text("Paste FEN here...")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Load FEN").strong().color(Color32::WHITE),
                            )
                            .fill(accent)
                            .min_size(Vec2::new(125.0, 32.0)),
                        )
                        .clicked()
                    {
                        if self.fen_input.trim().is_empty() {
                            self.show_custom_pos = true;
                            self.home_active_card = None;
                        } else {
                            match GameRecord::from_fen(&self.fen_input) {
                                Ok(g) => {
                                    self.home_active_card = None;
                                    self.play_vs_engine = None;
                                    self.engine_match = None;
                                    self.set_analysis_mode(true);
                                    self.load_game(g);
                                    self.screen = Screen::Workspace;
                                }
                                Err(e) => self.status_msg = Some(e),
                            }
                        }
                    }
                    if ui
                        .add(egui::Button::new("FEN Dialog...").min_size(Vec2::new(105.0, 32.0)))
                        .clicked()
                    {
                        self.home_active_card = None;
                        self.show_custom_pos = true;
                    }
                });
            }
            _ => {
                ui.label(
                    RichText::new("Pit two engines against each other at human viewing speed.")
                        .small()
                        .color(TEXT_DIM),
                );
                ui.add_space(6.0);
                egui::Grid::new("home_eve_quick_grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("White:").small());
                        egui::ComboBox::from_id_salt("home_eve_w")
                            .width(195.0)
                            .selected_text(self.eve_cfg.white.label())
                            .show_ui(ui, |ui| {
                                for c in &self.available_engines {
                                    ui.selectable_value(&mut self.eve_cfg.white, c.clone(), c.label());
                                }
                            });
                        ui.end_row();
                        ui.label(RichText::new("Black:").small());
                        egui::ComboBox::from_id_salt("home_eve_b")
                            .width(195.0)
                            .selected_text(self.eve_cfg.black.label())
                            .show_ui(ui, |ui| {
                                for c in &self.available_engines {
                                    ui.selectable_value(&mut self.eve_cfg.black, c.clone(), c.label());
                                }
                            });
                        ui.end_row();
                    });
                ui.add(
                    egui::Slider::new(&mut self.eve_cfg.human_delay_s, 0.3..=3.0).text("Pace (s)"),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Watch Live").strong().color(Color32::WHITE),
                            )
                            .fill(accent)
                            .min_size(Vec2::new(115.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.home_active_card = None;
                        self.play_vs_engine = None;
                        self.set_analysis_mode(false);
                        self.show_game_over = false;
                        let mut g = GameRecord::default();
                        g.headers = vec![
                            ("Event".into(), "Engine vs Engine".into()),
                            ("White".into(), self.eve_cfg.white.label()),
                            ("Black".into(), self.eve_cfg.black.label()),
                            ("WhiteElo".into(), engine_est_elo(&self.eve_cfg.white).into()),
                            ("BlackElo".into(), engine_est_elo(&self.eve_cfg.black).into()),
                        ];
                        self.load_game(g);
                        let mut cfg = self.eve_cfg.clone();
                        cfg.paused = false;
                        cfg.next_move_at = Some(ctx.input(|i| i.time) + 0.4);
                        self.engine_match = Some(cfg);
                        self.screen = Screen::Workspace;
                    }
                    if ui
                        .add(egui::Button::new("Full Config...").min_size(Vec2::new(115.0, 32.0)))
                        .clicked()
                    {
                        self.home_active_card = None;
                        self.show_ev_e_modal = true;
                    }
                });
            }
        }
    }

    fn draw_custom_pos_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_custom_pos;
        let win_resp = egui::Window::new("Custom Position Editor")
            .open(&mut open)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(520.0)
            .show(ctx, |ui| {
                // Piece palette: White, Black, Erase
                ui.label(RichText::new("Select piece to place (or Erase), then click squares:").small().color(TEXT_DIM));
                ui.add_space(4.0);
                let pieces = [
                    Color::White.king(),
                    Color::White.queen(),
                    Color::White.rook(),
                    Color::White.bishop(),
                    Color::White.knight(),
                    Color::White.pawn(),
                    Color::Black.king(),
                    Color::Black.queen(),
                    Color::Black.rook(),
                    Color::Black.bishop(),
                    Color::Black.knight(),
                    Color::Black.pawn(),
                ];
                self.atlas.prepare(ctx, 32.0 * ctx.pixels_per_point());
                ui.horizontal_wrapped(|ui| {
                    for p in pieces {
                        let selected = self.custom_brush == Some(p);
                        let btn = if let Some(tex) = self.atlas.texture(p) {
                            egui::Button::image((tex.id(), Vec2::splat(26.0)))
                        } else {
                            egui::Button::new(p.char().to_string())
                        };
                        if ui
                            .add(btn.fill(if selected { ACCENT } else { PANEL_BG_DARK }))
                            .clicked()
                        {
                            self.custom_brush = Some(p);
                        }
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Erase").strong())
                                .fill(if self.custom_brush.is_none() { Color32::from_rgb(185, 65, 60) } else { PANEL_BG_DARK }),
                        )
                        .clicked()
                    {
                        self.custom_brush = None;
                    }
                });

                ui.add_space(6.0);
                // Interactive 8x8 mini editor board
                let sq_sz = 42.0_f32;
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(sq_sz * 8.0), Sense::click());
                let painter = ui.painter_at(rect);
                let theme = theme_by_name(&self.theme_name);
                for rank_idx in (0..8u32).rev() {
                    for file_idx in 0..8u32 {
                        let sq = shakmaty::Square::from_coords(shakmaty::File::new(file_idx), shakmaty::Rank::new(rank_idx));
                        let col = file_idx as f32;
                        let row = (7 - rank_idx) as f32;
                        let r = egui::Rect::from_min_size(
                            Pos2::new(rect.left() + col * sq_sz, rect.top() + row * sq_sz),
                            Vec2::splat(sq_sz),
                        );
                        painter.rect_filled(r, 0.0, if sq.is_light() { theme.light } else { theme.dark });
                        if let Some(p) = self.custom_board.piece_at(sq) {
                            if let Some(tex) = self.atlas.texture(p) {
                                painter.image(
                                    tex.id(),
                                    r.shrink(2.0),
                                    egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            }
                        }
                    }
                }
                if resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let c = ((pos.x - rect.left()) / sq_sz).floor() as i32;
                        let r = ((pos.y - rect.top()) / sq_sz).floor() as i32;
                        if (0..8).contains(&c) && (0..8).contains(&r) {
                            let sq = shakmaty::Square::from_coords(
                                shakmaty::File::new(c as u32),
                                shakmaty::Rank::new((7 - r) as u32),
                            );
                            match self.custom_brush {
                                Some(p) => {
                                    if p.role == shakmaty::Role::King {
                                        if let Some(old_k) = self.custom_board.king_of(p.color) {
                                            self.custom_board.discard_piece_at(old_k);
                                        }
                                    }
                                    self.custom_board.set_piece_at(sq, p);
                                }
                                None => {
                                    self.custom_board.discard_piece_at(sq);
                                }
                            }
                        }
                    }
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Turn:");
                    ui.radio_value(&mut self.custom_turn, Color::White, "White");
                    ui.radio_value(&mut self.custom_turn, Color::Black, "Black");
                    ui.separator();
                    if ui.button("Clear (Kings Only)").clicked() {
                        let mut b = shakmaty::Board::empty();
                        b.set_piece_at(shakmaty::Square::E1, Color::White.king());
                        b.set_piece_at(shakmaty::Square::E8, Color::Black.king());
                        self.custom_board = b;
                    }
                    if ui.button("Start Pos").clicked() {
                        self.custom_board = shakmaty::Board::default();
                    }
                });

                // Validate legality (must have both kings & legal setup).
                let has_wk = self.custom_board.king_of(Color::White).is_some();
                let has_bk = self.custom_board.king_of(Color::Black).is_some();
                let setup = shakmaty::Setup {
                    board: self.custom_board.clone(),
                    turn: self.custom_turn,
                    castling_rights: shakmaty::Bitboard::EMPTY,
                    ep_square: None,
                    halfmoves: 0,
                    fullmoves: std::num::NonZeroU32::new(1).unwrap(),
                    ..Default::default()
                };
                let legal_pos = if has_wk && has_bk {
                    <Chess as shakmaty::FromSetup>::from_setup(setup, shakmaty::CastlingMode::Standard)
                        .map_err(|e| format!("Illegal position: {e}"))
                } else {
                    Err("Both White and Black kings must exist on the board.".to_string())
                };

                match &legal_pos {
                    Ok(pos) => {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Load & Analyze").strong().color(Color32::WHITE))
                                    .fill(ACCENT)
                                    .min_size(Vec2::new(160.0, 32.0)),
                            )
                            .clicked()
                        {
                            self.play_vs_engine = None;
                            self.engine_match = None;
                            self.set_analysis_mode(true);
                            self.load_game(GameRecord::new_free(pos.clone()));
                            self.screen = Screen::Workspace;
                            self.show_custom_pos = false;
                        }
                    }
                    Err(err) => {
                        ui.label(RichText::new(err).small().color(Color32::LIGHT_RED));
                    }
                }
            });
        if !open || win_resp.map(|r| clicked_outside_rect(ctx, "custom_pos", r.response.rect)).unwrap_or(false) {
            self.show_custom_pos = false;
        }
    }

    fn draw_arrow_confirm_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_arrow_confirm;
        egui::Window::new("Enable Best Move Arrow?")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label("You are currently playing against the engine.");
                ui.label("Showing the best-move arrow acts as a hint. Are you sure?");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Yes, Show Arrow").color(Color32::WHITE)).fill(ACCENT)).clicked() {
                        self.show_best_arrow = true;
                        self.show_arrow_confirm = false;
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_best_arrow = false;
                        self.show_arrow_confirm = false;
                    }
                });
            });
        if !open {
            self.show_arrow_confirm = false;
        }
    }

    fn draw_resign_confirm_modal(&mut self, ctx: &egui::Context) {
        let Some(is_resign) = self.show_resign_confirm else { return };
        let title = if is_resign { "Resign Game?" } else { "Accept Draw?" };
        let mut open = true;
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(if is_resign {
                    "Are you sure you want to resign this game?"
                } else {
                    "End this game as a draw by agreement?"
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Confirm").color(Color32::WHITE)).fill(ACCENT)).clicked() {
                        self.manual_outcome = Some(if is_resign {
                            ("You Lost", Color32::from_rgb(215, 70, 65), "Resignation")
                        } else {
                            ("Draw", Color32::from_rgb(220, 185, 75), "Agreement")
                        });
                        self.show_resign_confirm = None;
                        self.show_game_over = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_resign_confirm = None;
                    }
                });
            });
        if !open {
            self.show_resign_confirm = None;
        }
    }

    fn draw_game_over_modal(&mut self, ctx: &egui::Context) {
        let pos = self.active_pos().clone();
        let (title, title_col, reason) = if let Some(m) = self.manual_outcome {
            m
        } else {
            match pos.outcome() {
                Some(shakmaty::Outcome::Decisive { winner }) => {
                    let human_won = self.play_vs_engine == Some(winner);
                    if human_won {
                        ("You Won!", ACCENT, "Checkmate")
                    } else {
                        ("You Lost", Color32::from_rgb(215, 70, 65), "Checkmate")
                    }
                }
                Some(shakmaty::Outcome::Draw) | None => {
                    let r = if pos.is_stalemate() {
                        "Stalemate"
                    } else if pos.is_insufficient_material() {
                        "Insufficient Material"
                    } else {
                        "Draw"
                    };
                    ("Draw", Color32::from_rgb(220, 185, 75), r)
                }
            }
        };

        let mut open = self.show_game_over;
        egui::Window::new("Game Over")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(300.0)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(title).strong().size(28.0).color(title_col));
                    ui.label(RichText::new(reason).size(14.0).color(TEXT_DIM));
                    ui.add_space(12.0);
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Review Game").strong().size(15.0).color(Color32::WHITE))
                                .fill(ACCENT)
                                .min_size(Vec2::new(200.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.show_game_over = false;
                        self.show_review_picker = true;
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.button("Copy PGN").clicked() {
                            ui.ctx().copy_text(self.game.to_pgn());
                            self.status_msg = Some("PGN copied to clipboard".into());
                        }
                        if ui.button("Save .pgn").clicked() {
                            let pgn = self.game.to_pgn();
                            let _ = std::fs::create_dir_all("exports");
                            let ts = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs())
                                .unwrap_or(0);
                            let path = format!("exports/rukh_game_{ts}.pgn");
                            if std::fs::write(&path, pgn).is_ok() {
                                self.status_msg = Some(format!("Saved to {path}"));
                            }
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let mut rematch_side: Option<Color> = None;
                        ui.menu_button(
                            RichText::new("  Rematch  ").strong().color(Color32::WHITE),
                            |ui| {
                                if ui.button("Train as White").clicked() {
                                    rematch_side = Some(Color::White);
                                    ui.close_menu();
                                }
                                if ui.button("Train as Black").clicked() {
                                    rematch_side = Some(Color::Black);
                                    ui.close_menu();
                                }
                            },
                        );
                        if let Some(side) = rematch_side {
                            self.play_vs_engine = Some(side);
                            self.show_best_arrow = false;
                            self.show_game_over = false;
                            self.manual_outcome = None;
                            self.load_game(GameRecord::default());
                            self.flipped = side == Color::Black;
                            if side == Color::Black {
                                self.maybe_trigger_engine_move();
                            }
                        }
                        if ui.button("Home Menu").clicked() {
                            self.show_game_over = false;
                            self.play_vs_engine = None;
                            self.screen = Screen::Home;
                        }
                    });
                });
            });
        if !open {
            self.show_game_over = false;
        }
    }

    fn draw_review_picker_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_review_picker;
        let mut start_with: Option<EngineChoice> = None;
        let win_resp = egui::Window::new("Choose Review Engine")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.label(RichText::new("Select which engine to use for reviewing this game:").color(TEXT_DIM));
                ui.add_space(6.0);
                ui.add(egui::Slider::new(&mut self.review_depth, 6..=22).text("Review depth"));
                ui.add_space(8.0);

                for choice in self.available_engines.clone() {
                    let is_current = choice == self.engine_choice;
                    let already_reviewed = self.reviewed_engines.contains(&choice.label());
                    let hover_id = ui.make_persistent_id(format!("eng_hover_{}", choice.label()));
                    let was_hovered = ui.ctx().data_mut(|d| d.get_temp::<bool>(hover_id).unwrap_or(false));
                    let fill_col = if is_current {
                        if was_hovered { Color32::from_rgb(58, 70, 50) } else { Color32::from_rgb(48, 56, 42) }
                    } else if was_hovered {
                        Color32::from_rgb(52, 51, 47)
                    } else {
                        PANEL_BG_DARK
                    };
                    let stroke_col = if is_current {
                        ACCENT
                    } else if was_hovered {
                        Color32::from_rgb(100, 100, 92)
                    } else {
                        Color32::TRANSPARENT
                    };
                    let card_resp = egui::Frame::new()
                        .fill(fill_col)
                        .stroke(egui::Stroke::new(1.0_f32, stroke_col))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_max_width(290.0);
                                    ui.horizontal(|ui| {
                                        let eng_icon = match &choice {
                                            EngineChoice::Pro | EngineChoice::Lite => self.app_icon_tex.as_ref(),
                                            EngineChoice::Uci(p) if p.to_string_lossy().to_lowercase().contains("stockfish") => {
                                                self.menu_icons.stockfish.as_ref()
                                            }
                                            EngineChoice::Uci(_) => self.menu_icons.engine_match.as_ref(),
                                        };
                                        if let Some(tex) = eng_icon {
                                            ui.image((tex.id(), Vec2::splat(22.0)));
                                        }
                                        ui.label(RichText::new(choice.label()).strong().size(15.0).color(Color32::WHITE));
                                        if already_reviewed {
                                            egui::Frame::new()
                                                .fill(Color32::from_rgb(56, 110, 175))
                                                .corner_radius(CornerRadius::same(4))
                                                .inner_margin(egui::Margin::symmetric(6, 1))
                                                .show(ui, |ui| {
                                                    ui.label(RichText::new("Reviewed").strong().size(11.0).color(Color32::WHITE));
                                                });
                                        }
                                    });
                                    ui.label(RichText::new(stockfish_dl::engine_description(&choice)).small().color(TEXT_DIM));
                                });
                                if !already_reviewed {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(RichText::new("Start Review").strong().color(Color32::WHITE))
                                                    .fill(ACCENT),
                                            )
                                            .clicked()
                                        {
                                            start_with = Some(choice.clone());
                                        }
                                    });
                                }
                            });
                        })
                        .response
                        .interact(Sense::click());
                    let is_hov = card_resp.hovered();
                    ui.ctx().data_mut(|d| d.insert_temp(hover_id, is_hov));
                    if is_hov {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if card_resp.clicked() && !already_reviewed {
                        start_with = Some(choice.clone());
                    }
                    ui.add_space(4.0);
                }

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("Download More Engines...").clicked() {
                        self.show_review_picker = false;
                        self.settings_tab = 1;
                        self.show_settings = true;
                    }
                });
            });
        if !open || win_resp.map(|r| clicked_outside_rect(ctx, "review_picker", r.response.rect)).unwrap_or(false) {
            self.show_review_picker = false;
        }
        if let Some(c) = start_with {
            if c != self.engine_choice {
                self.switch_engine(c.clone());
            }
            self.show_review_picker = false;
            self.start_review_with(c);
        }
    }

    fn draw_eve_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_ev_e_modal;
        let mut start_match = false;
        let win_resp = egui::Window::new("Engine vs Engine Match")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.label(RichText::new("White Engine").strong());
                egui::ComboBox::from_id_salt("eve_white_box")
                    .width(260.0)
                    .selected_text(self.eve_cfg.white.label())
                    .show_ui(ui, |ui| {
                        for c in &self.available_engines {
                            ui.selectable_value(&mut self.eve_cfg.white, c.clone(), c.label());
                        }
                    });
                ui.add(egui::Slider::new(&mut self.eve_cfg.white_depth, 2..=20).text("White depth"));
                ui.add(egui::Slider::new(&mut self.eve_cfg.white_ms, 150..=3000).text("White max ms"));

                ui.separator();
                ui.label(RichText::new("Black Engine").strong());
                egui::ComboBox::from_id_salt("eve_black_box")
                    .width(260.0)
                    .selected_text(self.eve_cfg.black.label())
                    .show_ui(ui, |ui| {
                        for c in &self.available_engines {
                            ui.selectable_value(&mut self.eve_cfg.black, c.clone(), c.label());
                        }
                    });
                ui.add(egui::Slider::new(&mut self.eve_cfg.black_depth, 2..=20).text("Black depth"));
                ui.add(egui::Slider::new(&mut self.eve_cfg.black_ms, 150..=3000).text("Black max ms"));

                ui.separator();
                ui.add(egui::Slider::new(&mut self.eve_cfg.human_delay_s, 0.3..=3.0).text("Human pace delay (s)"));
                ui.add_space(8.0);
                let mut sim_full = false;
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Watch Live (Human Pace)").strong().size(14.0).color(Color32::WHITE))
                                .fill(ACCENT)
                                .min_size(Vec2::new(195.0, 34.0)),
                        )
                        .clicked()
                    {
                        start_match = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Simulate Full Game").strong().size(14.0).color(Color32::WHITE))
                                .fill(Color32::from_rgb(56, 110, 175))
                                .min_size(Vec2::new(175.0, 34.0)),
                        )
                        .clicked()
                    {
                        sim_full = true;
                    }
                });
                if sim_full {
                    self.play_vs_engine = None;
                    self.engine_match = None;
                    self.set_analysis_mode(false);
                    self.show_game_over = false;
                    let cfg = self.eve_cfg.clone();
                    let (tx, rx) = mpsc::channel();
                    std::thread::spawn(move || {
                        let g = simulate_full_engine_match(&cfg);
                        let _ = tx.send(g);
                    });
                    self.eve_sim_rx = Some(rx);
                    self.status_msg = Some("Simulating full engine match...".into());
                    self.show_ev_e_modal = false;
                    self.screen = Screen::Workspace;
                }
            });
        if !open || win_resp.map(|r| clicked_outside_rect(ctx, "eve", r.response.rect)).unwrap_or(false) {
            self.show_ev_e_modal = false;
        }
        if start_match {
            self.play_vs_engine = None;
            self.set_analysis_mode(false);
            self.show_game_over = false;
            let mut g = GameRecord::default();
            g.headers = vec![
                ("Event".into(), "Engine vs Engine".into()),
                ("White".into(), self.eve_cfg.white.label()),
                ("Black".into(), self.eve_cfg.black.label()),
                ("WhiteElo".into(), engine_est_elo(&self.eve_cfg.white).into()),
                ("BlackElo".into(), engine_est_elo(&self.eve_cfg.black).into()),
            ];
            self.load_game(g);
            let mut cfg = self.eve_cfg.clone();
            cfg.paused = false;
            cfg.next_move_at = Some(ctx.input(|i| i.time) + 0.4);
            self.engine_match = Some(cfg);
            self.show_ev_e_modal = false;
            self.screen = Screen::Workspace;
        }
    }

    fn draw_board_area(&mut self, ui: &mut Ui) {
        let avail = ui.available_size();
        let bar_w = 24.0;
        let header_h = 108.0;
        let board_max = (avail.y - header_h).min(avail.x - bar_w - 20.0).max(240.0);
        let sq = (board_max / 8.0).floor();
        let board_size = sq * 8.0;

        if ui.ctx().input(|i| i.pointer.secondary_clicked()) {
            self.premove_queue.clear();
        }
        let top_color = if self.flipped { Color::White } else { Color::Black };
        let bot_color = top_color.other();

        ui.vertical_centered(|ui| {
            ui.set_max_width(board_size + bar_w + 10.0);
            if self.explore.is_some() {
                egui::Area::new(egui::Id::new("custom_pos_floating_banner"))
                    .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 56.0))
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(95, 62, 36, 238))
                            .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(190, 140, 90)))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(12, 5))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("In custom position").strong().size(13.0).color(Color32::WHITE));
                                    ui.add_space(10.0);
                                    if ui
                                        .add(egui::Button::new(RichText::new("Back to game").strong().color(Color32::WHITE)).fill(ACCENT))
                                        .clicked()
                                    {
                                        self.explore = None;
                                        self.board_state.reset_selection();
                                        self.trigger_live();
                                    }
                                });
                            });
                    });
            }
            let replay_deduct = if self.replay_playing {
                let now = ui.input(|i| i.time);
                let elapsed = self.replay_step_start.map(|s| ((now - s).max(0.0) as f32) * self.replay_speed).unwrap_or(0.0);
                Some((self.active_pos().turn(), elapsed))
            } else {
                None
            };
            draw_player_bar(ui, &self.game, top_color, &self.review, self.ply, &mut self.avatars, self.online_enabled, replay_deduct);

            ui.horizontal(|ui| {
                let live_white_score = self
                    .live_lines
                    .first()
                    .map(|l| l.score.for_white(self.active_pos().turn() == Color::White))
                    .or_else(|| {
                        (self.explore.is_none())
                            .then(|| self.review.white_score_at(&self.game, self.ply))
                            .flatten()
                    });
                draw_eval_bar(ui, bar_w, board_size, live_white_score, self.flipped);
                ui.add_space(6.0);

                let badge = if let Some((eply, eg)) = &self.explore {
                    if *eply > 0 {
                        self.explore_review
                            .as_ref()
                            .and_then(|er| er.moves.get(*eply - 1))
                            .and_then(|o| o.as_ref())
                            .map(|m| (move_squares(&eg.moves[*eply - 1]).1, m.class))
                    } else {
                        None
                    }
                } else if self.ply > 0 {
                    self.review
                        .moves
                        .get(self.ply - 1)
                        .and_then(|o| o.as_ref())
                        .map(|m| (move_squares(&self.game.moves[self.ply - 1]).1, m.class))
                } else {
                    None
                };

                let best_arrow = if self.show_missed_best {
                    if let Some((ep, _)) = &self.explore {
                        (*ep > 0)
                            .then(|| {
                                self.explore_review
                                    .as_ref()
                                    .and_then(|er| er.moves.get(*ep - 1))
                                    .and_then(|o| o.as_ref())
                                    .and_then(|ev| ev.best_move.as_ref())
                            })
                            .flatten()
                            .or_else(|| self.live_lines.first().and_then(|l| l.pv.first()))
                            .map(move_squares)
                    } else if self.ply > 0 {
                        self.review
                            .moves
                            .get(self.ply - 1)
                            .and_then(|o| o.as_ref())
                            .and_then(|ev| ev.best_move.as_ref())
                            .or_else(|| {
                                self.review
                                    .positions
                                    .get(self.ply - 1)
                                    .and_then(|o| o.as_ref())
                                    .and_then(|v| v.first())
                                    .and_then(|l| l.pv.first())
                            })
                            .map(move_squares)
                    } else {
                        self.live_lines.first().and_then(|l| l.pv.first()).map(move_squares)
                    }
                } else if self.explore.is_some() {
                    self.live_lines
                        .first()
                        .and_then(|l| l.pv.first())
                        .map(move_squares)
                } else if self.explore.is_none()
                    && self.review_engine_label.is_some()
                    && self.ply < self.game.len()
                {
                    self.review
                        .moves
                        .get(self.ply)
                        .and_then(|o| o.as_ref())
                        .and_then(|ev| ev.best_move.as_ref())
                        .or_else(|| {
                            self.review
                                .positions
                                .get(self.ply)
                                .and_then(|o| o.as_ref())
                                .and_then(|v| v.first())
                                .and_then(|l| l.pv.first())
                        })
                        .map(move_squares)
                } else if self.show_best_arrow {
                    self.live_lines
                        .first()
                        .and_then(|l| l.pv.first())
                        .or_else(|| {
                            (self.explore.is_none())
                                .then(|| {
                                    self.review.positions.get(self.ply).and_then(|o| o.as_ref()).and_then(|v| v.first()).and_then(|l| l.pv.first())
                                })
                                .flatten()
                        })
                        .map(move_squares)
                } else {
                    None
                };

                let threat_arrow = if self.show_threat {
                    let key = hash_position(self.active_pos());
                    self.threat_cache
                        .as_ref()
                        .filter(|t| t.key == key)
                        .and_then(|t| t.mv.as_ref())
                        .map(move_squares)
                } else {
                    None
                };

                let pos = self.active_pos().clone();
                let last_move = self.active_last_move();
                let active_theme = if self.explore.is_some() {
                    theme_by_name("Brown")
                } else {
                    theme_by_name(&self.theme_name)
                };
                let inp = BoardInput {
                    pos: &pos,
                    flipped: self.flipped,
                    theme: active_theme,
                    last_move,
                    badge,
                    best_arrow,
                    threat_arrow,
                    show_heatmap: self.show_heatmap,
                    show_hanging: self.show_hanging,
                    interactive: self.manual_outcome.is_none() && !self.replay_playing,
                    human_color: if self.explore.is_some() { None } else { self.play_vs_engine },
                    allow_premove: self.allow_premove,
                    allow_drag: self.hold_and_release,
                    premoves: &self.premove_queue,
                };
                if let Some(action) = draw_board(ui, board_size, &mut self.atlas, &mut self.badges, &mut self.board_state, &inp) {
                    match action {
                        BoardAction::Move(m) => {
                            self.resign_armed = false;
                            self.play_user_move(m);
                        }
                        BoardAction::Premove(from, to) => {
                            if self.allow_multipremove {
                                if self.premove_queue.len() < 5 {
                                    self.premove_queue.push((from, to));
                                }
                            } else {
                                self.premove_queue = vec![(from, to)];
                            }
                        }
                    }
                }
            });

            draw_player_bar(ui, &self.game, bot_color, &self.review, self.ply, &mut self.avatars, self.online_enabled, replay_deduct);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let btn_size = Vec2::new(64.0, 42.0);
                let big = |txt: &str| RichText::new(txt).strong().size(20.0);
                if ui.add(egui::Button::new(big("|<")).min_size(btn_size)).on_hover_text("Start [Home]").clicked() {
                    if let Some((ep, _)) = &mut self.explore {
                        *ep = 0;
                        self.trigger_live();
                    } else {
                        self.goto_ply(0);
                    }
                }
                if ui.add(egui::Button::new(big("<")).min_size(Vec2::new(82.0, 42.0))).on_hover_text("Previous move [Left]").clicked() {
                    if let Some((ep, _)) = &mut self.explore {
                        if *ep > 0 {
                            *ep -= 1;
                            self.trigger_live();
                        }
                    } else if self.ply > 0 {
                        self.goto_ply(self.ply - 1);
                    }
                }
                if ui.add(egui::Button::new(big(">")).min_size(Vec2::new(82.0, 42.0))).on_hover_text("Next move [Right]").clicked() {
                    if let Some((ep, eg)) = &mut self.explore {
                        if *ep + 1 < eg.len() {
                            *ep += 1;
                            self.trigger_live();
                        }
                    } else if self.ply < self.game.len() {
                        self.goto_ply(self.ply + 1);
                    }
                }
                if ui.add(egui::Button::new(big(">|")).min_size(btn_size)).on_hover_text("End [End]").clicked() {
                    if let Some((ep, eg)) = &mut self.explore {
                        *ep = eg.len();
                        self.trigger_live();
                    } else {
                        self.goto_ply(self.game.len());
                    }
                }
                if !self.game.is_empty() && self.explore.is_none() {
                    let app_busy = self.review_runner.is_some()
                        || self.engine_move_rx.is_some()
                        || self.import_rx.is_some()
                        || self.sf_dl_rx.is_some();
                    let play_lbl = if self.replay_playing { "Pause" } else { "Play" };
                    if ui
                        .add_enabled(
                            !app_busy,
                            egui::Button::new(RichText::new(play_lbl).strong().size(15.0).color(Color32::WHITE))
                                .fill(if self.replay_playing { Color32::from_rgb(185, 85, 55) } else { Color32::from_rgb(56, 110, 175) })
                                .min_size(Vec2::new(66.0, 42.0)),
                        )
                        .on_hover_text("Replay game using real move clock times (disabled while busy)")
                        .clicked()
                    {
                        self.replay_playing = !self.replay_playing;
                        if self.replay_playing {
                            if self.ply >= self.game.len() {
                                self.goto_ply(0);
                            }
                            let now = ui.input(|i| i.time);
                            let raw_wait = self.game.time_spent(self.ply).unwrap_or(1.2).clamp(0.25, 30.0);
                            self.replay_step_start = Some(now);
                            self.replay_next_at = Some(now + (raw_wait / self.replay_speed.max(0.25)) as f64);
                        } else {
                            self.replay_next_at = None;
                            self.replay_step_start = None;
                        }
                    }
                    let spd_lbl = format!("{}x", self.replay_speed);
                    if ui
                        .add(egui::Button::new(RichText::new(spd_lbl).strong().size(14.0)).min_size(Vec2::new(42.0, 42.0)))
                        .on_hover_text("Change replay speed (1x / 2x / 4x)")
                        .clicked()
                    {
                        self.replay_speed = if self.replay_speed < 1.5 {
                            2.0
                        } else if self.replay_speed < 3.0 {
                            4.0
                        } else {
                            1.0
                        };
                    }
                }
                if self.play_vs_engine.is_some()
                    && !self.game.is_empty()
                    && self.review_runner.is_none()
                {
                    let is_over = self.manual_outcome.is_some()
                        || self.game.positions.last().map(|p| p.is_game_over()).unwrap_or(false);
                    if is_over
                        && ui
                            .add(
                                if let Some(tex) = &self.menu_icons.result {
                                    egui::Button::image_and_text(
                                        (tex.id(), Vec2::splat(18.0)),
                                        RichText::new("Result").strong().size(14.0).color(Color32::WHITE),
                                    )
                                } else {
                                    egui::Button::new(RichText::new("Result").strong().size(14.0).color(Color32::WHITE))
                                }
                                    .fill(Color32::from_rgb(66, 120, 178))
                                    .min_size(Vec2::new(72.0, 42.0)),
                            )
                            .on_hover_text("Reopen game over summary")
                            .clicked()
                    {
                        self.show_game_over = true;
                    }
                    if ui
                        .add(
                            if let Some(tex) = &self.menu_icons.takeback {
                                egui::Button::image_and_text(
                                    (tex.id(), Vec2::splat(18.0)),
                                    RichText::new("Takeback").strong().size(14.0).color(Color32::WHITE),
                                )
                            } else {
                                egui::Button::new(RichText::new("Takeback").strong().size(14.0).color(Color32::WHITE))
                            }
                                .fill(Color32::from_rgb(175, 110, 48))
                                .min_size(Vec2::new(84.0, 42.0)),
                        )
                        .on_hover_text("Undo last move against the engine")
                        .clicked()
                    {
                        if let Some(player_color) = self.play_vs_engine {
                        let cur_turn = self.game.positions.last().map(|p| p.turn()).unwrap_or(Color::White);
                        let pop_n = if cur_turn == player_color && self.game.len() >= 2 { 2 } else { 1 };
                        for _ in 0..pop_n {
                            if self.game.len() > 0 {
                                self.game.moves.pop();
                                self.game.sans.pop();
                                self.game.positions.pop();
                                if self.game.hashes.len() > self.game.positions.len() {
                                    self.game.hashes.pop();
                                }
                                if self.game.clocks.len() > self.game.len() {
                                    self.game.clocks.pop();
                                }
                            }
                        }
                        self.cancel_engine_move();
                        self.premove_queue.clear();
                        self.resign_armed = false;
                        self.review.positions.truncate(self.game.len() + 1);
                        self.review.moves.truncate(self.game.len());
                        self.show_game_over = false;
                        self.manual_outcome = None;
                        self.goto_ply(self.game.len());
                        self.trigger_live();
                        }
                    }
                }
                ui.add_space(10.0);
                if ui
                    .add(egui::Button::new(RichText::new("<!").strong().size(18.0).color(Color32::from_rgb(245, 190, 75))).min_size(btn_size))
                    .on_hover_text("Previous mistake / critical")
                    .clicked()
                {
                    self.jump_mistake(false);
                }
                if ui
                    .add(egui::Button::new(RichText::new("!>").strong().size(18.0).color(Color32::from_rgb(245, 190, 75))).min_size(btn_size))
                    .on_hover_text("Next mistake / critical")
                    .clicked()
                {
                    self.jump_mistake(true);
                }
                let best_ev = if let Some((ep, _)) = &self.explore {
                    if *ep > 0 {
                        self.explore_review.as_ref().and_then(|er| er.moves.get(*ep - 1)).and_then(|o| o.as_ref())
                    } else {
                        None
                    }
                } else if self.ply > 0 {
                    self.review.moves.get(self.ply - 1).and_then(|o| o.as_ref())
                } else {
                    None
                };
                if let Some(ev) = best_ev {
                        if !matches!(ev.class, MoveClass::Best | MoveClass::Book | MoveClass::Forced) && !ev.best_san.is_empty() {
                            let label = format!("Best: {}", ev.best_san);
                            let bg = if self.show_missed_best { ACCENT } else { Color32::from_rgb(56, 108, 62) };
                            let stroke = if self.show_missed_best { Color32::WHITE } else { ACCENT };
                            let resp = egui::Frame::new()
                                .fill(bg)
                                .stroke(egui::Stroke::new(1.5_f32, stroke))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        if let Some(tex) = self.badges.texture(MoveClass::Best) {
                                            ui.image((tex.id(), Vec2::splat(22.0)));
                                        }
                                        ui.label(RichText::new(label).strong().size(15.0).color(Color32::WHITE));
                                    });
                                })
                                .response
                                .interact(Sense::click())
                                .on_hover_text("Show best move arrow for this turn");
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if resp.clicked() {
                                self.show_missed_best = !self.show_missed_best;
                            }
                        }
                }
            });
        });
    }

    fn draw_side_panel(&mut self, ui: &mut Ui) {
        // Opening & live lines header.
        if let Some(name) = &self.review.opening_name {
            let eco = self.review.opening_eco.as_deref().unwrap_or("");
            ui.label(RichText::new(format!("{eco} {name}")).small().color(ACCENT));
        } else if let Some(info) = self.book.lookup(hash_position(self.active_pos())) {
            ui.label(RichText::new(format!("{} {}", info.eco, info.name)).small().color(ACCENT));
        }

        // Live PV lines box.
        if self.live_enabled {
            egui::Frame::new()
                .fill(PANEL_BG_DARK)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let d = self.live_depth;
                        let knps = self.live_nps / 1000;
                        ui.label(RichText::new(format!("Depth {d}  |  {knps} kN/s")).small().color(TEXT_DIM));
                        if self.explore.is_some() {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("Back to game").clicked() {
                                    self.explore = None;
                                    self.trigger_live();
                                }
                            });
                        }
                    });
                    if self.live_lines.is_empty() {
                        ui.label(RichText::new("Calculating...").small().color(TEXT_DIM));
                    } else {
                        let base_pos = self.active_pos().clone();
                        let mut play_pv_move: Option<Move> = None;
                        for (i, line) in self.live_lines.iter().enumerate() {
                            let ws = line.score.for_white(base_pos.turn() == Color::White);
                            let line_str = format_pv(&base_pos, &line.pv, 7);
                            ui.horizontal(|ui| {
                                let badge_col = if ws.to_cp() >= 0 { Color32::from_rgb(230, 230, 225) } else { Color32::from_rgb(55, 55, 55) };
                                let fg = if ws.to_cp() >= 0 { Color32::BLACK } else { Color32::WHITE };
                                egui::Frame::new()
                                    .fill(badge_col)
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(5, 1))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(ws.display()).strong().size(11.0).color(fg));
                                    });
                                let resp = ui.add(
                                    egui::Label::new(RichText::new(&line_str).size(12.0))
                                        .sense(Sense::click())
                                        .truncate(),
                                );
                                if resp.clicked() && i == 0 {
                                    if let Some(m) = line.pv.first() {
                                        play_pv_move = Some(m.clone());
                                    }
                                }
                            });
                        }
                        if let Some(m) = play_pv_move {
                            self.play_user_move(m);
                        }
                    }
                });
        }

        ui.add_space(6.0);
        // Evaluation graph (click any point to jump to that move).
        if !self.game.is_empty() {
            if let Some(jump) = draw_eval_graph(ui, &self.game, &self.review, self.ply) {
                self.goto_ply(jump);
            }
            ui.add_space(4.0);
        }

        // Move reason & Rukh AI note card (bold, clear, never clipped).
        let active_ev = if self.explore.is_none() && self.ply > 0 {
            self.review.moves.get(self.ply - 1).and_then(|o| o.as_ref()).cloned()
        } else if let Some((eply, _)) = &self.explore {
            if *eply > 0 {
                self.explore_review
                    .as_ref()
                    .and_then(|er| er.moves.get(*eply - 1))
                    .and_then(|o| o.as_ref())
                    .cloned()
            } else {
                None
            }
        } else {
            None
        };
        let active_note = if self.explore.is_none() && self.ply > 0 {
            self.ai_move_notes.get(&self.ply).cloned()
        } else {
            None
        };
        if active_ev.is_some() || active_note.is_some() {
            egui::Frame::new()
                .fill(PANEL_BG_DARK)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    if let Some(ev) = &active_ev {
                        ui.label(
                            RichText::new(format!("{}: {}", ev.class.label(), ev.reason))
                                .strong()
                                .size(14.5)
                                .color(ev.class.color()),
                        );
                    }
                    if let Some(note) = &active_note {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("Rukh: {note}"))
                                .strong()
                                .size(13.0)
                                .color(Color32::from_gray(235)),
                        );
                    }
                });
            ui.add_space(6.0);
        }

        // Opening Explorer (live book lines for current position).
        let cur_pos = self.active_pos().clone();
        let cur_hash = hash_position(&cur_pos);
        let cur_opening = self.book.map.get(&cur_hash).cloned();
        let mut book_moves: Vec<(Move, String, Option<String>)> = Vec::new();
        for m in cur_pos.legal_moves() {
            let mut next = cur_pos.clone();
            next.play_unchecked(&m);
            let h = hash_position(&next);
            if self.book.book_positions.contains(&h) || self.book.map.contains_key(&h) {
                let san = San::from_move(&cur_pos, &m).to_string();
                let name = self.book.map.get(&h).map(|o| o.name.clone());
                book_moves.push((m, san, name));
                if book_moves.len() >= 6 {
                    break;
                }
            }
        }
        if cur_opening.is_some() || !book_moves.is_empty() {
            egui::Frame::new()
                .fill(PANEL_BG_DARK)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Opening Explorer").strong().size(12.5).color(ACCENT));
                        if let Some(op) = &cur_opening {
                            ui.label(RichText::new(format!("{} {}", op.eco, op.name)).small().color(Color32::WHITE));
                        }
                    });
                    if !book_moves.is_empty() {
                        let mut play_book: Option<Move> = None;
                        ui.horizontal_wrapped(|ui| {
                            for (m, san, name) in &book_moves {
                                let resp = ui.small_button(RichText::new(san).strong().color(Color32::WHITE));
                                if let Some(n) = name {
                                    if resp.on_hover_text(n).clicked() {
                                        play_book = Some(m.clone());
                                    }
                                } else if resp.clicked() {
                                    play_book = Some(m.clone());
                                }
                            }
                        });
                        if let Some(mv) = play_book {
                            self.play_user_move(mv);
                        }
                    }
                });
            ui.add_space(4.0);
        }

        // Right-panel tabs.
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.right_tab, RightTab::Moves, "Moves");
            ui.selectable_value(&mut self.right_tab, RightTab::Review, "Review");
            ui.selectable_value(&mut self.right_tab, RightTab::Engine, "Tools");
        });
        ui.separator();

        match self.right_tab {
            RightTab::Moves => self.draw_moves_list(ui),
            RightTab::Review => self.draw_review_tab(ui),
            RightTab::Engine => self.draw_tools_tab(ui),
        }
    }

    fn draw_moves_list(&mut self, ui: &mut Ui) {
        if let Some((eply, eg)) = &self.explore {
            let mut back_to_main = false;
            let mut jump_var: Option<usize> = None;
            ui.horizontal(|ui| {
                if ui.selectable_label(false, RichText::new("Mainline").strong()).clicked() {
                    back_to_main = true;
                }
                let _ = ui.selectable_label(true, RichText::new(format!("Variation ({} plies)", eg.len())).strong().color(ACCENT));
            });
            ui.separator();
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let n = eg.len();
                let start_white = eg.positions[0].turn() == Color::White;
                let mut fullmove = u32::from(eg.positions[0].fullmoves());
                let mut i = 0usize;
                while i < n {
                    let is_white_row = if i == 0 { start_white } else { true };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{fullmove}.")).color(TEXT_DIM).size(12.0));
                        if is_white_row {
                            let sel = *eply == i + 1;
                            let mut lbl = eg.sans[i].clone();
                            let mut col = Color32::from_gray(225);
                            if let Some(ev) = self.explore_review.as_ref().and_then(|er| er.moves.get(i)).and_then(|o| o.as_ref()) {
                                lbl.push(' ');
                                lbl.push_str(ev.class.glyph());
                                col = ev.class.color();
                            }
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(lbl).color(col).size(13.0))
                                        .fill(if sel { Color32::from_rgb(95, 62, 36) } else { Color32::TRANSPARENT })
                                        .min_size(Vec2::new(72.0, 20.0)),
                                )
                                .clicked()
                            {
                                jump_var = Some(i + 1);
                            }
                            i += 1;
                        } else {
                            ui.label(RichText::new("...").color(TEXT_DIM));
                        }
                        if i < n {
                            let sel = *eply == i + 1;
                            let mut lbl = eg.sans[i].clone();
                            let mut col = Color32::from_gray(225);
                            if let Some(ev) = self.explore_review.as_ref().and_then(|er| er.moves.get(i)).and_then(|o| o.as_ref()) {
                                lbl.push(' ');
                                lbl.push_str(ev.class.glyph());
                                col = ev.class.color();
                            }
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(lbl).color(col).size(13.0))
                                        .fill(if sel { Color32::from_rgb(95, 62, 36) } else { Color32::TRANSPARENT })
                                        .min_size(Vec2::new(72.0, 20.0)),
                                )
                                .clicked()
                            {
                                jump_var = Some(i + 1);
                            }
                            i += 1;
                        }
                    });
                    fullmove += 1;
                }
            });
            if back_to_main {
                self.explore = None;
                self.board_state.reset_selection();
                self.trigger_live();
            } else if let Some(vp) = jump_var {
                if let Some((ep, _)) = &mut self.explore {
                    *ep = vp;
                    self.board_state.reset_selection();
                    self.trigger_live();
                }
            }
            return;
        }

        let mut jump_to = None;
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let n = self.game.len();
            if n == 0 {
                ui.label(RichText::new("Play moves on the board or click 'Import Game'.").color(TEXT_DIM));
                return;
            }
            let start_white = self.game.positions[0].turn() == Color::White;
            let mut fullmove = u32::from(self.game.positions[0].fullmoves());
            let mut i = 0usize;
            while i < n {
                let is_white_row = if i == 0 { start_white } else { true };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{fullmove}.")).color(TEXT_DIM).size(12.0));
                    if is_white_row {
                        if self.draw_move_chip(ui, i) {
                            jump_to = Some(i + 1);
                        }
                        i += 1;
                    } else {
                        ui.label(RichText::new("...").color(TEXT_DIM));
                    }
                    if i < n {
                        if self.draw_move_chip(ui, i) {
                            jump_to = Some(i + 1);
                        }
                        i += 1;
                    }
                });
                fullmove += 1;
            }
        });
        if let Some(p) = jump_to {
            self.goto_ply(p);
        }
    }

    fn draw_move_chip(&self, ui: &mut Ui, i: usize) -> bool {
        let san = &self.game.sans[i];
        let selected = self.explore.is_none() && self.ply == i + 1;
        let eval = self.review.moves.get(i).and_then(|o| o.as_ref());
        let mut text = san.clone();
        let mut color = Color32::from_gray(225);
        if let Some(ev) = eval {
            text.push(' ');
            text.push_str(ev.class.glyph());
            color = ev.class.color();
            if ev.sharpness >= 15.0 {
                text.push_str(" !");
            }
        }
        let btn = egui::Button::new(RichText::new(text).color(color).size(13.0))
            .fill(if selected { Color32::from_rgb(72, 95, 50) } else { Color32::TRANSPARENT })
            .min_size(Vec2::new(72.0, 20.0));
        let resp = ui.add(btn);
        if let Some(ev) = eval {
            if resp.hovered() {
                resp.clone().on_hover_ui(|ui| {
                    ui.label(format!("{} (Accuracy {:.0}%)", ev.class.label(), ev.accuracy));
                    if !ev.reason.is_empty() {
                        ui.label(RichText::new(&ev.reason).small().color(TEXT_DIM));
                    }
                    if ev.sharpness >= 12.0 {
                        ui.label(format!("Critical moment (gap {:.0}%)", ev.sharpness));
                    }
                    if let Some(t) = ev.time_spent {
                        ui.label(format!("Time spent: {t:.1}s"));
                    }
                });
            }
        }
        resp.clicked()
    }

    fn draw_review_tab(&mut self, ui: &mut Ui) {
        if self.review_engine_label.is_none() && self.review_runner.is_none() {
            ui.vertical_centered(|ui| {
                ui.add_space(36.0);
                ui.label(RichText::new("No review yet").strong().size(16.0).color(TEXT_DIM));
                ui.label(RichText::new("Run a game review to see accuracy, ratings, and move classifications.").small().color(TEXT_DIM));
                ui.add_space(12.0);
                if !self.game.is_empty()
                    && ui
                        .add(
                            egui::Button::new(RichText::new("Review Game").strong().size(15.0).color(Color32::WHITE))
                                .fill(ACCENT)
                                .min_size(Vec2::new(160.0, 34.0)),
                        )
                        .clicked()
                {
                    self.show_review_picker = true;
                }
            });
            return;
        }

        let w = &self.review.white;
        let b = &self.review.black;

        ui.horizontal(|ui| {
            let eng_label = self
                .review_engine_label
                .as_deref()
                .unwrap_or("Not reviewed yet");
            ui.label(RichText::new(format!("Reviewed by: {eng_label}")).strong().size(13.0).color(ACCENT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Review with another engine").clicked() {
                    self.show_review_picker = true;
                }
            });
        });
        ui.add_space(6.0);

        // Large accuracy cards for White & Black.
        ui.columns(2, |cols| {
            for (idx, (name, acc, acpl, est, bg, fg)) in [
                (self.game.player(Color::White), w.accuracy, w.acpl, w.est_rating, Color32::from_rgb(235, 235, 230), Color32::BLACK),
                (self.game.player(Color::Black), b.accuracy, b.acpl, b.est_rating, Color32::from_rgb(48, 46, 42), Color32::WHITE),
            ]
            .into_iter()
            .enumerate()
            {
                egui::Frame::new()
                    .fill(bg)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(10.0)
                    .show(&mut cols[idx], |ui| {
                        ui.label(RichText::new(name).strong().size(13.0).color(fg));
                        ui.label(RichText::new(format!("{acc:.1}%")).strong().size(24.0).color(ACCENT));
                        let est_txt = if est > 0 { format!("Est. Rating {est}  |  ACPL {acpl:.1}") } else { format!("ACPL {acpl:.1}") };
                        ui.label(RichText::new(est_txt).size(11.0).color(fg.gamma_multiply(0.75)));
                    });
            }
        });

        ui.add_space(8.0);
        if let Some((prev_name, prev_rev)) = &self.prev_review {
            let cur_name = self.review_engine_label.as_deref().unwrap_or("Current");
            egui::Frame::new()
                .fill(PANEL_BG_DARK)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.label(RichText::new("Engine Comparison").strong().size(13.0).color(ACCENT));
                    egui::Grid::new("duel_grid").num_columns(3).spacing([12.0, 4.0]).show(ui, |ui| {
                        ui.label("");
                        ui.label(RichText::new(cur_name).strong().size(12.0));
                        ui.label(RichText::new(prev_name).strong().size(12.0));
                        ui.end_row();
                        ui.label("White");
                        ui.label(format!("{:.1}%", w.accuracy));
                        ui.label(format!("{:.1}%", prev_rev.white.accuracy));
                        ui.end_row();
                        ui.label("Black");
                        ui.label(format!("{:.1}%", b.accuracy));
                        ui.label(format!("{:.1}%", prev_rev.black.accuracy));
                        ui.end_row();
                    });
                });
            ui.add_space(6.0);
        }

        let class_pop_id = egui::Id::new("review_class_popup");
        let mut class_jump: Option<usize> = None;
        egui::Grid::new("review_grid").striped(true).spacing([14.0, 6.0]).num_columns(3).show(ui, |ui| {
            for (class, wc, bc) in [
                (MoveClass::Brilliant, w.brilliant, b.brilliant),
                (MoveClass::Great, w.great, b.great),
                (MoveClass::Best, w.best + w.excellent, b.best + b.excellent),
                (MoveClass::Good, w.good, b.good),
                (MoveClass::Book, w.book, b.book),
                (MoveClass::Inaccuracy, w.inaccuracy, b.inaccuracy),
                (MoveClass::Mistake, w.mistake + w.miss, b.mistake + b.miss),
                (MoveClass::Blunder, w.blunder, b.blunder),
            ] {
                let col = class.color();
                let group: &[MoveClass] = match class {
                    MoveClass::Best => &[MoveClass::Best, MoveClass::Excellent],
                    MoveClass::Mistake => &[MoveClass::Mistake, MoveClass::Miss],
                    MoveClass::Brilliant => &[MoveClass::Brilliant],
                    MoveClass::Great => &[MoveClass::Great],
                    MoveClass::Good => &[MoveClass::Good],
                    MoveClass::Book => &[MoveClass::Book],
                    MoveClass::Inaccuracy => &[MoveClass::Inaccuracy],
                    _ => &[MoveClass::Blunder],
                };
                let mut items: Vec<(usize, MoveClass, String, bool)> = Vec::new();
                for i in 0..self.game.len().min(self.review.moves.len()) {
                    if let Some(ev) = self.review.moves[i].as_ref() {
                        if group.contains(&ev.class) {
                            let white_moved = self.game.positions[i].turn() == Color::White;
                            items.push((i, ev.class, self.game.sans[i].clone(), white_moved));
                        }
                    }
                }
                let row = ui.horizontal(|ui| {
                    if let Some(tex) = self.badges.texture(class) {
                        ui.image((tex.id(), Vec2::splat(20.0)));
                    }
                    ui.label(RichText::new(class.label()).strong().size(14.0).color(col));
                });
                let r = ui.interact(row.response.rect, egui::Id::new(("cls_row", class.label())), Sense::click());
                let cur_ply = self.ply;
                if r.hovered() && !items.is_empty() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    ui.ctx().data_mut(|d| d.insert_temp(class_pop_id, class.label().to_string()));
                }
                if r.clicked() && !items.is_empty() {
                    let target = items.iter().find(|it| it.0 + 1 > cur_ply).unwrap_or(&items[0]);
                    class_jump = Some(target.0 + 1);
                }
                let open_now: Option<String> = ui.ctx().data(|d| d.get_temp::<String>(class_pop_id));
                if open_now.as_deref() == Some(class.label()) && !items.is_empty() {
                    let pop = egui::Area::new(egui::Id::new(("cls_pop", class.label())))
                        .order(egui::Order::Tooltip)
                        .fixed_pos(r.rect.left_bottom() + Vec2::new(0.0, 2.0))
                        .show(ui.ctx(), |ui| {
                            egui::Frame::popup(ui.style()).show(ui, |ui| {
                                ui.set_min_width(190.0);
                                ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                                    for (i, cls, san, white_moved) in &items {
                                        let num = i / 2 + 1;
                                        let txt = if *white_moved { format!("{num}. {san}") } else { format!("{num}... {san}") };
                                        ui.horizontal(|ui| {
                                            if let Some(tex) = self.badges.texture(*cls) {
                                                ui.image((tex.id(), Vec2::splat(16.0)));
                                            }
                                            if ui.selectable_label(cur_ply == i + 1, txt).clicked() {
                                                class_jump = Some(i + 1);
                                            }
                                        });
                                    }
                                });
                            });
                        });
                    let in_pop = ui.ctx().pointer_latest_pos().map(|p| pop.response.rect.expand(4.0).contains(p)).unwrap_or(false);
                    if !r.hovered() && !in_pop {
                        ui.ctx().data_mut(|d| d.remove::<String>(class_pop_id));
                    }
                }
                ui.label(RichText::new(wc.to_string()).strong().size(15.0));
                ui.label(RichText::new(bc.to_string()).strong().size(15.0));
                ui.end_row();
            }
        });
        if let Some(p) = class_jump {
            self.goto_ply(p);
        }

        ui.add_space(6.0);
        if ui.button("Copy Annotated PGN").clicked() {
            let pgn = export_annotated_pgn(&self.game, &self.review);
            ui.ctx().copy_text(pgn);
            self.status_msg = Some("Annotated PGN copied".into());
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Critical moments & mistakes").strong());
        let mut jump = None;
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, ev_opt) in self.review.moves.iter().enumerate() {
                let Some(ev) = ev_opt else { continue };
                if ev.class.is_bad() || matches!(ev.class, MoveClass::Brilliant | MoveClass::Great) {
                    let move_no = i / 2 + 1;
                    let prefix = if i % 2 == 0 { format!("{move_no}.") } else { format!("{move_no}...") };
                    let label = if ev.class.is_bad() && !ev.best_san.is_empty() {
                        format!("{prefix} {} ({}) - best: {}", self.game.sans[i], ev.class.label(), ev.best_san)
                    } else {
                        format!("{prefix} {} ({})", self.game.sans[i], ev.class.label())
                    };
                    if ui.button(RichText::new(label).color(ev.class.color()).size(12.0)).clicked() {
                        jump = Some(i + 1);
                    }
                }
            }
        });
        if let Some(p) = jump {
            self.goto_ply(p);
        }
    }

    fn draw_tools_tab(&mut self, ui: &mut Ui) {
        ui.label("Load FEN:");
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut self.fen_input);
            if ui.button("Set").clicked() {
                match GameRecord::from_fen(&self.fen_input) {
                    Ok(g) => self.load_game(g),
                    Err(e) => self.status_msg = Some(e),
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Copy FEN").clicked() {
                ui.ctx().copy_text(self.game.fen_at(self.ply));
                self.status_msg = Some("FEN copied".into());
            }
            if ui.button("Copy PGN").clicked() {
                ui.ctx().copy_text(self.game.to_pgn());
                self.status_msg = Some("PGN copied".into());
            }
        });
        ui.add_space(10.0);
        ui.label(RichText::new("AI Chess Coach (Rukh / Groq)").strong());
        ui.checkbox(&mut self.ai_auto_explain, "Auto-explain moves after review");
        let ai_busy = self.ai_rx.is_some();
        if ui
            .add_enabled(
                !ai_busy,
                egui::Button::new(RichText::new(if ai_busy { "Asking Rukh..." } else { "Ask Rukh to Explain" }).color(Color32::WHITE))
                    .fill(Color32::from_rgb(56, 110, 175)),
            )
            .clicked()
        {
            self.request_ai_explain(self.ply);
        }
        if let Some(reply) = self.ai_reply.as_deref().filter(|s| !s.trim().is_empty()) {
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(PANEL_BG_DARK)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        ui.label(RichText::new(reply).size(12.5).color(Color32::from_gray(230)));
                    });
                });
        }
        ui.add_space(10.0);
        ui.label(RichText::new("Unique tools").strong());
        ui.label(RichText::new("- Control Heatmap: blue = White control, red = Black control.").small().color(TEXT_DIM));
        ui.label(RichText::new("- Threat: shows what the opponent threatens if it were their turn.").small().color(TEXT_DIM));
        ui.label(RichText::new("- Sharpness (!): highlights only-moves where alternatives drop >= 15%.").small().color(TEXT_DIM));
        ui.label(RichText::new("- Time Trouble: correlates clock < 30s with mistakes.").small().color(TEXT_DIM));
    }

    fn draw_review_hub_screen(&mut self, ctx: &egui::Context) {
        let mut quick_fetch: Option<(bool, String)> = None;
        let busy = self.import_rx.is_some();

        egui::TopBottomPanel::top("review_hub_topbar")
            .frame(
                egui::Frame::new()
                    .fill(PANEL_BG_DARK)
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let home_btn = if let Some(tex) = &self.menu_icons.home {
                        egui::Button::image_and_text((tex.id(), Vec2::splat(16.0)), "Home")
                    } else {
                        egui::Button::new("Home")
                    };
                    if ui.add(home_btn).clicked() {
                        self.screen = Screen::Home;
                    }
                    ui.separator();
                    if let Some(tex) = &self.app_icon_tex {
                        ui.image((tex.id(), Vec2::splat(22.0)));
                    }
                    ui.label(RichText::new("Game Review Hub").strong().size(18.0).color(Color32::WHITE));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let set_btn = if let Some(tex) = &self.menu_icons.settings {
                            egui::Button::image_and_text((tex.id(), Vec2::splat(15.0)), "Settings")
                        } else {
                            egui::Button::new("Settings")
                        };
                        if ui.add(set_btn).clicked() {
                            self.refresh_available_engines();
                            self.show_settings = true;
                        }
                        let hist_btn = if let Some(tex) = &self.menu_icons.history {
                            egui::Button::image_and_text((tex.id(), Vec2::splat(15.0)), "History")
                        } else {
                            egui::Button::new("History")
                        };
                        if ui.add(hist_btn).clicked() {
                            self.show_history = true;
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::from_rgb(22, 21, 19)).inner_margin(20.0))
            .show(ctx, |ui| {
                let show_results = busy || !self.import_results.is_empty() || self.import_err.is_some();
                let slide_id = egui::Id::new("review_hub_slide");
                let mut slide_t = ctx.data_mut(|d| d.get_temp::<f32>(slide_id).unwrap_or(if show_results { 1.0 } else { 0.0 }));
                let target = if show_results { 1.0 } else { 0.0 };
                let dt = ctx.input(|i| i.unstable_dt).clamp(0.001, 0.05);
                if (slide_t - target).abs() > 0.005 {
                    slide_t += (target - slide_t) * (10.0 * dt).min(1.0);
                    ctx.request_repaint();
                } else {
                    slide_t = target;
                }
                ctx.data_mut(|d| d.insert_temp(slide_id, slide_t));

                let total_w = ui.available_width();
                let gap = 16.0 * slide_t;
                let centered_max_w = 620.0_f32.min(total_w);
                let left_target_w = 380.0_f32.min((total_w * 0.42).max(320.0));
                let left_w = centered_max_w + (left_target_w - centered_max_w) * slide_t;
                let left_pad = ((total_w - centered_max_w) * 0.5).max(0.0) * (1.0 - slide_t);

                ui.horizontal_top(|ui| {
                    if left_pad > 0.5 {
                        ui.add_space(left_pad);
                    }
                    // Main Search / Favorites / Link panel (centered before search, slides left on search).
                    ui.vertical(|ui| {
                        ui.set_width(left_w);
                        ScrollArea::vertical()
                            .id_salt("review_hub_left_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                        let heading_sz = 20.0 - 3.0 * slide_t;
                        let body_sz = 15.5 - 1.5 * slide_t;
                        let btn_h = 44.0 - 8.0 * slide_t;

                        // Smooth slide-down player profile summary card when viewing results.
                        let prof_user = self.import_user.trim().to_string();
                        if slide_t > 0.05 && !prof_user.is_empty() && !self.import_results.is_empty() {
                            let is_li = self.import_tab == ImportTab::Lichess;
                            let plc = prof_user.to_lowercase();
                            let (mut w_cnt, mut l_cnt, mut d_cnt) = (0usize, 0usize, 0usize);
                            for it in &self.import_results {
                                let hdr = |k: &str| -> &str {
                                    it.game.headers.iter().find(|(hk, _)| hk.eq_ignore_ascii_case(k)).map(|(_, hv)| hv.trim()).unwrap_or("")
                                };
                                let wn = hdr("White").to_lowercase();
                                let bn = hdr("Black").to_lowercase();
                                match hdr("Result") {
                                    "1-0" if wn == plc => w_cnt += 1,
                                    "0-1" if bn == plc => w_cnt += 1,
                                    "1-0" if bn == plc => l_cnt += 1,
                                    "0-1" if wn == plc => l_cnt += 1,
                                    "1/2-1/2" => d_cnt += 1,
                                    _ => {}
                                }
                            }
                            let drop_off = (1.0 - slide_t) * -18.0;
                            ui.add_space(drop_off.max(0.0));
                            egui::Frame::new()
                                .fill(Color32::from_rgb(38, 42, 48))
                                .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(78, 134, 198)))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(14.0)
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        if let Some(tex) = self.avatars.get(&prof_user, !is_li) {
                                            ui.image((tex.id(), Vec2::splat(42.0)));
                                        } else {
                                            let (r, _) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
                                            ui.painter().circle_filled(r.center(), 20.0, Color32::from_rgb(43, 90, 145));
                                            let ch = prof_user.chars().next().unwrap_or('?').to_ascii_uppercase().to_string();
                                            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, ch, egui::FontId::proportional(19.0), Color32::WHITE);
                                        }
                                        ui.add_space(8.0);
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(&prof_user).strong().size(17.0).color(Color32::WHITE));
                                            let plat_txt = if is_li { "Lichess" } else { "Chess.com" };
                                            ui.label(RichText::new(format!("{plat_txt}  •  {} games", self.import_results.len())).small().color(TEXT_DIM));
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new(format!("W: {w_cnt}")).strong().size(12.5).color(Color32::from_rgb(108, 182, 74)));
                                                ui.label(RichText::new(format!("L: {l_cnt}")).strong().size(12.5).color(Color32::from_rgb(220, 92, 88)));
                                                ui.label(RichText::new(format!("D: {d_cnt}")).strong().size(12.5).color(Color32::from_rgb(165, 170, 178)));
                                            });
                                        });
                                    });
                                });
                            ui.add_space(12.0 * slide_t);
                        }

                        if self.online_enabled {
                        egui::Frame::new()
                            .fill(PANEL_BG)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(RichText::new("Search Player Games").strong().size(heading_sz).color(Color32::WHITE));
                                ui.add_space(10.0);
                                let mut cur_li = self.import_tab == ImportTab::Lichess;
                                ui.horizontal(|ui| {
                                    if ui
                                        .selectable_label(!cur_li, RichText::new("  Chess.com  ").strong().size(body_sz))
                                        .clicked()
                                    {
                                        self.import_tab = ImportTab::ChessCom;
                                        cur_li = false;
                                    }
                                    ui.add_space(6.0);
                                    if ui
                                        .selectable_label(cur_li, RichText::new("  Lichess  ").strong().size(body_sz))
                                        .clicked()
                                    {
                                        self.import_tab = ImportTab::Lichess;
                                        cur_li = true;
                                    }
                                });
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    let u_preview = self.import_user.trim().to_string();
                                    if !u_preview.is_empty() {
                                        if let Some(tex) = self.avatars.get(&u_preview, !cur_li) {
                                            ui.image((tex.id(), Vec2::splat(28.0)));
                                        }
                                    }
                                    let hint = if cur_li { "Lichess username..." } else { "Chess.com username..." };
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.import_user)
                                            .font(egui::FontId::proportional(body_sz))
                                            .hint_text(hint)
                                            .margin(egui::Margin::symmetric(10, 8))
                                            .desired_width((ui.available_width() - 52.0).max(140.0)),
                                    );
                                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                                    let u_clean = self.import_user.trim().to_string();
                                    if !u_clean.is_empty() {
                                        let mut starred = StarredUsers::load();
                                        let is_starred = starred.is_starred(cur_li, &u_clean);
                                        let lbl = if is_starred { "★" } else { "☆" };
                                        if ui
                                            .add(egui::Button::new(RichText::new(lbl).size(19.0)).min_size(Vec2::splat(36.0)))
                                            .on_hover_text("Pin/unpin favorite for this platform")
                                            .clicked()
                                        {
                                            starred.toggle(cur_li, &u_clean);
                                        }
                                    }
                                    if enter && !u_clean.is_empty() && !busy {
                                        quick_fetch = Some((cur_li, u_clean));
                                    }
                                });
                                ui.add_space(10.0);
                                let can_fetch = !self.import_user.trim().is_empty() && !busy;
                                if ui
                                    .add_enabled(
                                        can_fetch,
                                        egui::Button::new(RichText::new("Fetch Recent Games").strong().size(body_sz).color(Color32::WHITE))
                                            .fill(ACCENT)
                                            .min_size(Vec2::new(ui.available_width(), btn_h)),
                                    )
                                    .clicked()
                                {
                                    quick_fetch = Some((cur_li, self.import_user.trim().to_string()));
                                }
                                let recents = if cur_li {
                                    self.recent_users.lichess.clone()
                                } else {
                                    self.recent_users.chesscom.clone()
                                };
                                if !recents.is_empty() {
                                    ui.add_space(12.0);
                                    ui.label(RichText::new("Recent").size(13.5).color(TEXT_DIM));
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        for name in recents {
                                            let btn = if let Some(tex) = self.avatars.get(&name, !cur_li) {
                                                egui::Button::image_and_text(
                                                    (tex.id(), Vec2::splat(20.0)),
                                                    RichText::new(&name).size(14.0),
                                                )
                                            } else {
                                                egui::Button::new(RichText::new(&name).size(14.0))
                                            }
                                            .min_size(Vec2::new(0.0, 30.0));
                                            if ui.add_enabled(!busy, btn).clicked() {
                                                self.import_user = name.clone();
                                                quick_fetch = Some((cur_li, name));
                                            }
                                        }
                                    });
                                }
                            });

                        ui.add_space(14.0);

                        egui::Frame::new()
                            .fill(PANEL_BG)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(RichText::new("Favorite Accounts").strong().size(heading_sz).color(Color32::WHITE));
                                ui.add_space(8.0);
                                let starred = StarredUsers::load();
                                let any_fav = starred.chesscom.is_some() || starred.lichess.is_some();
                                if !any_fav {
                                    ui.label(
                                        RichText::new("Star a Chess.com or Lichess player above to pin them here.")
                                            .size(14.0)
                                            .color(TEXT_DIM),
                                    );
                                } else {
                                    for (is_li, plat_lbl, opt_name) in [
                                        (false, "Chess.com", &starred.chesscom),
                                        (true, "Lichess", &starred.lichess),
                                    ] {
                                        if let Some(uname) = opt_name {
                                            let btn_lbl = format!("★ {plat_lbl}: {uname}");
                                            let btn = if let Some(tex) = self.avatars.get(uname, !is_li) {
                                                egui::Button::image_and_text(
                                                    (tex.id(), Vec2::splat(24.0)),
                                                    RichText::new(btn_lbl).strong().size(body_sz).color(Color32::WHITE),
                                                )
                                            } else {
                                                egui::Button::new(
                                                    RichText::new(btn_lbl).strong().size(body_sz).color(Color32::WHITE),
                                                )
                                            }
                                            .fill(if is_li { Color32::from_rgb(70, 115, 165) } else { Color32::from_rgb(175, 130, 42) })
                                            .min_size(Vec2::new(ui.available_width(), btn_h));
                                            if ui.add_enabled(!busy, btn).clicked() {
                                                quick_fetch = Some((is_li, uname.clone()));
                                            }
                                            ui.add_space(6.0);
                                        }
                                    }
                                }
                            });

                        ui.add_space(14.0);
                        } else {
                            egui::Frame::new()
                                .fill(PANEL_BG)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(16.0)
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(RichText::new("Offline Mode Active").strong().size(heading_sz).color(Color32::from_rgb(230, 185, 85)));
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("Chess.com and Lichess search are disabled because internet access is turned off. Game review still runs 100% locally via pasted PGN.")
                                            .size(13.5)
                                            .color(TEXT_DIM),
                                    );
                                    ui.add_space(10.0);
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new("Enable Internet in Settings").strong().size(14.0).color(Color32::WHITE))
                                                .fill(ACCENT)
                                                .min_size(Vec2::new(ui.available_width(), 36.0)),
                                        )
                                        .clicked()
                                    {
                                        self.settings_tab = 4;
                                        self.show_settings = true;
                                    }
                                });
                            ui.add_space(14.0);
                        }

                        egui::Frame::new()
                            .fill(PANEL_BG)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(18.0)
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(RichText::new("Analyze Link or PGN").strong().size(heading_sz).color(Color32::WHITE));
                                ui.add_space(8.0);
                                ui.add(
                                    egui::TextEdit::multiline(&mut self.import_pgn)
                                        .font(egui::FontId::proportional(body_sz - 1.0))
                                        .hint_text("Paste Chess.com / Lichess game URL or full PGN...")
                                        .desired_rows(3)
                                        .desired_width(ui.available_width()),
                                );
                                ui.add_space(10.0);
                                let can_analyze = !self.import_pgn.trim().is_empty() && !busy;
                                if ui
                                    .add_enabled(
                                        can_analyze,
                                        egui::Button::new(RichText::new("Analyze Link / PGN").strong().size(body_sz).color(Color32::WHITE))
                                            .fill(Color32::from_rgb(56, 110, 175))
                                            .min_size(Vec2::new(ui.available_width(), btn_h)),
                                    )
                                    .clicked()
                                {
                                    let input = self.import_pgn.trim().to_string();
                                    self.import_err = None;
                                    let (tx, rx) = mpsc::channel();
                                    std::thread::spawn(move || {
                                        let _ = tx.send(import_url_or_pgn(&input));
                                    });
                                    self.import_rx = Some(rx);
                                }
                            });
                            });
                    });

                    // Right column: slides in smoothly as `slide_t` goes 0.0 -> 1.0.
                    if slide_t > 0.02 {
                        ui.add_space(gap);
                        ui.vertical(|ui| {
                            egui::Frame::new()
                                .fill(PANEL_BG)
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(16.0)
                                .show(ui, |ui| {
                                    ui.set_min_size(Vec2::new(ui.available_width(), ui.available_height()));
                                    ui.horizontal(|ui| {
                                        if !self.import_history.is_empty() && !busy {
                                            if ui
                                                .add(
                                                    egui::Button::new(RichText::new("<- Back").strong().size(13.0).color(Color32::WHITE))
                                                        .fill(PANEL_BG_DARK)
                                                        .min_size(Vec2::new(66.0, 26.0)),
                                                )
                                                .on_hover_text("Back to previous player's games")
                                                .clicked()
                                            {
                                                if let Some((ptab, puser, pres)) = self.import_history.pop() {
                                                    self.import_tab = ptab;
                                                    self.import_user = puser.clone();
                                                    self.import_last_query = (ptab, puser);
                                                    self.import_results = pres;
                                                    self.import_err = None;
                                                }
                                            }
                                            ui.add_space(6.0);
                                        }
                                        ui.label(RichText::new("Games to Review").strong().size(18.0).color(Color32::WHITE));
                                        if busy {
                                            ui.add_space(8.0);
                                            ui.spinner();
                                            ui.label(RichText::new("Loading games...").size(13.5).color(TEXT_DIM));
                                        }
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.add_space(6.0);
                                            // Red-on-hover X close button replaces "Clear".
                                            let x_id = egui::Id::new("review_hub_close_x_hov");
                                            let x_hov = ui.ctx().data_mut(|d| d.get_temp::<bool>(x_id).unwrap_or(false));
                                            let x_fill = if x_hov {
                                                Color32::from_rgb(195, 58, 54)
                                            } else {
                                                PANEL_BG_DARK
                                            };
                                            let x_resp = ui.add(
                                                egui::Button::new(RichText::new("X").strong().size(13.5).color(Color32::WHITE))
                                                    .fill(x_fill)
                                                    .min_size(Vec2::new(30.0, 26.0)),
                                            );
                                            ui.ctx().data_mut(|d| d.insert_temp(x_id, x_resp.hovered()));
                                            if x_resp.on_hover_text("Close games list").clicked() && !busy {
                                                self.import_results.clear();
                                                self.import_err = None;
                                            }
                                        });
                                    });
                                    if let Some(err) = &self.import_err {
                                        ui.add_space(6.0);
                                        ui.label(RichText::new(err).size(14.0).color(Color32::from_rgb(235, 95, 90)));
                                    }
                                    ui.add_space(10.0);
                                    let mut chosen: Option<usize> = None;
                                    let searched_lc = self.import_user.trim().to_lowercase();
                                    let is_chesscom = self.import_tab == ImportTab::ChessCom;
                                    let mut last_date = String::new();
                                    ScrollArea::vertical().show(ui, |ui| {
                                        for (idx, item) in self.import_results.iter().enumerate() {
                                            let g = &item.game;
                                            let hdr = |k: &str| -> &str {
                                                g.headers
                                                    .iter()
                                                    .find(|(hk, _)| hk.eq_ignore_ascii_case(k))
                                                    .map(|(_, hv)| hv.trim())
                                                    .unwrap_or("")
                                            };
                                            let white_name = hdr("White");
                                            let black_name = hdr("Black");
                                            let white_elo = hdr("WhiteElo");
                                            let black_elo = hdr("BlackElo");
                                            let result = hdr("Result");
                                            let termination = hdr("Termination");
                                            let opening = hdr("Opening");
                                            let date_str = hdr("Date");

                                            // Group games under a Date header.
                                            if !date_str.is_empty() && date_str != last_date {
                                                if !last_date.is_empty() {
                                                    ui.add_space(6.0);
                                                }
                                                ui.label(
                                                    RichText::new(date_str)
                                                        .strong()
                                                        .size(13.5)
                                                        .color(Color32::from_rgb(185, 190, 198)),
                                                );
                                                ui.add_space(3.0);
                                                last_date = date_str.to_string();
                                            }

                                            let user_is_white = !searched_lc.is_empty() && white_name.to_lowercase() == searched_lc;
                                            let user_is_black = !searched_lc.is_empty() && black_name.to_lowercase() == searched_lc;

                                            let bar_col: Color32 = match result {
                                                "1-0" if user_is_white => Color32::from_rgb(108, 182, 74),
                                                "0-1" if user_is_black => Color32::from_rgb(108, 182, 74),
                                                "1-0" if user_is_black => Color32::from_rgb(214, 72, 68),
                                                "0-1" if user_is_white => Color32::from_rgb(214, 72, 68),
                                                "1/2-1/2" => Color32::from_rgb(148, 152, 160),
                                                _ => Color32::from_rgb(90, 92, 98),
                                            };

                                            let term_lc = termination.to_lowercase();
                                            let term_badge: Option<(&str, Color32)> = if term_lc.contains("checkmate") || term_lc.contains("won by checkmate") {
                                                Some(("Checkmate", Color32::from_rgb(230, 145, 44)))
                                            } else if term_lc.contains("resign") {
                                                Some(("Resign", Color32::from_rgb(180, 140, 100)))
                                            } else if term_lc.contains("time") || term_lc.contains("forfeit") {
                                                Some(("Time", Color32::from_rgb(92, 139, 176)))
                                            } else if term_lc.contains("stalemate") || term_lc.contains("repetition") || term_lc.contains("draw") {
                                                Some(("Draw", Color32::from_rgb(138, 142, 150)))
                                            } else {
                                                None
                                            };

                                            let w_label = if !white_elo.is_empty() {
                                                format!("{white_name} ({white_elo})")
                                            } else {
                                                white_name.to_string()
                                            };
                                            let b_label = if !black_elo.is_empty() {
                                                format!("{black_name} ({black_elo})")
                                            } else {
                                                black_name.to_string()
                                            };

                                            let resp = egui::Frame::new()
                                                .fill(PANEL_BG_DARK)
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(egui::Margin::symmetric(10, 8))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        // Vertical WIN / LOSS / DRAW bar on the left edge.
                                                        let (bar_r, _) = ui.allocate_exact_size(Vec2::new(5.0, 40.0), Sense::hover());
                                                        ui.painter().rect_filled(bar_r, CornerRadius::same(3), bar_col);
                                                        ui.add_space(6.0);

                                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                            if ui
                                                                .add(
                                                                    egui::Button::new(RichText::new("Review").strong().size(14.0).color(Color32::WHITE))
                                                                        .fill(ACCENT)
                                                                        .min_size(Vec2::new(82.0, 32.0)),
                                                                )
                                                                .clicked()
                                                            {
                                                                chosen = Some(idx);
                                                            }
                                                            ui.add_space(8.0);
                                                            let moves_n = (g.len() + 1) / 2;
                                                            let tc_raw = hdr("TimeControl");
                                                            let tc_short = if let Some((b, inc)) = tc_raw.split_once('+') {
                                                                if let Ok(sec) = b.parse::<u32>() {
                                                                    format!("{}+{inc}", sec / 60)
                                                                } else {
                                                                    tc_raw.to_string()
                                                                }
                                                            } else {
                                                                tc_raw.to_string()
                                                            };
                                                            for (pill_txt, pill_col) in [
                                                                (if moves_n > 0 { format!("{moves_n} moves") } else { String::new() }, Color32::from_rgb(155, 165, 175)),
                                                                (tc_short.clone(), Color32::from_rgb(130, 165, 195)),
                                                            ] {
                                                                if !pill_txt.is_empty() {
                                                                    egui::Frame::new()
                                                                        .fill(Color32::from_rgb(38, 37, 34))
                                                                        .corner_radius(CornerRadius::same(4))
                                                                        .inner_margin(egui::Margin::symmetric(7, 3))
                                                                        .show(ui, |ui| {
                                                                            ui.label(RichText::new(pill_txt).size(11.5).color(pill_col));
                                                                        });
                                                                }
                                                            }
                                                            ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                                                                // Single-line player header (never wraps).
                                                                ui.horizontal(|ui| {
                                                                    let (left_name, left_lbl, left_is_white, right_name, right_lbl, right_is_white) =
                                                                        if user_is_black {
                                                                            (black_name, &b_label, false, white_name, &w_label, true)
                                                                        } else {
                                                                            (white_name, &w_label, true, black_name, &b_label, false)
                                                                        };
                                                                    for (side_idx, (pname, plbl, is_w)) in [
                                                                        (left_name, left_lbl, left_is_white),
                                                                        (right_name, right_lbl, right_is_white),
                                                                    ]
                                                                    .iter()
                                                                    .enumerate()
                                                                    {
                                                                        if side_idx == 1 {
                                                                            ui.label(RichText::new("vs").size(12.5).color(TEXT_DIM));
                                                                        }
                                                                        if let Some(tex) = self.avatars.get(pname, is_chesscom) {
                                                                            ui.image((tex.id(), Vec2::splat(20.0)));
                                                                        } else {
                                                                            let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                                                                            let bg = if *is_w { Color32::from_rgb(80, 125, 175) } else { Color32::from_rgb(150, 80, 95) };
                                                                            ui.painter().circle_filled(r.center(), 9.0, bg);
                                                                            let ch = pname.chars().next().unwrap_or(if *is_w { 'W' } else { 'B' }).to_ascii_uppercase().to_string();
                                                                            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, ch, egui::FontId::proportional(11.0), Color32::WHITE);
                                                                        }
                                                                        let king_glyph = if *is_w { "♔" } else { "♚" };
                                                                        let king_col = if *is_w { Color32::from_rgb(245, 245, 240) } else { Color32::from_rgb(40, 40, 44) };
                                                                        ui.label(RichText::new(king_glyph).size(15.0).color(king_col));
                                                                        ui.add(egui::Label::new(RichText::new(*plbl).strong().size(13.5).color(Color32::WHITE)).truncate());
                                                                    }
                                                                });
                                                                ui.add_space(2.0);
                                                                // Single-line opening & termination (no ECO prefix, no date).
                                                                ui.horizontal(|ui| {
                                                                    if let Some((t_lbl, t_col)) = term_badge {
                                                                        ui.label(RichText::new(t_lbl).size(12.0).color(t_col));
                                                                    }
                                                                    if !opening.is_empty() {
                                                                        let op_txt = if term_badge.is_some() {
                                                                            format!("• {opening}")
                                                                        } else {
                                                                            opening.to_string()
                                                                        };
                                                                        ui.add(egui::Label::new(RichText::new(op_txt).size(12.0).color(Color32::from_rgb(175, 165, 145))).truncate());
                                                                    }
                                                                });
                                                            });
                                                        });
                                                    });
                                                })
                                                .response
                                                .interact(Sense::click());
                                            if resp.hovered() {
                                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                            }
                                            if resp.clicked() {
                                                chosen = Some(idx);
                                            }
                                            ui.add_space(6.0);
                                        }
                                        // Pagination: load older games until no more exist or max limit reached.
                                        ui.add_space(6.0);
                                        if !self.import_results.is_empty() && !self.import_user.trim().is_empty() {
                                            if self.import_no_more {
                                                ui.vertical_centered(|ui| {
                                                    ui.label(
                                                        RichText::new("Reached oldest available games.")
                                                            .small()
                                                            .color(TEXT_DIM),
                                                    );
                                                });
                                            } else {
                                                ui.vertical_centered(|ui| {
                                                    if ui
                                                        .add_enabled(
                                                            !busy,
                                                            egui::Button::new(
                                                                RichText::new(format!(
                                                                    "Load Older Games ({} loaded)",
                                                                    self.import_results.len()
                                                                ))
                                                                .strong()
                                                                .color(Color32::WHITE),
                                                            )
                                                            .fill(Color32::from_rgb(56, 110, 175))
                                                            .min_size(Vec2::new(220.0, 34.0)),
                                                        )
                                                        .clicked()
                                                    {
                                                        let next_lim = (self.import_limit + 20).min(200);
                                                        self.import_limit = next_lim;
                                                        let is_li = self.import_tab == ImportTab::Lichess;
                                                        let user = self.import_user.trim().to_string();
                                                        let (tx, rx) = mpsc::channel();
                                                        std::thread::spawn(move || {
                                                            let res = if is_li {
                                                                lichess::fetch_user_games(&user, next_lim)
                                                            } else {
                                                                chesscom::fetch_user_games(&user, next_lim)
                                                            };
                                                            let _ = tx.send(res);
                                                        });
                                                        self.import_rx = Some(rx);
                                                    }
                                                });
                                            }
                                            ui.add_space(8.0);
                                        }
                                    });
                                    if let Some(idx) = chosen {
                                        let g = self.import_results[idx].game.clone();
                                        self.play_vs_engine = None;
                                        self.set_analysis_mode(false);
                                        let searched = self.import_user.trim().to_lowercase();
                                        let flip_to_black = !searched.is_empty()
                                            && g.headers
                                                .iter()
                                                .any(|(k, v)| k.eq_ignore_ascii_case("Black") && v.trim().to_lowercase() == searched);
                                        self.load_game(g);
                                        self.flipped = flip_to_black;
                                        self.screen = Screen::Workspace;
                                        self.start_review();
                                    }
                                });
                        });
                    }
                });
            });

        if let Some((is_li, user)) = quick_fetch {
            self.recent_users.push(is_li, &user);
            self.import_tab = if is_li { ImportTab::Lichess } else { ImportTab::ChessCom };
            self.import_user = user.clone();
            self.import_results.clear();
            self.import_limit = 20;
            self.import_no_more = false;
            self.import_err = None;
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let res = if is_li {
                    lichess::fetch_user_games(&user, 20)
                } else {
                    chesscom::fetch_user_games(&user, 20)
                };
                let _ = tx.send(res);
            });
            self.import_rx = Some(rx);
        }
    }

    fn draw_import_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_import;
        let win_resp = egui::Window::new("Import Game")
            .open(&mut open)
            .resizable(true)
            .default_width(600.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.import_tab, ImportTab::Lichess, "Lichess User");
                    ui.selectable_value(&mut self.import_tab, ImportTab::ChessCom, "Chess.com User");
                    ui.selectable_value(&mut self.import_tab, ImportTab::PgnOrUrl, "URL / PGN");
                });
                ui.separator();
                let busy = self.import_rx.is_some();

                match self.import_tab {
                    ImportTab::Lichess | ImportTab::ChessCom => {
                        let is_lichess = self.import_tab == ImportTab::Lichess;
                        let mut trigger_fetch: Option<String> = None;
                        ui.horizontal(|ui| {
                            ui.label("Username:");
                            let u_preview = self.import_user.trim().to_string();
                            if !u_preview.is_empty() {
                                if let Some(tex) = self.avatars.get(&u_preview, !is_lichess) {
                                    ui.image((tex.id(), Vec2::splat(20.0)));
                                }
                            }
                            let resp = ui.text_edit_singleline(&mut self.import_user);
                            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                            if (ui.add_enabled(!busy, egui::Button::new("Fetch Recent")).clicked() || enter) && !busy {
                                trigger_fetch = Some(self.import_user.clone());
                            }
                            let u = self.import_user.trim().to_string();
                            if !u.is_empty() {
                                let mut starred = StarredUsers::load();
                                let is_starred = starred.is_starred(is_lichess, &u);
                                let lbl = if is_starred { "★ Starred" } else { "☆ Star" };
                                if ui.button(lbl).on_hover_text("Pin this player for this platform in Review Game menu").clicked() {
                                    starred.toggle(is_lichess, &u);
                                }
                            }
                        });
                        let recents = if is_lichess {
                            self.recent_users.lichess.clone()
                        } else {
                            self.recent_users.chesscom.clone()
                        };
                        if !recents.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Recent:").small().color(TEXT_DIM));
                                for name in recents {
                                    let btn = if let Some(tex) = self.avatars.get(&name, !is_lichess) {
                                        egui::Button::image_and_text((tex.id(), Vec2::splat(16.0)), RichText::new(&name).small())
                                    } else {
                                        egui::Button::new(RichText::new(&name).small())
                                    };
                                    if ui.add_enabled(!busy, btn).clicked() {
                                        self.import_user = name.clone();
                                        trigger_fetch = Some(name);
                                    }
                                }
                            });
                        }
                        if let Some(user) = trigger_fetch {
                            self.recent_users.push(is_lichess, &user);
                            let (tx, rx) = mpsc::channel();
                            std::thread::spawn(move || {
                                let r = if is_lichess {
                                    lichess::fetch_user_games(&user, 20)
                                } else {
                                    chesscom::fetch_user_games(&user, 20)
                                };
                                let _ = tx.send(r);
                            });
                            self.import_rx = Some(rx);
                            self.import_err = None;
                        }
                    }
                    ImportTab::PgnOrUrl => {
                        ui.label("Paste Lichess game URL, game ID, or PGN:");
                        ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut self.import_pgn)
                                    .desired_rows(6)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                        if ui.add_enabled(!busy, egui::Button::new("Load")).clicked() {
                            let input = self.import_pgn.clone();
                            let (tx, rx) = mpsc::channel();
                            std::thread::spawn(move || {
                                let _ = tx.send(import_url_or_pgn(&input));
                            });
                            self.import_rx = Some(rx);
                            self.import_err = None;
                        }
                    }
                }

                if busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Fetching...");
                    });
                }
                if let Some(e) = &self.import_err {
                    ui.label(RichText::new(e).color(Color32::LIGHT_RED));
                }

                if !self.import_results.is_empty() {
                    ui.separator();
                    let mut chosen = None;
                    ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                        for (idx, item) in self.import_results.iter().enumerate() {
                            let w = item.game.player(Color::White);
                            let b = item.game.player(Color::Black);
                            let we = item.game.elo(Color::White).unwrap_or_else(|| "?".into());
                            let be = item.game.elo(Color::Black).unwrap_or_else(|| "?".into());
                            let res = item.game.result();
                            let try_cc = item.game.source == rukh::game::GameSource::ChessCom;

                            let frame_resp = egui::Frame::new()
                                .fill(PANEL_BG_DARK)
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(8.0)
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        if let Some(tex) = self.avatars.get(&w, try_cc) {
                                            ui.image((tex.id(), Vec2::splat(24.0)));
                                        }
                                        ui.label(RichText::new(format!("{w} ({we})")).strong().size(13.5).color(Color32::WHITE));
                                        ui.label(RichText::new("vs").small().color(TEXT_DIM));
                                        if let Some(tex) = self.avatars.get(&b, try_cc) {
                                            ui.image((tex.id(), Vec2::splat(24.0)));
                                        }
                                        ui.label(RichText::new(format!("{b} ({be})")).strong().size(13.5).color(Color32::WHITE));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let searched = self.import_user.trim().to_lowercase();
                                            let is_w = !searched.is_empty() && w.trim().to_lowercase() == searched;
                                            let is_b = !searched.is_empty() && b.trim().to_lowercase() == searched;
                                            let (res_label, res_color) = if res == "1/2-1/2" {
                                                ("Draw", Color32::from_rgb(190, 190, 190))
                                            } else if (is_w && res == "1-0") || (is_b && res == "0-1") {
                                                ("Win", ACCENT)
                                            } else if (is_w && res == "0-1") || (is_b && res == "1-0") {
                                                ("Loss", Color32::from_rgb(235, 95, 95))
                                            } else {
                                                (res.as_str(), ACCENT)
                                            };
                                            ui.label(RichText::new(res_label).strong().size(13.5).color(res_color));

                                            let term_raw = item
                                                .game
                                                .headers
                                                .iter()
                                                .find(|(k, _)| k.eq_ignore_ascii_case("Termination"))
                                                .map(|(_, v)| v.to_lowercase())
                                                .unwrap_or_default();
                                            let term_badge = if term_raw.contains("resign") {
                                                Some(("Resigned", Color32::from_rgb(225, 165, 80)))
                                            } else if term_raw.contains("time") || term_raw.contains("forfeit") {
                                                Some(("Timeout", Color32::from_rgb(225, 120, 90)))
                                            } else if term_raw.contains("abandon") || term_raw.contains("disconnect") {
                                                Some(("Disconnected", Color32::from_rgb(200, 120, 195)))
                                            } else if term_raw.contains("checkmate") {
                                                Some(("Checkmate", ACCENT))
                                            } else if term_raw.contains("agreement") {
                                                Some(("Agreement", Color32::from_rgb(150, 185, 220)))
                                            } else if term_raw.contains("stalemate") {
                                                Some(("Stalemate", Color32::from_rgb(175, 175, 175)))
                                            } else if term_raw.contains("repetition") {
                                                Some(("Repetition", Color32::from_rgb(175, 175, 175)))
                                            } else if term_raw.contains("insufficient") {
                                                Some(("Insufficient", Color32::from_rgb(175, 175, 175)))
                                            } else {
                                                None
                                            };
                                            if let Some((t_lbl, t_col)) = term_badge {
                                                egui::Frame::new()
                                                    .fill(Color32::from_rgba_unmultiplied(t_col.r(), t_col.g(), t_col.b(), 36))
                                                    .stroke(egui::Stroke::new(1.0_f32, t_col))
                                                    .corner_radius(CornerRadius::same(4))
                                                    .inner_margin(egui::Margin::symmetric(6, 2))
                                                    .show(ui, |ui| {
                                                        ui.label(RichText::new(t_lbl).small().color(t_col));
                                                    });
                                            }
                                        });
                                    });
                                    ui.label(RichText::new(&item.subtitle).small().color(TEXT_DIM));
                                })
                                .response
                                .interact(Sense::click());
                            if frame_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if frame_resp.clicked() {
                                chosen = Some(idx);
                            }
                            ui.add_space(4.0);
                        }
                    });
                    if let Some(idx) = chosen {
                        let g = self.import_results[idx].game.clone();
                        self.play_vs_engine = None;
                        self.set_analysis_mode(false);
                        let searched = self.import_user.trim().to_lowercase();
                        let flip_to_black = !searched.is_empty()
                            && g.headers
                                .iter()
                                .any(|(k, v)| k.eq_ignore_ascii_case("Black") && v.trim().to_lowercase() == searched);
                        self.load_game(g);
                        self.flipped = flip_to_black;
                        self.screen = Screen::Workspace;
                        self.show_import = false;
                        self.start_review();
                    }
                }
            });
        if !open || win_resp.map(|r| clicked_outside_rect(ctx, "import", r.response.rect)).unwrap_or(false) {
            self.show_import = false;
        }
    }

    fn draw_history_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_history;
        let mut load_pgn: Option<String> = None;
        let mut delete_id: Option<u64> = None;
        let win_resp = egui::Window::new("Reviewed Games History")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(680.0)
            .show(ctx, |ui| {
                if self.review_history.entries.is_empty() {
                    ui.label(RichText::new("No reviewed games saved yet.").color(TEXT_DIM));
                    return;
                }
                ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for e in &self.review_history.entries {
                        egui::Frame::new()
                            .fill(PANEL_BG_DARK)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(10.0)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{} vs {}", e.white, e.black))
                                            .strong()
                                            .size(14.0)
                                            .color(Color32::WHITE),
                                    );
                                    ui.label(RichText::new(&e.result).strong().color(ACCENT));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.small_button("Delete").clicked() {
                                            delete_id = Some(e.id);
                                        }
                                        if ui.button(RichText::new("Open").strong().color(Color32::WHITE)).clicked() {
                                            load_pgn = Some(e.pgn.clone());
                                        }
                                    });
                                });
                                ui.label(
                                    RichText::new(format!(
                                        "Engine: {}  |  Date: {}  |  W: {:.1}% (ACPL {:.1})  |  B: {:.1}% (ACPL {:.1})",
                                        e.engine, e.date, e.white_stats.accuracy, e.white_stats.acpl,
                                        e.black_stats.accuracy, e.black_stats.acpl
                                    ))
                                    .small()
                                    .color(TEXT_DIM),
                                );
                                if !e.opening.is_empty() {
                                    ui.label(RichText::new(&e.opening).small().color(Color32::from_rgb(160, 190, 220)));
                                }
                            });
                        ui.add_space(6.0);
                    }
                });
            });
        if let Some(id) = delete_id {
            self.review_history.remove_by_id(id);
        }
        if let Some(pgn) = load_pgn {
            if let Some(first) = rukh::pgn::parse_pgn(&pgn).first() {
                if let Ok(g) = GameRecord::from_pgn(first, rukh::game::GameSource::Pgn) {
                    self.play_vs_engine = None;
                    self.engine_match = None;
                    self.resign_armed = false;
                    self.right_tab = RightTab::Moves;
                    self.set_analysis_mode(false);
                    self.load_game(g);
                    self.screen = Screen::Workspace;
                    self.show_history = false;
                }
            }
        }
        if !open || win_resp.map(|r| clicked_outside_rect(ctx, "history", r.response.rect)).unwrap_or(false) {
            self.show_history = false;
        }
    }

    fn draw_internet_prompt_modal(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("internet_prompt_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
                ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(150));
            });

        egui::Window::new("Internet Access")
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Rukh reviews games 100% locally on your device.")
                        .strong()
                        .size(15.5)
                        .color(Color32::WHITE),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Internet is only used to fetch Chess.com / Lichess games, player avatars, and opening books. If you decline, online search options will be hidden. You can re-enable internet anytime in Settings.",
                    )
                    .size(13.5)
                    .color(TEXT_DIM),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Allow Internet").strong().size(14.0).color(Color32::WHITE))
                                .fill(ACCENT)
                                .min_size(Vec2::new(190.0, 38.0)),
                        )
                        .clicked()
                    {
                        self.online_enabled = true;
                        self.show_internet_prompt = false;
                        InternetPref { asked: true, online_enabled: true }.save();
                        self.status_msg = Some("Internet features enabled.".into());
                    }
                    ui.add_space(8.0);
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Stay Offline").strong().size(14.0).color(Color32::WHITE))
                                .fill(Color32::from_rgb(78, 76, 72))
                                .min_size(Vec2::new(190.0, 38.0)),
                        )
                        .clicked()
                    {
                        self.online_enabled = false;
                        self.show_internet_prompt = false;
                        InternetPref { asked: true, online_enabled: false }.save();
                        self.status_msg = Some("Offline mode enabled. Online features hidden.".into());
                    }
                });
                ui.add_space(4.0);
            });
    }

    fn draw_feedback_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_feedback;
        let win_resp = egui::Window::new("Send Feedback")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(420.0, 260.0))
            .show(ctx, |ui| {
                ui.add_space(4.0);
                if !self.online_enabled {
                    ui.label(
                        RichText::new("Internet access is currently disabled.")
                            .strong()
                            .color(Color32::from_rgb(235, 175, 75)),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Enable Internet in Settings > Online to send feedback directly from the app.")
                            .small()
                            .color(TEXT_DIM),
                    );
                    ui.add_space(10.0);
                    if ui.button("Open Online Settings").clicked() {
                        self.show_feedback = false;
                        self.show_settings = true;
                        self.settings_tab = 4;
                    }
                    return;
                }
                ui.label(
                    RichText::new("Share a bug report or suggestion. No account needed.")
                        .small()
                        .color(TEXT_DIM),
                );
                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::multiline(&mut self.feedback_text)
                        .desired_rows(5)
                        .desired_width(f32::INFINITY)
                        .hint_text("Write your feedback here..."),
                );
                ui.add_space(8.0);
                let busy = self.feedback_rx.is_some();
                let msg = self.feedback_text.trim().to_string();
                let can_send = !busy && msg.len() >= 3;
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            can_send,
                            egui::Button::new(
                                RichText::new(if busy { "Sending..." } else { "Send Feedback" })
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(Color32::from_rgb(43, 90, 145))
                            .min_size(Vec2::new(130.0, 30.0)),
                        )
                        .clicked()
                    {
                        let endpoint = std::fs::read_to_string(self.data_dir.join("assets/feedback_config.json"))
                            .ok()
                            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                            .and_then(|v| v.get("endpoint").and_then(|e| e.as_str()).map(|s| s.trim().to_string()))
                            .unwrap_or_default();
                        if endpoint.is_empty() {
                            self.feedback_status = Some("Feedback endpoint not configured yet (assets/feedback_config.json).".into());
                        } else {
                            let (tx, rx) = mpsc::channel();
                            self.feedback_rx = Some(rx);
                            self.feedback_status = None;
                            std::thread::spawn(move || {
                                let payload = serde_json::json!({
                                    "message": msg,
                                    "version": "v0.3.0",
                                });
                                let res = ureq::post(&endpoint)
                                    .set("Content-Type", "application/json")
                                    .send_json(payload)
                                    .map(|_| ())
                                    .map_err(|e| e.to_string());
                                let _ = tx.send(res);
                            });
                        }
                    }
                    if let Some(status) = &self.feedback_status {
                        ui.label(RichText::new(status).small().color(TEXT_DIM));
                    }
                });
            });
        let outside = win_resp
            .as_ref()
            .is_some_and(|r| clicked_outside_rect(ctx, "feedback_modal_outside", r.response.rect));
        if outside {
            open = false;
        }
        self.show_feedback = open;
    }

    fn draw_settings_modal(&mut self, ctx: &egui::Context) {
        let mut open = self.show_settings;
        const TABS: [&str; 5] = ["Appearance", "Engine", "Controls", "AI Coach", "Online"];
        let win_resp = egui::Window::new("Settings")
            .open(&mut open)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(720.0)
            .show(ctx, |ui| {
                // Horizontal animated tab bar.
                let mut tab_changed = false;
                ui.horizontal(|ui| {
                    for (i, label) in TABS.iter().enumerate() {
                        let active = self.settings_tab == i;
                        let bg = if active { ACCENT } else { PANEL_BG_DARK };
                        let fg = if active { Color32::WHITE } else { TEXT_DIM };
                        let resp = ui.add(
                            egui::Button::new(RichText::new(*label).strong().size(13.5).color(fg))
                                .fill(bg)
                                .corner_radius(CornerRadius::same(7))
                                .min_size(Vec2::new(124.0, 34.0)),
                        );
                        if resp.clicked() && !active {
                            self.settings_tab = i;
                            tab_changed = true;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Feedback").strong().size(12.5).color(Color32::WHITE))
                                    .fill(Color32::from_rgb(43, 90, 145))
                                    .corner_radius(CornerRadius::same(7))
                                    .min_size(Vec2::new(82.0, 34.0)),
                            )
                            .on_hover_text("Send feedback directly from the app")
                            .clicked()
                        {
                            self.show_feedback = true;
                        }
                    });
                });
                ui.add_space(6.0);
                let anim_id = egui::Id::new("settings_tab_anim");
                let mut anim_t = ctx.data_mut(|d| d.get_temp::<f32>(anim_id).unwrap_or(1.0));
                if tab_changed {
                    anim_t = 0.0;
                }
                let dt = ctx.input(|i| i.unstable_dt).clamp(0.001, 0.05);
                if anim_t < 1.0 {
                    anim_t = (anim_t + dt * 6.5).min(1.0);
                    ctx.request_repaint();
                }
                ctx.data_mut(|d| d.insert_temp(anim_id, anim_t));
                ui.separator();
                ui.add_space(6.0);

                egui::Frame::new()
                    .fill(PANEL_BG_DARK)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(16.0)
                    .show(ui, |ui| {
                        ui.set_min_size(Vec2::new(ui.available_width(), 260.0));
                        ui.add_space((1.0 - anim_t) * 8.0);
                        match self.settings_tab {
                            0 => {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(300.0);
                                        ui.label(RichText::new("Board Theme").strong().size(14.5).color(Color32::WHITE));
                                        ui.add_space(4.0);
                                        egui::ComboBox::from_id_salt("theme_box")
                                            .selected_text(&self.theme_name)
                                            .show_ui(ui, |ui| {
                                                for t in THEMES {
                                                    ui.selectable_value(&mut self.theme_name, t.name.to_string(), t.name);
                                                }
                                            });
                                    });
                                    ui.add_space(20.0);
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new("Piece Set").strong().size(14.5).color(Color32::WHITE));
                                        ui.add_space(4.0);
                                        let mut new_set = self.atlas.current_set.clone();
                                        egui::ComboBox::from_id_salt("piece_set_box")
                                            .selected_text(&new_set)
                                            .show_ui(ui, |ui| {
                                                for &s in PIECE_SETS {
                                                    ui.selectable_value(&mut new_set, s.to_string(), s);
                                                }
                                            });
                                        if new_set != self.atlas.current_set {
                                            self.atlas.load_or_fetch(&new_set);
                                        }
                                    });
                                });
                            }
                            1 => {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(290.0);
                                        ui.label(RichText::new("Active Engine").strong().size(14.5).color(Color32::WHITE));
                                        ui.add_space(4.0);
                                        let mut picked = self.engine_choice.clone();
                                        egui::ComboBox::from_id_salt("engine_box")
                                            .selected_text(picked.label())
                                            .show_ui(ui, |ui| {
                                                for c in &self.available_engines {
                                                    ui.selectable_value(&mut picked, c.clone(), c.label());
                                                }
                                            });
                                        if picked != self.engine_choice {
                                            self.switch_engine(picked);
                                        }
                                        ui.add_space(4.0);
                                        ui.label(RichText::new(stockfish_dl::engine_description(&self.engine_choice)).small().color(TEXT_DIM));
                                        ui.add_space(12.0);
                                        ui.add(egui::Slider::new(&mut self.review_depth, 6..=22).text("Review depth"));
                                        let max_w = self.hw.logical_cores.max(1);
                                        ui.add(egui::Slider::new(&mut self.review_workers, 1..=max_w).text("Parallel workers"));
                                        if ui.add(egui::Slider::new(&mut self.multipv, 1..=5).text("Live lines")).changed() {
                                            self.trigger_live();
                                        }
                                    });
                                    ui.add_space(16.0);
                                    ui.vertical(|ui| {
                                        ui.label(RichText::new("Download More Engines").strong().size(14.5).color(Color32::WHITE));
                                        ui.add_space(4.0);
                                        let sf_busy = self.sf_dl_rx.is_some();
                                        ScrollArea::vertical()
                                            .id_salt("engine_catalog_scroll")
                                            .max_height(210.0)
                                            .show(ui, |ui| {
                                                for entry in stockfish_dl::ENGINE_CATALOG {
                                                    egui::Frame::new()
                                                        .fill(PANEL_BG)
                                                        .corner_radius(CornerRadius::same(6))
                                                        .inner_margin(6.0)
                                                        .show(ui, |ui| {
                                                            ui.horizontal(|ui| {
                                                                ui.label(RichText::new(entry.name).strong().size(12.5));
                                                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                                    if ui
                                                                        .add_enabled(
                                                                            !sf_busy && self.online_enabled,
                                                                            egui::Button::new("Download"),
                                                                        )
                                                                        .clicked()
                                                                    {
                                                                        let hw = self.hw.clone();
                                                                        let engines_dir = self.data_dir.join("engines");
                                                                        let (tx, rx) = mpsc::channel();
                                                                        let entry_ref = entry;
                                                                        std::thread::spawn(move || {
                                                                            let _ = tx.send(stockfish_dl::download_catalog_engine(
                                                                                entry_ref,
                                                                                &engines_dir,
                                                                                &hw,
                                                                            ));
                                                                        });
                                                                        self.sf_dl_rx = Some(rx);
                                                                        self.sf_dl_status = Some(format!("Downloading {}...", entry.name));
                                                                    }
                                                                });
                                                            });
                                                        });
                                                    ui.add_space(4.0);
                                                }
                                            });
                                        if let Some(s) = &self.sf_dl_status {
                                            ui.label(RichText::new(s).small().color(ACCENT));
                                        }
                                    });
                                });
                            }
                            2 => {
                                ui.label(RichText::new("Board & Move Controls").strong().size(14.5).color(Color32::WHITE));
                                ui.add_space(8.0);
                                ui.checkbox(&mut self.hold_and_release, "Enable Hold & Release (Drag & Drop)");
                                ui.add_space(4.0);
                                ui.checkbox(&mut self.allow_premove, "Enable Premove (play ahead on opponent turn)");
                                if self.allow_premove {
                                    ui.add_space(4.0);
                                    ui.checkbox(&mut self.allow_multipremove, "Enable Multi-Premove (queue multiple moves)");
                                }
                            }
                            3 => {
                                ui.label(RichText::new("AI Coach (Groq API)").strong().size(14.5).color(Color32::WHITE));
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label("API Key:");
                                    ui.add(egui::TextEdit::singleline(&mut self.ai_cfg.api_key).password(true).desired_width(320.0));
                                });
                                ui.add_space(6.0);
                                egui::ComboBox::from_id_salt("groq_model_box")
                                    .selected_text(&self.ai_cfg.model)
                                    .show_ui(ui, |ui| {
                                        for &m in GROQ_MODELS {
                                            ui.selectable_value(&mut self.ai_cfg.model, m.to_string(), m);
                                        }
                                    });
                                ui.add_space(10.0);
                                if ui.add(egui::Button::new("Save AI Settings").fill(ACCENT)).clicked() {
                                    self.ai_cfg.save();
                                    self.status_msg = Some("Groq AI settings saved".into());
                                }
                            }
                            _ => {
                                ui.label(RichText::new("Online & Privacy").strong().size(14.5).color(Color32::WHITE));
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("Game review and engine analysis run 100% locally on your device. Internet is only used to fetch Chess.com / Lichess games, avatars, opening books, and engine downloads.")
                                        .size(13.5)
                                        .color(TEXT_DIM),
                                );
                                ui.add_space(12.0);
                                let status_txt = if self.online_enabled {
                                    "Status: Internet Features ENABLED"
                                } else {
                                    "Status: OFFLINE MODE (Online search hidden)"
                                };
                                let status_col = if self.online_enabled { ACCENT } else { Color32::from_rgb(230, 185, 85) };
                                ui.label(RichText::new(status_txt).strong().color(status_col));
                                ui.add_space(10.0);
                                let btn_lbl = if self.online_enabled {
                                    "Switch to Offline Mode"
                                } else {
                                    "Reconnect Internet Features"
                                };
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(btn_lbl).strong().color(Color32::WHITE))
                                            .fill(if self.online_enabled {
                                                Color32::from_rgb(130, 68, 62)
                                            } else {
                                                ACCENT
                                            })
                                            .min_size(Vec2::new(220.0, 36.0)),
                                    )
                                    .clicked()
                                {
                                    self.online_enabled = !self.online_enabled;
                                    InternetPref {
                                        asked: true,
                                        online_enabled: self.online_enabled,
                                    }
                                    .save();
                                    self.status_msg = Some(if self.online_enabled {
                                        "Internet features enabled.".into()
                                    } else {
                                        "Offline mode enabled.".into()
                                    });
                                }
                            }
                        }
                    });
                let _ = &self.data_dir;
            });
        if !open || win_resp.map(|r| clicked_outside_rect(ctx, "settings", r.response.rect)).unwrap_or(false) {
            self.show_settings = false;
        }
    }
}

fn clock_for_color(game: &GameRecord, color: Color, ply: usize) -> Option<f32> {
    let mut last: Option<f32> = None;
    for i in 0..ply.min(game.len()) {
        if game.positions[i].turn() == color {
            if let Some(c) = game.clocks.get(i).copied().flatten() {
                last = Some(c);
            }
        }
    }
    last.or_else(|| game.initial_clock())
}

fn format_clock(secs: f32) -> String {
    let s = secs.max(0.0).round() as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn draw_player_bar(
    ui: &mut Ui,
    game: &GameRecord,
    color: Color,
    review: &GameReview,
    ply: usize,
    avatars: &mut AvatarCache,
    online_enabled: bool,
    replay_deduct: Option<(Color, f32)>,
) {
    ui.horizontal(|ui| {
        let name = game.player(color);
        let try_cc = online_enabled && game.source == rukh::game::GameSource::ChessCom;
        if let Some(tex) = avatars.get(&name, try_cc) {
            ui.image((tex.id(), Vec2::splat(24.0)));
        } else {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
            let hash = name.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
            let bg = if color == Color::White {
                Color32::from_rgb(70 + (hash % 80) as u8, 120 + ((hash >> 3) % 70) as u8, 175)
            } else {
                Color32::from_rgb(130 + (hash % 60) as u8, 75 + ((hash >> 3) % 50) as u8, 95)
            };
            ui.painter().circle_filled(r.center(), 11.0, bg);
            let ch = name.chars().next().unwrap_or('?').to_ascii_uppercase().to_string();
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                ch,
                egui::FontId::proportional(13.0),
                Color32::WHITE,
            );
        }

        ui.label(RichText::new(&name).strong().size(14.0));
        if let Some(elo) = game.elo(color) {
            ui.label(RichText::new(format!("({elo})")).small().color(TEXT_DIM));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(mut clk) = clock_for_color(game, color, ply) {
                if let Some((turn_col, deduct)) = replay_deduct {
                    if turn_col == color {
                        clk = (clk - deduct).max(0.0);
                    }
                }
                let low = clk < 30.0;
                egui::Frame::new()
                    .fill(if low { Color32::from_rgb(155, 50, 45) } else { Color32::from_rgb(48, 46, 42) })
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(egui::Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.label(RichText::new(format_clock(clk)).strong().size(13.0).color(Color32::WHITE));
                    });
            }
            let acc = if color == Color::White { review.white.accuracy } else { review.black.accuracy };
            if acc > 0.0 {
                ui.label(RichText::new(format!("{acc:.1}%")).strong().color(ACCENT));
            }
        });
    });
}

fn export_annotated_pgn(game: &GameRecord, review: &GameReview) -> String {
    let mut out = String::new();
    for (k, v) in &game.headers {
        out.push_str(&format!("[{} \"{}\"]\n", k, rukh::pgn::escape(v)));
    }
    if game.headers.is_empty() {
        out.push_str("[Event \"Rukh Review\"]\n[Result \"*\"]\n");
    }
    out.push('\n');
    let start = &game.positions[0];
    let mut fullmove = u32::from(start.fullmoves());
    let mut white = start.turn() == Color::White;
    for (i, san) in game.sans.iter().enumerate() {
        if white {
            out.push_str(&format!("{fullmove}. "));
        } else if i == 0 {
            out.push_str(&format!("{fullmove}... "));
        }
        out.push_str(san);
        if let Some(ev) = review.moves.get(i).and_then(|o| o.as_ref()) {
            if matches!(ev.class, MoveClass::Brilliant | MoveClass::Great | MoveClass::Inaccuracy | MoveClass::Mistake | MoveClass::Blunder) {
                out.push_str(ev.class.glyph());
            }
            if ev.class.is_bad() && !ev.best_san.is_empty() {
                out.push_str(&format!(" {{ Best: {} }}", ev.best_san));
            }
        }
        out.push(' ');
        if !white {
            fullmove += 1;
        }
        white = !white;
    }
    out.push_str(&game.result());
    out.push('\n');
    out
}

fn draw_eval_graph(ui: &mut Ui, game: &GameRecord, review: &GameReview, cur_ply: usize) -> Option<usize> {
    let w = ui.available_width();
    let h = 68.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let p = ui.painter_at(rect);

    p.rect_filled(rect, CornerRadius::same(4), PANEL_BG_DARK);
    let mid_y = rect.center().y;
    p.line_segment(
        [Pos2::new(rect.left(), mid_y), Pos2::new(rect.right(), mid_y)],
        Stroke::new(1.0_f32, Color32::from_gray(75)),
    );

    let n = game.len().max(1);
    let mut pts = Vec::new();
    for i in 0..=game.len() {
        let x = rect.left() + (i as f32 / n as f32) * rect.width();
        let frac = review
            .white_score_at(game, i)
            .map(|s| s.win_percent() / 100.0)
            .unwrap_or(0.5) as f32;
        let y = rect.bottom() - frac * rect.height();
        pts.push(Pos2::new(x, y));
    }
    if pts.len() >= 2 {
        p.add(egui::Shape::line(pts.clone(), Stroke::new(1.6_f32, ACCENT)));
    }
    // Current ply cursor.
    let cx = rect.left() + (cur_ply as f32 / n as f32) * rect.width();
    p.line_segment(
        [Pos2::new(cx, rect.top()), Pos2::new(cx, rect.bottom())],
        Stroke::new(1.5_f32, Color32::from_rgb(245, 210, 70)),
    );

    if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let frac = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            return Some((frac * game.len() as f32).round() as usize);
        }
    }
    None
}

fn engine_est_elo(choice: &EngineChoice) -> &'static str {
    match choice {
        EngineChoice::Lite => "1950",
        EngineChoice::Pro => "2850+",
        EngineChoice::Uci(p) => {
            let n = p.file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            if n.contains("stockfish") {
                "3550"
            } else if n.contains("berserk") {
                "3450"
            } else if n.contains("koivisto") {
                "3400"
            } else if n.contains("rubichess") {
                "3350"
            } else {
                "2800"
            }
        }
    }
}

fn simulate_full_engine_match(cfg: &EngineMatchConfig) -> GameRecord {
    let mut g = GameRecord::default();
    g.headers = vec![
        ("Event".into(), "Engine vs Engine (Simulated)".into()),
        ("White".into(), cfg.white.label()),
        ("Black".into(), cfg.black.label()),
        ("WhiteElo".into(), engine_est_elo(&cfg.white).into()),
        ("BlackElo".into(), engine_est_elo(&cfg.black).into()),
    ];
    let mut w_eng = cfg.white.create(1, 32).ok();
    let mut b_eng = cfg.black.create(1, 32).ok();
    let stop = std::sync::atomic::AtomicBool::new(false);
    for ply in 0..160 {
        let pos = &g.positions[ply];
        if pos.is_game_over() {
            break;
        }
        let (eng_opt, depth, ms) = if pos.turn() == Color::White {
            (&mut w_eng, cfg.white_depth, cfg.white_ms)
        } else {
            (&mut b_eng, cfg.black_depth, cfg.black_ms)
        };
        let Some(eng) = eng_opt else { break };
        let hist = g.history_before(ply);
        let mv = eng
            .analyze(pos, &hist, &Limits::depth(depth).with_movetime(ms), 1, &stop, &mut |_| {})
            .ok()
            .and_then(|lines| lines.into_iter().next())
            .and_then(|l| l.pv.into_iter().next());
        if let Some(m) = mv {
            g.push_move(m);
        } else {
            break;
        }
    }
    let res = match g.positions.last().and_then(|p| p.outcome()) {
        Some(shakmaty::Outcome::Decisive { winner: Color::White }) => "1-0",
        Some(shakmaty::Outcome::Decisive { winner: Color::Black }) => "0-1",
        Some(shakmaty::Outcome::Draw) => "1/2-1/2",
        None => "*",
    };
    g.headers.push(("Result".into(), res.into()));
    g
}

fn format_pv(start: &Chess, pv: &[Move], max_moves: usize) -> String {
    let mut pos = start.clone();
    let mut out = Vec::new();
    for m in pv.iter().take(max_moves) {
        let san = San::from_move(&pos, m);
        let full = u32::from(pos.fullmoves());
        if pos.turn() == Color::White {
            out.push(format!("{full}. {san}"));
        } else if out.is_empty() {
            out.push(format!("{full}... {san}"));
        } else {
            out.push(san.to_string());
        }
        pos.play_unchecked(m);
    }
    out.join(" ")
}

fn setup_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "SpaceGrotesk".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/app_font.ttf"))),
    );
    if let Some(vec) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        vec.insert(0, "SpaceGrotesk".to_owned());
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.window_fill = PANEL_BG;
    style.visuals.panel_fill = PANEL_BG;
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
    style.visuals.widgets.active.corner_radius = CornerRadius::same(6);
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    ctx.set_style(style);
}

#[allow(clippy::too_many_arguments)]
fn clicked_outside_rect(ctx: &egui::Context, id: &str, rect: egui::Rect) -> bool {
    let cur = ctx.cumulative_pass_nr();
    let frame_id = egui::Id::new(("modal_last_frame", id));
    let last = ctx.data_mut(|d| {
        let prev = d.get_temp::<u64>(frame_id).unwrap_or(0);
        d.insert_temp(frame_id, cur);
        prev
    });
    // Ignore the click that opened the window on its very first frame.
    if cur == 0 || last + 1 != cur {
        return false;
    }
    if ctx.memory(|m| m.any_popup_open()) {
        return false;
    }
    ctx.input(|i| {
        i.pointer.primary_clicked()
            && i.pointer
                .interact_pos()
                .map(|p| !rect.contains(p))
                .unwrap_or(false)
    })
}

fn draw_home_trigger_card(
    ui: &mut Ui,
    ctx: &egui::Context,
    idx: usize,
    size: Vec2,
    title: &str,
    subtitle: &str,
    icon: Option<egui::TextureId>,
    accent: Color32,
    active: bool,
) -> egui::Rect {
    let (rect, _resp) = ui.allocate_exact_size(size, Sense::hover());
    let t = ctx.animate_bool_with_time(egui::Id::new(("home_card_lift", idx)), active, 0.18);
    if t > 0.004 && t < 0.996 {
        ctx.request_repaint();
    }
    let ease = t * t * (3.0 - 2.0 * t);
    let lift_y = -3.0 * ease;
    let draw_rect = rect.translate(Vec2::new(0.0, lift_y));
    let p = ui.painter();

    // Soft dynamic shadow underneath lifted card.
    if ease > 0.01 {
        let shadow_rect = draw_rect.translate(Vec2::new(0.0, 4.0 * ease)).expand(1.5 * ease);
        p.rect_filled(
            shadow_rect,
            CornerRadius::same(11),
            Color32::from_black_alpha((95.0 * ease) as u8),
        );
    }

    let bg = Color32::from_rgb(
        (PANEL_BG.r() as f32 + 10.0 * ease) as u8,
        (PANEL_BG.g() as f32 + 10.0 * ease) as u8,
        (PANEL_BG.b() as f32 + 10.0 * ease) as u8,
    );
    let border_col = Color32::from_rgb(
        (58.0 + (accent.r() as f32 - 58.0) * ease) as u8,
        (58.0 + (accent.g() as f32 - 58.0) * ease) as u8,
        (58.0 + (accent.b() as f32 - 58.0) * ease) as u8,
    );
    p.rect_filled(draw_rect, CornerRadius::same(10), bg);
    p.rect_stroke(
        draw_rect,
        CornerRadius::same(10),
        Stroke::new(1.0 + 0.8 * ease, border_col),
        egui::StrokeKind::Inside,
    );

    // Animated left glow bar expanding from center.
    if ease > 0.02 {
        let bar_h = (draw_rect.height() - 22.0) * ease;
        let bar_rect = egui::Rect::from_center_size(
            Pos2::new(draw_rect.left() + 3.0, draw_rect.center().y),
            Vec2::new(3.2, bar_h.max(4.0)),
        );
        p.rect_filled(bar_rect, CornerRadius::same(2), accent);
    }

    // Vector icon with subtle scale pulse.
    let icon_sz = 34.0 + 4.0 * ease;
    let icon_center = Pos2::new(draw_rect.left() + 30.0, draw_rect.center().y);
    if let Some(tex_id) = icon {
        let ir = egui::Rect::from_center_size(icon_center, Vec2::splat(icon_sz));
        p.image(
            tex_id,
            ir,
            egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    // Title & subtitle.
    let text_x = draw_rect.left() + 58.0;
    p.text(
        Pos2::new(text_x, draw_rect.center().y - 9.0),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(18.5),
        Color32::WHITE,
    );
    p.text(
        Pos2::new(text_x, draw_rect.center().y + 12.0),
        egui::Align2::LEFT_CENTER,
        subtitle,
        egui::FontId::proportional(12.0),
        TEXT_DIM,
    );

    // Smoothly morphing chevron arrow (down -> up when open).
    let chev_c = Pos2::new(draw_rect.right() - 22.0, draw_rect.center().y);
    let dy = 3.2 * (1.0 - 2.0 * ease); // +3.2 points down, -3.2 points up
    let chev_col = border_col;
    let stroke = Stroke::new(2.0_f32, chev_col);
    p.line_segment(
        [Pos2::new(chev_c.x - 5.5, chev_c.y - dy), Pos2::new(chev_c.x, chev_c.y + dy)],
        stroke,
    );
    p.line_segment(
        [Pos2::new(chev_c.x, chev_c.y + dy), Pos2::new(chev_c.x + 5.5, chev_c.y - dy)],
        stroke,
    );

    rect
}

