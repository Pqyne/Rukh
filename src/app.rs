//! Main egui application: board + eval bar + analysis/review panels + import/engine modals.

mod batch_ui;
mod clip_ui;
mod custom_pos_ui;
mod home_ui;
mod journey_ui;
mod modals_ui;
mod settings_ui;
mod training_ui;
mod tree_ui;

use rukh::accessibility::{san_to_spoken, VoiceAnnouncer};
use rukh::ai::{board_pieces_summary, explain_move, AiConfig};
use rukh::avatars::AvatarCache;
use rukh::badges::{app_icon_texture, BadgeAtlas, MenuIcons};
use rukh::batch::BatchSummary;
use rukh::board_view::{draw_board, draw_eval_bar, Arrow, BoardAction, BoardInput, BoardState};
use rukh::checkpoint::{self, ReviewCheckpoint};
use rukh::clip_maker::ClipAspect;
use rukh::engine::jobs::{LiveEvent, LiveWorker, ReviewEvent, ReviewRunner, ReviewTask, ThreatResult};
use rukh::engine::uci::UciStartOptions;
use rukh::engine::{hash_position, stockfish_dl, EngineChoice, Limits, PvLine};
use rukh::game::{compute_captured_material, move_squares, GameRecord};
use rukh::hardware::HardwareProfile;
use rukh::history::ReviewHistory;
use rukh::i18n::{shape_if_ar, tr, Lang};
use rukh::import::{chesscom, import_url_or_pgn, lichess, ImportedSummary};
use rukh::openings::OpeningBook;
use rukh::pieces::PieceAtlas;
use rukh::plugins::{scan_plugins, CustomBoardTheme, PluginRegistry};
use rukh::review::{GameReview, MoveClass};
use rukh::settings::AppSettings;
use rukh::sound::{SoundKind, SoundPlayer};
use rukh::tablebase::TablebaseInfo;
use rukh::theme::{
    theme_by_name_with_plugins, ACCENT, BORDER_STRONG, BORDER_SUBTLE, BTN_MD, BTN_SM, COLOR_DANGER,
    FONT_BODY, FONT_SECTION, FONT_SMALL, FONT_TITLE, PANEL_BG, PANEL_BG_DARK, RADIUS_LG,
    RADIUS_MD, RADIUS_SM, SIDEBAR_BG, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XL, SPACE_XS,
    SURFACE_BG, TEXT_DIM, TEXT_PRIMARY,
};
use rukh::training::{extract_puzzles_from_review, PuzzleBank};
use rukh::tree::MoveTree;
use rukh::updater::{self, UpdateReport};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Key, Layout, Pos2, RichText, ScrollArea,
    Sense, Stroke, Ui, Vec2,
};
use shakmaty::san::San;
use shakmaty::{Chess, Color, FromSetup, Move, Position, Square};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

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
    fn save(&self) {
        if let Some(p) = Self::path().parent() {
            let _ = std::fs::create_dir_all(p);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), json);
        }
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
        self.save();
    }
    fn remove(&mut self, is_lichess: bool, name: &str) {
        let list = if is_lichess { &mut self.lichess } else { &mut self.chesscom };
        list.retain(|x| !x.eq_ignore_ascii_case(name));
        self.save();
    }
    fn clear(&mut self, is_lichess: bool) {
        let list = if is_lichess { &mut self.lichess } else { &mut self.chesscom };
        list.clear();
        self.save();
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
pub(super) enum Screen {
    Home,
    PlaySetup,
    ReviewHub,
    Workspace,
    Training,
    CustomPos,
    EngineVsEngine,
    BatchSummary,
    Journey,
    ClipStudio,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WorkspaceMode {
    PlayVsEngine { smart_analysis: bool, finished: bool },
    EngineMatch { finished: bool },
    GameReview { reviewing: bool },
    AnalysisBoard,
}

#[derive(Clone, Copy, Debug)]
struct WorkspaceCapabilities {
    show_takeback: bool,
    show_resign: bool,
    show_engine_match_controls: bool,
    show_import_and_history: bool,
    show_review_button: bool,
    show_analysis_toggle: bool,
    allow_analysis_subbar: bool,
    show_replay_button: bool,
    show_new_board_in_menu: bool,
    allow_eval_bar: bool,
    allow_live_tools: bool,
    show_best_move_chip: bool,
    allow_review_tab: bool,
    allow_tools_tab: bool,
    allow_variation_tree: bool,
    allow_explore_branching: bool,
    allow_board_input: bool,
    allow_shortcuts_editing: bool,
}

impl WorkspaceMode {
    fn capabilities(self, in_explore: bool, game_len: usize) -> WorkspaceCapabilities {
        match self {
            WorkspaceMode::PlayVsEngine {
                smart_analysis,
                finished: false,
            } => WorkspaceCapabilities {
                show_takeback: !in_explore,
                show_resign: !in_explore && game_len >= 2,
                show_engine_match_controls: false,
                show_import_and_history: false,
                show_review_button: false,
                show_analysis_toggle: false,
                allow_analysis_subbar: smart_analysis,
                show_replay_button: false,
                show_new_board_in_menu: false,
                allow_eval_bar: smart_analysis,
                allow_live_tools: smart_analysis,
                show_best_move_chip: smart_analysis,
                allow_review_tab: smart_analysis,
                allow_tools_tab: false,
                allow_variation_tree: false,
                allow_explore_branching: false,
                allow_board_input: true,
                allow_shortcuts_editing: false,
            },
            WorkspaceMode::PlayVsEngine {
                smart_analysis: _,
                finished: true,
            }
            | WorkspaceMode::EngineMatch { finished: true } => WorkspaceCapabilities {
                show_takeback: false,
                show_resign: false,
                show_engine_match_controls: false,
                show_import_and_history: true,
                show_review_button: true,
                show_analysis_toggle: true,
                allow_analysis_subbar: true,
                show_replay_button: !in_explore && game_len > 0,
                show_new_board_in_menu: true,
                allow_eval_bar: true,
                allow_live_tools: true,
                show_best_move_chip: true,
                allow_review_tab: true,
                allow_tools_tab: true,
                allow_variation_tree: false,
                allow_explore_branching: true,
                allow_board_input: true,
                allow_shortcuts_editing: true,
            },
            WorkspaceMode::EngineMatch { finished: false } => WorkspaceCapabilities {
                show_takeback: false,
                show_resign: false,
                show_engine_match_controls: true,
                show_import_and_history: false,
                show_review_button: false,
                show_analysis_toggle: false,
                allow_analysis_subbar: false,
                show_replay_button: false,
                show_new_board_in_menu: false,
                allow_eval_bar: true,
                allow_live_tools: false,
                show_best_move_chip: false,
                allow_review_tab: false,
                allow_tools_tab: false,
                allow_variation_tree: false,
                allow_explore_branching: false,
                allow_board_input: false,
                allow_shortcuts_editing: false,
            },
            WorkspaceMode::GameReview { reviewing: true } => WorkspaceCapabilities {
                show_takeback: false,
                show_resign: false,
                show_engine_match_controls: false,
                show_import_and_history: false,
                show_review_button: false,
                show_analysis_toggle: false,
                allow_analysis_subbar: false,
                show_replay_button: false,
                show_new_board_in_menu: false,
                allow_eval_bar: true,
                allow_live_tools: false,
                show_best_move_chip: false,
                allow_review_tab: true,
                allow_tools_tab: false,
                allow_variation_tree: false,
                allow_explore_branching: false,
                allow_board_input: false,
                allow_shortcuts_editing: false,
            },
            WorkspaceMode::GameReview { reviewing: false } => WorkspaceCapabilities {
                show_takeback: false,
                show_resign: false,
                show_engine_match_controls: false,
                show_import_and_history: true,
                show_review_button: true,
                show_analysis_toggle: true,
                allow_analysis_subbar: true,
                show_replay_button: !in_explore && game_len > 0,
                show_new_board_in_menu: true,
                allow_eval_bar: true,
                allow_live_tools: true,
                show_best_move_chip: true,
                allow_review_tab: true,
                allow_tools_tab: true,
                allow_variation_tree: true,
                allow_explore_branching: true,
                allow_board_input: true,
                allow_shortcuts_editing: true,
            },
            WorkspaceMode::AnalysisBoard => WorkspaceCapabilities {
                show_takeback: false,
                show_resign: false,
                show_engine_match_controls: false,
                show_import_and_history: true,
                show_review_button: game_len > 0,
                show_analysis_toggle: true,
                allow_analysis_subbar: true,
                show_replay_button: !in_explore && game_len > 0,
                show_new_board_in_menu: true,
                allow_eval_bar: true,
                allow_live_tools: true,
                show_best_move_chip: true,
                allow_review_tab: game_len > 0,
                allow_tools_tab: true,
                allow_variation_tree: true,
                allow_explore_branching: true,
                allow_board_input: true,
                allow_shortcuts_editing: true,
            },
        }
    }
}

pub struct RukhApp {
    hw: HardwareProfile,
    engines_dir: PathBuf,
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
    tree: MoveTree,
    ply: usize,
    /// When the user plays an exploration move off the mainline, we branch temporarily.
    explore: Option<(usize, GameRecord)>,
    explore_review: Option<GameReview>,
    board_state: BoardState,
    flipped: bool,
    board_fullscreen: bool,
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
    live_active: bool,
    live_nps: u64,
    live_eval_stability: Option<(usize, u32, i32, std::time::Instant)>,
    live_engine_name: String,
    compare_enabled: bool,
    compare_choice: EngineChoice,
    compare_live: Option<LiveWorker>,
    compare_lines: Vec<PvLine>,
    compare_depth: u32,
    compare_nps: u64,
    compare_engine_name: String,
    hover_pv_arrow: Option<(Square, Square)>,
    tb_rx: Option<Receiver<Result<TablebaseInfo, String>>>,
    tb_cache: Option<TablebaseInfo>,
    tb_last_requested: Option<u64>,

    // Full game review.
    review: GameReview,
    prev_review: Option<(String, GameReview)>,
    review_runner: Option<ReviewRunner>,
    review_depth: u32,
    review_workers: usize,
    review_status: Option<String>,
    review_engine_label: Option<String>,
    reviewed_engines: Vec<String>,
    pending_checkpoint: Option<ReviewCheckpoint>,
    review_ckpt_meta: Option<(u32, u64, usize)>,
    time_machine_backup: Option<(GameRecord, GameReview, usize, Option<String>)>,
    replay_playing: bool,
    replay_speed: f32,
    replay_next_at: Option<f64>,
    replay_step_start: Option<f64>,

    // Stockfish download.
    sf_dl_rx: Option<Receiver<Result<PathBuf, String>>>,
    sf_dl_status: Option<String>,

    // Modals & tabs.
    screen: Screen,
    screen_back_stack: Vec<Screen>,
    screen_forward_stack: Vec<Screen>,
    depth_prompt_open: Option<(u32, u32)>,
    play_vs_engine: Option<Color>,
    play_engine_depth: u32,
    engine_move_rx: Option<Receiver<(u64, Option<Move>)>>,
    engine_move_gen: u64,
    engine_move_stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    engine_match: Option<EngineMatchConfig>,
    show_play_setup: bool,
    play_opening_idx: usize,
    show_ev_e_modal: bool,
    eve_cfg: EngineMatchConfig,
    eve_sim_rx: Option<Receiver<GameRecord>>,
    eve_sim_progress: Option<std::sync::Arc<std::sync::atomic::AtomicUsize>>,
    show_custom_pos: bool,
    custom_board: shakmaty::Board,
    custom_turn: Color,
    custom_brush: Option<shakmaty::Piece>,
    custom_castling: [bool; 4],
    custom_ep_sq: Option<Square>,
    custom_flipped: bool,
    custom_fen_edit: String,
    custom_fen_err: Option<String>,
    custom_play_side: Color,
    custom_dragging: Option<(Option<Square>, shakmaty::Piece)>,
    show_arrow_confirm: bool,
    show_game_over: bool,
    show_resign_confirm: Option<bool>,
    manual_outcome: Option<(&'static str, Color32, &'static str)>,
    show_review_picker: bool,
    review_expanded_class: Option<MoveClass>,
    review_details_expanded: bool,
    show_missed_best: bool,
    premove_queue: Vec<(Square, Square)>,
    allow_premove: bool,
    allow_multipremove: bool,
    hold_and_release: bool,
    analysis_mode: bool,
    right_tab: RightTab,
    show_import: bool,
    import_tab: ImportTab,
    import_user: String,
    import_pgn: String,
    import_results: Vec<ImportedSummary>,
    import_err: Option<String>,
    import_rx: Option<Receiver<Result<Vec<ImportedSummary>, String>>>,
    pending_uris: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    recent_users: RecentUsers,
    starred_users: Vec<(bool, String)>,

    show_settings: bool,
    settings_tab: settings_ui::SettingsTab,
    settings: AppSettings,
    plugins: PluginRegistry,
    plugin_new_theme: CustomBoardTheme,
    voice: VoiceAnnouncer,
    update_rx: Option<Receiver<UpdateReport>>,
    update_report: Option<UpdateReport>,
    puzzle_bank: PuzzleBank,
    training: training_ui::TrainingState,
    last_batch_summary: Option<BatchSummary>,
    batch_ui: batch_ui::BatchUiState,
    journey_filter: String,
    clip_pgn: String,
    clip_source_is_current: bool,
    clip_history_idx: Option<usize>,
    clip_focus_ply: usize,
    clip_before: usize,
    clip_after: usize,
    clip_delay_ms: u16,
    clip_aspect: ClipAspect,
    clip_flipped: bool,
    clip_show_arrows: bool,
    clip_export_mp4: bool,
    clip_rx: Option<Receiver<Result<PathBuf, String>>>,
    clip_status: Option<String>,
    clip_last_path: Option<String>,
    show_history: bool,
    review_history: ReviewHistory,
    ai_cfg: AiConfig,
    ai_rx: Option<Receiver<(usize, Result<String, String>)>>,
    ai_reply: Option<String>,
    ai_move_notes: std::collections::HashMap<usize, String>,
    ai_auto_explain: bool,
    fen_input: String,
    last_board_rect: egui::Rect,
    last_monitor_size: Option<Vec2>,
    free_redo_stack: Vec<Move>,
    last_deleted_history: Option<rukh::history::ReviewedGameEntry>,
    show_shortcuts: bool,
    show_close_confirm: bool,
    allow_force_close: bool,
    last_window_size: Option<[f32; 2]>,
    last_window_pos: Option<[f32; 2]>,
    last_window_maximized: Option<bool>,
    custom_undo_stack: Vec<shakmaty::Board>,
    custom_redo_stack: Vec<shakmaty::Board>,
    toast: Option<(String, bool, Option<f64>)>,
}

impl RukhApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        pending_uris: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) -> Self {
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
        let engines_dir = stockfish_dl::resolve_engines_dir(&data_dir);

        let mut available_engines = Vec::new();
        let local = stockfish_dl::find_local_engines(&engines_dir);
        let mut has_stockfish = false;
        for p in &local {
            if p.file_stem().map(|s| s.to_string_lossy().to_lowercase().contains("stockfish")).unwrap_or(false) {
                available_engines.push(EngineChoice::Uci(p.clone()));
                has_stockfish = true;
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

        let settings = AppSettings::load();
        let plugins = scan_plugins();

        // Only perform background downloads when the user has explicitly allowed internet access.
        let (sf_dl_rx, sf_dl_status) = if settings.allow_internet && !has_stockfish {
            let hw_bg = hw.clone();
            let dir_bg = engines_dir.clone();
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new()
                .name("stockfish-auto-dl".into())
                .spawn(move || {
                    let _ = tx.send(stockfish_dl::download_catalog_engine(
                        &stockfish_dl::ENGINE_CATALOG[0],
                        &dir_bg,
                        &hw_bg,
                    ));
                })
                .ok();
            (Some(rx), Some("Downloading official Stockfish...".to_string()))
        } else {
            (None, None)
        };

        let book = OpeningBook::builtin_only();
        let book_dl = {
            let dir = assets_dir.join("openings");
            let allow_net = settings.allow_internet;
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new()
                .name("opening-book-loader".into())
                .spawn(move || {
                    if dir.join("a.tsv").exists() {
                        let _ = tx.send(Ok(OpeningBook::load_local(&dir)));
                    } else if allow_net {
                        let _ = tx.send(OpeningBook::download_and_load(&dir));
                    }
                })
                .ok()
                .map(|_| rx)
        };
        let threads = if hw.is_low_end() { 1 } else { (hw.logical_cores / 4).clamp(1, 4) };
        let hash_mb = if hw.is_low_end() { 32 } else { 64 };
        let init_uci_opts = {
            let mut s = settings.clone();
            let c = s.uci_for(&engine_choice.label(), threads, hash_mb);
            UciStartOptions {
                threads: c.threads,
                hash_mb: c.hash_mb,
                contempt: c.use_contempt.then_some(c.contempt),
                ponder: c.ponder,
                syzygy_path: c.syzygy_path.clone(),
                limit_strength: c.limit_strength,
                uci_elo: c.limit_strength.then_some(c.uci_elo),
                custom_options: c.custom_options.clone(),
            }
        };
        let live = LiveWorker::spawn_with_options(engine_choice.clone(), init_uci_opts);
        let compare_choice = available_engines
            .get(1)
            .cloned()
            .unwrap_or_else(|| engine_choice.clone());
        let mut sound = SoundPlayer::new(assets_dir.clone());
        sound.enabled = settings.sound_enabled;
        if !settings.sound_pack.is_empty() && settings.sound_pack != "standard" {
            sound.set_pack(&settings.sound_pack);
        }
        let init_update_rx = (settings.allow_internet && settings.auto_check_updates)
            .then(|| updater::check_updates_async(engines_dir.clone()));
        let init_piece_set = settings.piece_set.clone();
        let init_theme = settings.theme_name.clone();
        let init_depth = if settings.review_depth >= 6 {
            settings.review_depth
        } else if hw.is_low_end() {
            10
        } else {
            14
        };
        let init_workers = if settings.review_workers >= 1 {
            settings.review_workers.min(hw.logical_cores.max(1))
        } else {
            hw.default_workers()
        };
        let init_multipv = settings.multipv.clamp(1, 5);
        let init_hold = settings.hold_and_release;
        let init_premove = settings.allow_premove;
        let init_multipremove = settings.allow_multipremove;

        let mut starred_users: Vec<(bool, String)> = Vec::new();
        let multi_raw = std::fs::read_to_string("assets/starred_users.txt").ok();
        let legacy_raw = std::fs::read_to_string("assets/starred_user.txt").ok();
        for raw in multi_raw.into_iter().chain(legacy_raw) {
            for line in raw.lines() {
                if let Some((plat, uname)) = line.trim().split_once(':') {
                    let u = uname.trim().to_string();
                    let is_li = plat.eq_ignore_ascii_case("lichess");
                    if !u.is_empty()
                        && !starred_users.iter().any(|(li, n)| *li == is_li && n.eq_ignore_ascii_case(&u))
                    {
                        starred_users.push((is_li, u));
                    }
                }
            }
        }

        let mut app = RukhApp {
            review_workers: init_workers,
            review_depth: init_depth,
            hw,
            engines_dir,
            atlas: PieceAtlas::new(assets_dir, &init_piece_set),
            badges: BadgeAtlas::new(),
            avatars: AvatarCache::new(),
            app_icon_tex: app_icon_texture(&cc.egui_ctx),
            menu_icons: MenuIcons::load(&cc.egui_ctx),
            sound,
            book,
            book_dl,
            game: GameRecord::default(),
            tree: MoveTree::default(),
            ply: 0,
            explore: None,
            explore_review: None,
            board_state: BoardState::default(),
            flipped: false,
            board_fullscreen: false,
            theme_name: init_theme,
            show_best_arrow: true,
            show_heatmap: false,
            show_hanging: false,
            show_threat: false,
            threat_rx: None,
            threat_cache: None,
            live_engine_name: engine_choice.label(),
            compare_enabled: false,
            compare_engine_name: compare_choice.label(),
            compare_choice,
            compare_live: None,
            compare_lines: Vec::new(),
            compare_depth: 0,
            compare_nps: 0,
            hover_pv_arrow: None,
            tb_rx: None,
            tb_cache: None,
            tb_last_requested: None,
            engine_choice: engine_choice.clone(),
            available_engines,
            live,
            live_enabled: true,
            multipv: init_multipv,
            live_lines: Vec::new(),
            live_depth: 0,
            live_active: false,
            live_nps: 0,
            live_eval_stability: None,
            review: GameReview::empty(0),
            prev_review: None,
            review_runner: None,
            review_status: None,
            review_engine_label: None,
            reviewed_engines: Vec::new(),
            pending_checkpoint: checkpoint::load_checkpoint(),
            review_ckpt_meta: None,
            time_machine_backup: None,
            replay_playing: false,
            replay_speed: 1.0,
            replay_next_at: None,
            replay_step_start: None,
            sf_dl_rx,
            sf_dl_status,
            screen: Screen::Home,
            screen_back_stack: Vec::new(),
            screen_forward_stack: Vec::new(),
            depth_prompt_open: None,
            play_vs_engine: None,
            play_engine_depth: 8,
            engine_move_rx: None,
            engine_move_gen: 0,
            engine_move_stop: None,
            engine_match: None,
            show_play_setup: false,
            play_opening_idx: 0,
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
            eve_sim_progress: None,
            show_custom_pos: false,
            custom_board: shakmaty::Board::default(),
            custom_turn: Color::White,
            custom_brush: Some(Color::White.queen()),
            custom_castling: [true; 4],
            custom_ep_sq: None,
            custom_flipped: false,
            custom_fen_edit: shakmaty::fen::Fen::default().to_string(),
            custom_fen_err: None,
            custom_play_side: Color::White,
            custom_dragging: None,
            show_arrow_confirm: false,
            show_game_over: false,
            show_resign_confirm: None,
            manual_outcome: None,
            show_review_picker: false,
            review_expanded_class: None,
            review_details_expanded: false,
            show_missed_best: true,
            premove_queue: Vec::new(),
            allow_premove: init_premove,
            allow_multipremove: init_multipremove,
            hold_and_release: init_hold,
            analysis_mode: false,
            right_tab: RightTab::Moves,
            show_import: false,
            import_tab: ImportTab::Lichess,
            import_user: String::new(),
            import_pgn: String::new(),
            import_results: Vec::new(),
            import_err: None,
            import_rx: None,
            pending_uris,
            recent_users: RecentUsers::load(),
            starred_users,
            show_settings: false,
            settings_tab: settings_ui::SettingsTab::General,
            settings,
            plugins,
            plugin_new_theme: CustomBoardTheme {
                name: "My Custom Theme".into(),
                light: [236, 233, 212],
                dark: [82, 128, 102],
                last_move_light: [242, 224, 132],
                last_move_dark: [182, 168, 66],
                coord_on_light: [82, 128, 102],
                coord_on_dark: [236, 233, 212],
            },
            voice: VoiceAnnouncer::new(),
            update_rx: init_update_rx,
            update_report: None,
            puzzle_bank: PuzzleBank::load(),
            training: training_ui::TrainingState::default(),
            last_batch_summary: BatchSummary::load(),
            batch_ui: batch_ui::BatchUiState::default(),
            journey_filter: String::new(),
            clip_pgn: String::new(),
            clip_source_is_current: false,
            clip_history_idx: None,
            clip_focus_ply: 1,
            clip_before: 2,
            clip_after: 2,
            clip_delay_ms: 850,
            clip_aspect: ClipAspect::Vertical9x16,
            clip_flipped: false,
            clip_show_arrows: true,
            clip_export_mp4: false,
            clip_rx: None,
            clip_status: None,
            clip_last_path: None,
            show_history: false,
            review_history: ReviewHistory::load(),
            ai_cfg: AiConfig::load(),
            ai_rx: None,
            ai_reply: None,
            ai_move_notes: std::collections::HashMap::new(),
            ai_auto_explain: true,
            fen_input: String::new(),
            last_board_rect: egui::Rect::NOTHING,
            last_monitor_size: None,
            free_redo_stack: Vec::new(),
            last_deleted_history: None,
            show_shortcuts: false,
            show_close_confirm: false,
            allow_force_close: false,
            last_window_size: None,
            last_window_pos: None,
            last_window_maximized: None,
            custom_undo_stack: Vec::new(),
            custom_redo_stack: Vec::new(),
            toast: None,
        };
        let session = rukh::session::SessionState::load();
        app.last_window_size = session.window_size;
        app.last_window_pos = session.window_pos;
        app.last_window_maximized = session.window_maximized;
        if let Some(pgn) = session.last_pgn.as_deref() {
            if let Some(first_pgn) = rukh::pgn::parse_pgn(pgn).into_iter().next() {
                if let Ok(g) = GameRecord::from_pgn(&first_pgn, rukh::game::GameSource::Pgn) {
                    if !g.is_empty() {
                        let ply = session.last_ply.min(g.len());
                        app.load_game(g);
                        app.ply = ply;
                        app.tree.goto_mainline_ply(ply);
                    }
                }
            }
        }
        app
    }

    pub(super) fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = Some((msg.into(), is_error, None));
    }

    pub(super) fn push_custom_undo(&mut self) {
        if self.custom_undo_stack.len() >= 40 {
            self.custom_undo_stack.remove(0);
        }
        self.custom_undo_stack.push(self.custom_board.clone());
        self.custom_redo_stack.clear();
    }

    fn save_starred_users(&self) -> Result<(), String> {
        std::fs::create_dir_all("assets").map_err(|e| e.to_string())?;
        let lines: Vec<String> = self
            .starred_users
            .iter()
            .map(|(is_li, name)| {
                let plat = if *is_li { "lichess" } else { "chesscom" };
                format!("{plat}:{}", name.trim())
            })
            .collect();
        std::fs::write("assets/starred_users.txt", lines.join("\n")).map_err(|e| e.to_string())
    }

    pub(super) fn toggle_starred_user(&mut self, is_li: bool, name: &str) -> bool {
        let u = name.trim();
        if u.is_empty() {
            return false;
        }
        let added = if let Some(pos) = self
            .starred_users
            .iter()
            .position(|(li, n)| *li == is_li && n.eq_ignore_ascii_case(u))
        {
            self.starred_users.remove(pos);
            false
        } else {
            self.starred_users.push((is_li, u.to_string()));
            true
        };
        if let Err(e) = self.save_starred_users() {
            self.set_toast(format!("Failed to save favorites: {e}"), true);
        }
        added
    }

    pub(super) fn stop_background_engines(&mut self) {
        self.live.release();
        if let Some(w) = &mut self.compare_live {
            w.release();
        }
        if let Some(r) = self.review_runner.take() {
            r.cancel();
        }
        self.threat_rx = None;
        self.tb_rx = None;
        self.ai_rx = None;
        self.eve_sim_rx = None;
        self.cancel_engine_move();
        self.replay_playing = false;
        self.replay_next_at = None;
        self.replay_step_start = None;
        self.engine_match = None;
    }

    pub(super) fn reset_workspace_modes(&mut self) {
        self.stop_background_engines();
        self.play_vs_engine = None;
        self.time_machine_backup = None;
        self.explore = None;
        self.explore_review = None;
        self.premove_queue.clear();
        self.show_game_over = false;
        self.show_resign_confirm = None;
        self.show_arrow_confirm = false;
        self.show_review_picker = false;
        self.manual_outcome = None;
        self.show_missed_best = true;
        self.hover_pv_arrow = None;
        self.compare_enabled = false;
        self.review_expanded_class = None;
        self.board_state.reset_selection();
        self.board_state.clear_annotations();
    }

    fn any_modal_open(&self) -> bool {
        self.show_import
            || self.show_history
            || self.show_settings
            || self.show_custom_pos
            || self.show_play_setup
            || self.show_ev_e_modal
            || self.show_review_picker
            || self.depth_prompt_open.is_some()
            || self.show_game_over
            || self.show_arrow_confirm
            || self.show_resign_confirm.is_some()
            || self.show_shortcuts
            || self.show_close_confirm
    }

    fn close_all_modals(&mut self) {
        self.show_import = false;
        self.show_history = false;
        self.show_settings = false;
        self.show_custom_pos = false;
        self.show_play_setup = false;
        self.show_ev_e_modal = false;
        self.show_review_picker = false;
        self.depth_prompt_open = None;
        self.show_game_over = false;
        self.show_arrow_confirm = false;
        self.show_resign_confirm = None;
        self.show_shortcuts = false;
        self.show_close_confirm = false;
    }

    fn workspace_mode(&self) -> WorkspaceMode {
        let finished = self
            .game
            .positions
            .get(self.game.len())
            .is_some_and(|p| p.is_game_over())
            || self.manual_outcome.is_some();
        if self.play_vs_engine.is_some() {
            WorkspaceMode::PlayVsEngine {
                smart_analysis: self.analysis_mode,
                finished,
            }
        } else if self.engine_match.is_some() {
            WorkspaceMode::EngineMatch { finished }
        } else if self.review_runner.is_some() {
            WorkspaceMode::GameReview { reviewing: true }
        } else if self.review_engine_label.is_some()
            || self.review.positions.iter().any(|p| p.is_some())
        {
            WorkspaceMode::GameReview { reviewing: false }
        } else {
            WorkspaceMode::AnalysisBoard
        }
    }

    fn workspace_caps(&self) -> WorkspaceCapabilities {
        self.workspace_mode()
            .capabilities(self.explore.is_some(), self.game.len())
    }

    fn apply_screen_transition(&mut self, prev: Screen, target: Screen) {
        if target != prev {
            self.close_all_modals();
        }
        if prev == Screen::Workspace && target != Screen::Workspace {
            self.board_fullscreen = false;
            self.live.stop();
            if let Some(w) = &mut self.compare_live {
                w.stop();
            }
            self.replay_playing = false;
            self.replay_next_at = None;
            self.replay_step_start = None;
            self.engine_match = None;
            self.cancel_engine_move();
        }
        if prev == Screen::Training && target != Screen::Training {
            self.training.drill_running = false;
        }
        self.screen = target;
        if target == Screen::Workspace && prev != Screen::Workspace && self.live_enabled && self.review_runner.is_none() {
            self.trigger_live();
            if self.compare_enabled {
                self.trigger_compare_live();
            }
        }
    }

    pub(super) fn go_to_screen(&mut self, target: Screen) {
        let prev = self.screen;
        if target != prev {
            if self.screen_back_stack.last().copied() != Some(prev) {
                self.screen_back_stack.push(prev);
                if self.screen_back_stack.len() > 40 {
                    self.screen_back_stack.remove(0);
                }
            }
            self.screen_forward_stack.clear();
        }
        self.apply_screen_transition(prev, target);
    }

    pub(super) fn navigate_back(&mut self) {
        let prev = self.screen;
        if let Some(target) = self.screen_back_stack.pop() {
            if target != prev {
                self.screen_forward_stack.push(prev);
                if self.screen_forward_stack.len() > 40 {
                    self.screen_forward_stack.remove(0);
                }
                self.apply_screen_transition(prev, target);
            }
        } else if prev != Screen::Home {
            self.apply_screen_transition(prev, Screen::Home);
        }
    }

    pub(super) fn navigate_forward(&mut self) {
        let prev = self.screen;
        if let Some(target) = self.screen_forward_stack.pop() {
            if target != prev {
                self.screen_back_stack.push(prev);
                if self.screen_back_stack.len() > 40 {
                    self.screen_back_stack.remove(0);
                }
                self.apply_screen_transition(prev, target);
            }
        }
    }

    pub(super) fn open_history_entry(&mut self, entry: rukh::history::ReviewedGameEntry) {
        if let Some(first) = rukh::pgn::parse_pgn(&entry.pgn).first() {
            if let Ok(g) = GameRecord::from_pgn(first, rukh::game::GameSource::Pgn) {
                self.reset_workspace_modes();
                self.set_analysis_mode(false);
                self.load_game(g);
                self.review = entry.to_game_review(&self.game, &self.book);
                self.review_engine_label = Some(entry.engine.clone());
                self.right_tab = RightTab::Review;
                self.show_history = false;
                self.go_to_screen(Screen::Workspace);
                return;
            }
        }
        self.set_toast("Failed to parse saved game PGN.", true);
    }

    pub(super) fn start_stockfish_download(&mut self) {
        if self.sf_dl_rx.is_some() {
            return;
        }
        let hw_bg = self.hw.clone();
        let dir_bg = self.engines_dir.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("stockfish-auto-dl".into())
            .spawn(move || {
                let _ = tx.send(stockfish_dl::download_catalog_engine(
                    &stockfish_dl::ENGINE_CATALOG[0],
                    &dir_bg,
                    &hw_bg,
                ));
            })
            .ok();
        self.sf_dl_rx = Some(rx);
        self.sf_dl_status = Some("Downloading official Stockfish...".to_string());
    }

    pub(super) fn uci_opts_for(
        &self,
        choice: &EngineChoice,
        default_threads: usize,
        default_hash: usize,
    ) -> UciStartOptions {
        let key = choice.label();
        if let Some(c) = self.settings.uci_configs.get(&key) {
            UciStartOptions {
                threads: c.threads.max(1),
                hash_mb: c.hash_mb.max(16),
                contempt: c.use_contempt.then_some(c.contempt),
                ponder: c.ponder,
                syzygy_path: c.syzygy_path.clone(),
                limit_strength: c.limit_strength,
                uci_elo: c.limit_strength.then_some(c.uci_elo),
                custom_options: c.custom_options.clone(),
            }
        } else {
            UciStartOptions {
                threads: default_threads.max(1),
                hash_mb: default_hash.max(16),
                ..Default::default()
            }
        }
    }

    pub(super) fn save_current_review_checkpoint(&self) {
        if self.game.is_empty() {
            return;
        }
        let completed = checkpoint::positions_to_saved(&self.review.positions);
        if completed.is_empty() || completed.len() >= self.game.len() + 1 {
            return;
        }
        let (depth, ms, mpv) = self.review_ckpt_meta.unwrap_or((self.review_depth, 1500, 2));
        let cp = ReviewCheckpoint {
            pgn: self.game.to_pgn(),
            engine_label: self
                .review_engine_label
                .clone()
                .unwrap_or_else(|| self.engine_choice.label()),
            depth,
            movetime_ms: ms,
            multipv: mpv,
            total_positions: self.game.len() + 1,
            completed,
        };
        checkpoint::save_checkpoint(&cp);
    }

    pub(super) fn resume_review_from_checkpoint(&mut self) {
        let Some(cp) = self.pending_checkpoint.take() else { return };
        let parsed = rukh::pgn::parse_pgn(&cp.pgn);
        let Some(first) = parsed.first() else {
            checkpoint::clear_checkpoint();
            return;
        };
        let Ok(g) = GameRecord::from_pgn(first, rukh::game::GameSource::Pgn) else {
            checkpoint::clear_checkpoint();
            return;
        };
        if let Some(match_eng) = self
            .available_engines
            .iter()
            .find(|e| e.label() == cp.engine_label)
            .cloned()
        {
            self.switch_engine(match_eng);
        }
        self.load_game(g);
        self.review.positions = checkpoint::saved_to_positions(&self.game, &cp.completed);
        self.review
            .recompute_with_config(&self.game, &self.book, &self.settings.classification);
        let mut tasks = Vec::new();
        for i in 0..=self.game.len() {
            if self.review.positions.get(i).and_then(|o| o.as_ref()).is_none() {
                tasks.push(ReviewTask {
                    index: i,
                    pos: self.game.positions[i].clone(),
                    history: self.game.history_before(i),
                });
            }
        }
        self.review_engine_label = Some(cp.engine_label.clone());
        self.right_tab = RightTab::Review;
        self.go_to_screen(Screen::Workspace);
        if tasks.is_empty() {
            checkpoint::clear_checkpoint();
            return;
        }
        let opts = self.uci_opts_for(&self.engine_choice, 1, if self.hw.is_low_end() { 16 } else { 64 });
        let limits = Limits::depth(cp.depth).with_movetime(cp.movetime_ms);
        self.review_ckpt_meta = Some((cp.depth, cp.movetime_ms, cp.multipv));
        let done_already = cp.completed.len();
        let mut runner = ReviewRunner::start_with_options(
            self.engine_choice.clone(),
            self.review_workers,
            opts,
            tasks,
            limits,
            cp.multipv,
        );
        runner.total = self.game.len() + 1;
        runner.done = done_already;
        self.review_runner = Some(runner);
        self.review_status = Some(format!(
            "Resumed review ({done_already}/{})...",
            self.game.len() + 1
        ));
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
            self.tree.goto_mainline_ply(clamped);
            self.show_missed_best = true;
            if clamped > prev_ply && clamped > 0 {
                let m = &self.game.moves[clamped - 1];
                let pos_after = &self.game.positions[clamped];
                let res = self.game.result();
                let is_resign_end = clamped == self.game.len()
                    && (res == "1-0" || res == "0-1")
                    && !pos_after.is_checkmate();
                if is_resign_end {
                    self.sound.play(SoundKind::Notify);
                } else {
                    self.play_move_sound(pos_after, m);
                }
                if self.settings.tts_enabled {
                    if let Some(san) = self.game.sans.get(clamped - 1) {
                        self.voice.speak(san_to_spoken(san, self.settings.language), self.settings.tts_rate);
                    }
                }
            }
            self.board_state.reset_selection();
            self.board_state.clear_annotations();
            self.trigger_live();
            let caps = self.workspace_caps();
            if caps.allow_live_tools {
                if self.compare_enabled {
                    self.trigger_compare_live();
                }
                self.maybe_trigger_tablebase();
                if self.show_threat {
                    self.trigger_threat();
                }
                if self.ai_auto_explain && clamped > 0 {
                    self.request_ai_explain(clamped, false);
                }
            }
        }
    }

    fn request_ai_explain(&mut self, target_ply: usize, manual: bool) {
        if !self.settings.allow_internet {
            if manual {
                self.set_toast("Internet access is disabled. Enable it in Settings -> General.", true);
            }
            return;
        }
        if self.ai_cfg.api_key.trim().is_empty() {
            if manual {
                self.set_toast("Set your Groq API key in Settings -> AI Coach first.", true);
            }
            return;
        }
        if self.ai_rx.is_some() {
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
        if let Some(stop) = self.engine_move_stop.take() {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.engine_move_rx = None;
    }

    fn maybe_trigger_engine_move(&mut self) {
        let Some(human_color) = self.play_vs_engine else { return };
        if self.explore.is_some() || self.ply != self.game.len() {
            return;
        }
        let Some(pos) = self.game.positions.get(self.ply).cloned() else { return };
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
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_bg = stop.clone();
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("engine-move".into())
            .spawn(move || {
                let started = std::time::Instant::now();
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.subsec_nanos() as u64)
                    .unwrap_or(0);
                let target_ms = 500 + (nanos % 501);
                let mv = match choice.create(1, 32) {
                    Ok(mut eng) => eng
                        .analyze(
                            &pos,
                            &hist,
                            &Limits::depth(depth).with_movetime(target_ms),
                            1,
                            &stop_bg,
                            &mut |_| {},
                        )
                        .ok()
                        .and_then(|lines| lines.into_iter().next())
                        .and_then(|l| l.pv.into_iter().next()),
                    Err(_) => None,
                };
                let target_dur = std::time::Duration::from_millis(target_ms);
                while started.elapsed() < target_dur {
                    if stop_bg.load(std::sync::atomic::Ordering::Relaxed) {
                        return;
                    }
                    let rem = target_dur.saturating_sub(started.elapsed());
                    std::thread::sleep(rem.min(std::time::Duration::from_millis(25)));
                }
                let _ = tx.send((gen, mv));
            });
        if spawned.is_ok() {
            self.engine_move_stop = Some(stop);
            self.engine_move_rx = Some(rx);
        } else {
            self.set_toast("Failed to start engine move thread.", true);
        }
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
        let old_line = self
            .review
            .positions
            .get(self.ply)
            .and_then(|o| o.as_ref())
            .and_then(|v| v.first());
        let old_depth = old_line.map(|l| l.depth).unwrap_or(0);
        let new_cp = self.live_lines.first().map(|l| l.score.to_cp()).unwrap_or(0);
        let old_cp = old_line.map(|l| l.score.to_cp()).unwrap_or(0);
        // Prevent eval/badge flickering when engine oscillates between two evaluations:
        // - First deep result (d>=10) is accepted immediately.
        // - A jump of >= 2 depths commits immediately.
        // - Otherwise wait for stability delay (700ms, or 350ms for >=120cp shifts);
        //   if the score keeps fluctuating during the delay, keep resetting the timer
        //   and commit only after the engine settles.
        let should_update = if old_depth == 0 {
            self.live_eval_stability = None;
            new_depth >= 10
        } else if new_depth >= old_depth + 2 {
            self.live_eval_stability = None;
            true
        } else if new_depth >= old_depth && (new_cp - old_cp).abs() >= 15 {
            let now = std::time::Instant::now();
            let required_wait = if (new_cp - old_cp).abs() >= 120 {
                std::time::Duration::from_millis(350)
            } else {
                std::time::Duration::from_millis(700)
            };
            match self.live_eval_stability {
                Some((sply, sdepth, scp, since))
                    if sply == self.ply && sdepth == new_depth && (scp - new_cp).abs() < 20 =>
                {
                    if now.duration_since(since) >= required_wait {
                        self.live_eval_stability = None;
                        true
                    } else {
                        false
                    }
                }
                _ => {
                    self.live_eval_stability = Some((self.ply, new_depth, new_cp, now));
                    false
                }
            }
        } else if new_depth > old_depth {
            self.live_eval_stability = None;
            true
        } else {
            false
        };
        if should_update {
            if let Some(slot) = self.review.positions.get_mut(self.ply) {
                *slot = Some(self.live_lines.clone());
            }
        }
    }

    /// Smart Analysis grades only the player's own moves, never the engine's.
    fn strip_engine_moves(&mut self) {
        let Some(human) = self.play_vs_engine else { return };
        for i in 0..self.game.len().min(self.review.moves.len()) {
            if self.game.positions.get(i).map(|p| p.turn() != human).unwrap_or(false) {
                self.review.moves[i] = None;
            }
        }
    }

    fn live_review_update(&mut self) {
        self.store_live_lines_stable();
        self.review.recompute_with_config(&self.game, &self.book, &self.settings.classification);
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
                if self.review.positions.get(n2).is_some_and(|p| p.is_none()) {
                    self.review.positions[n2] = Some(vec![s]);
                }
            }
            self.review.recompute_with_config(&self.game, &self.book, &self.settings.classification);
            self.strip_engine_moves();
        } else {
            self.game.push_move(m);
            self.review = GameReview::empty(self.game.len());
        }
    }

    fn play_user_move(&mut self, m: Move) {
        let caps = self.workspace_caps();
        if !caps.allow_board_input {
            if self.review_runner.is_some() {
                self.set_toast("Cannot move pieces while review is running.", true);
            }
            return;
        }
        // Record in full MoveTree so nested variations are always preserved.
        if self.explore.is_none() && self.ply < self.game.len() && self.game.moves[self.ply] == m {
            if caps.allow_explore_branching {
                self.goto_ply(self.ply + 1);
            } else {
                self.set_toast("Return to the latest move to play.", true);
            }
            return;
        }
        if !caps.allow_explore_branching && self.ply != self.game.len() {
            self.set_toast("Return to the latest move to play.", true);
            return;
        }
        if self.explore.is_none() && self.ply == self.game.len() && self.game.source == rukh::game::GameSource::Free {
            if !self.tree.current_node().pos.is_legal(&m) {
                self.tree.goto_mainline_ply(self.ply);
            }
            self.tree.play_move(m.clone());
            self.free_redo_stack.clear();
            self.commit_live_move(m.clone());
            self.ply += 1;
            self.play_move_sound(&self.game.positions[self.ply], &m);
            if self.settings.tts_enabled {
                if let Some(san) = self.game.sans.get(self.ply - 1) {
                    self.voice.speak(san_to_spoken(san, self.settings.language), self.settings.tts_rate);
                }
            }
            if self.game.positions[self.ply].is_game_over() && self.play_vs_engine.is_some() {
                self.show_game_over = true;
            }
            self.trigger_live();
            if caps.allow_live_tools {
                if self.compare_enabled {
                    self.trigger_compare_live();
                }
                self.maybe_trigger_tablebase();
                if self.ai_auto_explain {
                    self.request_ai_explain(self.ply, false);
                }
            }
            self.maybe_trigger_engine_move();
            return;
        }
        // Otherwise create/extend nested variation in MoveTree + exploration view.
        if !self.tree.current_node().pos.is_legal(&m) && self.explore.is_none() {
            self.tree.goto_mainline_ply(self.ply);
        }
        self.tree.play_move(m.clone());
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
            if er.positions[eply].is_none() {
                if !self.live_lines.is_empty() {
                    er.positions[eply] = Some(self.live_lines.clone());
                } else if let Some(lines) = self.review.positions.get(eply).and_then(|o| o.as_ref()) {
                    er.positions[eply] = Some(lines.clone());
                }
            }
            er.recompute_with_config(&eg, &self.book, &self.settings.classification);
        }
        self.play_move_sound(&eg.positions[eply + 1], &m);
        if self.settings.tts_enabled {
            if let Some(san) = eg.sans.get(eply) {
                self.voice.speak(san_to_spoken(san, self.settings.language), self.settings.tts_rate);
            }
        }
        self.explore = Some((eply + 1, eg));
        self.board_state.reset_selection();
        self.live_enabled = true;
        self.trigger_live();
        if self.compare_enabled {
            self.trigger_compare_live();
        }
        self.maybe_trigger_tablebase();
        if self.show_threat {
            self.trigger_threat();
        }
        if self.ai_auto_explain {
            self.request_ai_explain(eply + 1, false);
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
            self.compare_enabled = false;
            if let Some(w) = &mut self.compare_live {
                w.stop();
            }
        }
        self.trigger_live();
    }

    fn load_game(&mut self, g: GameRecord) {
        self.time_machine_backup = None;
        self.load_game_keeping_tm(g);
    }

    pub(super) fn load_game_keeping_tm(&mut self, g: GameRecord) {
        if let Some(r) = self.review_runner.take() {
            r.cancel();
        }
        self.replay_playing = false;
        self.replay_next_at = None;
        self.replay_step_start = None;
        self.cancel_engine_move();
        self.premove_queue.clear();
        self.free_redo_stack.clear();
        self.explore = None;
        self.explore_review = None;
        self.tree = MoveTree::from_game(&g);
        self.game = g;
        self.ply = 0;
        self.manual_outcome = None;
        self.prev_review = None;
        self.review_engine_label = None;
        self.reviewed_engines.clear();
        self.ai_move_notes.clear();
        self.ai_reply = None;
        self.tb_cache = None;
        self.tb_last_requested = None;
        self.review = GameReview::empty(self.game.len());
        self.review.recompute_with_config(&self.game, &self.book, &self.settings.classification);
        self.board_state.reset_selection();
        self.board_state.clear_annotations();
        self.flipped = false;
        self.trigger_live();
        if self.compare_enabled {
            self.trigger_compare_live();
        }
        self.maybe_trigger_tablebase();
        if self.show_threat {
            self.trigger_threat();
        }
    }

    fn trigger_live(&mut self) {
        self.live_lines.clear();
        self.live_depth = 0;
        self.live_nps = 0;
        if !self.live_enabled && self.explore.is_none() {
            self.live_active = false;
            self.live.release();
            return;
        }
        let pos = self.active_pos().clone();
        let hist = self.active_history();
        let live_depth = if self.hw.is_low_end() { 14 } else { 18 };
        let live_ms = if self.hw.is_low_end() {
            2000
        } else {
            2500
        };
        let limits = Limits::depth(live_depth).with_movetime(live_ms);
        let smart = self.play_vs_engine.is_some() && self.analysis_mode;
        let mpv = if smart {
            10
        } else if self.explore.is_some() {
            self.multipv.max(2)
        } else {
            self.multipv
        };
        self.live_active = true;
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
        let threads = if self.hw.is_low_end() { 1 } else { (self.hw.logical_cores / 4).clamp(1, 4) };
        let hash_mb = if self.hw.is_low_end() { 32 } else { 64 };
        let opts = self.uci_opts_for(&choice, threads, hash_mb);
        self.live = LiveWorker::spawn_with_options(choice, opts);
        self.trigger_live();
    }

    fn start_review(&mut self) {
        if self.game.is_empty() {
            self.set_toast("Load or play a game first.", true);
            return;
        }
        if let Some(r) = self.review_runner.take() {
            r.cancel();
        }
        self.live.release();
        if let Some(w) = &mut self.compare_live {
            w.release();
        }
        self.board_state.reset_selection();
        checkpoint::clear_checkpoint();
        self.replay_playing = false;
        self.replay_next_at = None;
        self.replay_step_start = None;
        if let Some(prev_eng) = self.review_engine_label.clone() {
            if prev_eng != self.engine_choice.label() && self.review.positions.iter().any(|p| p.is_some()) {
                self.prev_review = Some((prev_eng, self.review.clone()));
            }
        }
        self.goto_ply(0);
        self.review = GameReview::empty(self.game.len());
        self.review.recompute_with_config(&self.game, &self.book, &self.settings.classification);

        // Analyze all positions so opening blunders inside TSV book lines are never masked.
        let mut tasks = Vec::with_capacity(self.game.len() + 1);
        for i in 0..=self.game.len() {
            tasks.push(ReviewTask {
                index: i,
                pos: self.game.positions[i].clone(),
                history: self.game.history_before(i),
            });
        }
        let (preset_depth, preset_ms, preset_mpv) = self.settings.review_preset.params(self.review_depth);
        let base_depth = if self.settings.review_preset == rukh::settings::ReviewPreset::Custom {
            self.review_depth
        } else {
            preset_depth
        };
        let depth = match self.engine_choice {
            EngineChoice::Lite => base_depth.min(10),
            EngineChoice::Pro => base_depth.min(14),
            EngineChoice::Uci(_) => base_depth,
        };
        // Scale time limit with chosen preset/depth so high-depth reviews can actually reach target depth.
        let ms = if self.hw.is_low_end() {
            preset_ms.min(2500)
        } else {
            preset_ms
        };
        let limits = Limits::depth(depth).with_movetime(ms);
        let hash_mb = if self.hw.is_low_end() { 32 } else { 64 };
        let opts = self.uci_opts_for(&self.engine_choice, 1, hash_mb);
        let mpv = preset_mpv.max(2);
        self.review_ckpt_meta = Some((depth, ms, mpv));
        self.review_runner = Some(ReviewRunner::start_with_options(
            self.engine_choice.clone(),
            self.review_workers,
            opts,
            tasks,
            limits,
            mpv,
        ));
        let eng_lbl = self.engine_choice.label();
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
        self.poll_batch(ctx);

        // Compare 2nd engine events (#5).
        if let Some(cw) = &self.compare_live {
            while let Ok(ev) = cw.rx.try_recv() {
                match ev {
                    LiveEvent::EngineName(n) => self.compare_engine_name = n,
                    LiveEvent::Info { job, info } if job == cw.current_job => {
                        self.compare_depth = info.depth;
                        self.compare_nps = info.nps;
                        let idx = info.multipv.saturating_sub(1);
                        if idx >= self.compare_lines.len() {
                            self.compare_lines.resize_with(idx + 1, || PvLine {
                                score: info.score,
                                depth: info.depth,
                                pv: vec![],
                            });
                        }
                        self.compare_lines[idx] = PvLine {
                            score: info.score,
                            depth: info.depth,
                            pv: info.pv,
                        };
                        need_repaint = true;
                    }
                    LiveEvent::Done { job, lines } if job == cw.current_job => {
                        self.compare_lines = lines;
                        need_repaint = true;
                    }
                    _ => {}
                }
            }
        }

        // Syzygy Tablebase response (#3).
        if let Some(rx) = &self.tb_rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.tb_rx = None;
                    if let Ok(info) = res {
                        self.tb_cache = Some(info);
                    }
                    need_repaint = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.tb_rx = None;
                    need_repaint = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        // Opt-in Update Checker response (#49).
        if let Some(rx) = &self.update_rx {
            if let Ok(rep) = rx.try_recv() {
                self.update_rx = None;
                self.update_report = Some(rep);
                need_repaint = true;
            }
        }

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
                        // In explore/custom mode, wait for LiveEvent::Done (max 3s) before
                        // showing the move badge so it doesn't flash or change mid-search.
                        if self.explore.is_none()
                            && self.play_vs_engine.is_some()
                            && self.analysis_mode
                        {
                            self.live_review_update();
                        }
                    }
                    need_repaint = true;
                }
                LiveEvent::Done { job, lines } if job == self.live.current_job => {
                    self.live_active = false;
                    self.live_lines = lines;
                    if let (Some((eply, eg)), Some(er)) = (&self.explore, &mut self.explore_review) {
                        if *eply < er.positions.len() {
                            er.positions[*eply] = Some(self.live_lines.clone());
                            if *eply > 0 && er.positions[*eply - 1].is_none() {
                                let seeded_prev: Vec<PvLine> = self
                                    .live_lines
                                    .iter()
                                    .map(|l| PvLine {
                                        score: l.score.negate(),
                                        depth: l.depth,
                                        pv: eg.moves.get(*eply - 1).cloned().into_iter().chain(l.pv.iter().cloned()).collect(),
                                    })
                                    .collect();
                                er.positions[*eply - 1] = Some(seeded_prev);
                            }
                            er.recompute_with_config(eg, &self.book, &self.settings.classification);
                        }
                    } else if self.play_vs_engine.is_some() && self.analysis_mode {
                        self.live_review_update();
                    }
                    need_repaint = true;
                }
                LiveEvent::Error { job, msg } => {
                    if job == self.live.current_job {
                        self.live_active = false;
                    }
                    self.set_toast(msg, true);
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
                self.review.recompute_with_config(&self.game, &self.book, &self.settings.classification);
                need_repaint = true;
            }
            if finished {
                let secs = runner.started.elapsed().as_secs_f32();
                self.review_status = Some(format!("Review finished in {secs:.1}s"));
                self.review.recompute_with_config(&self.game, &self.book, &self.settings.classification);
                // Sync accurate deep-review Top 3 counts & priority order back into Quick Review cache.
                let gw = self.game.player(Color::White);
                let gb = self.game.player(Color::Black);
                let gl = self.game.len();
                if let Some(m_idx) = self.import_results.iter().position(|it| {
                    it.game.len() == gl
                        && it.game.player(Color::White).eq_ignore_ascii_case(&gw)
                        && it.game.player(Color::Black).eq_ignore_ascii_case(&gb)
                }) {
                    let gw = self.game.player(Color::White);
                    let gb = self.game.player(Color::Black);
                    let searched_l = self.import_user.trim().to_lowercase();
                    let target_side: Option<Color> = if !searched_l.is_empty() {
                        if gw.trim().to_lowercase() == searched_l {
                            Some(Color::White)
                        } else if gb.trim().to_lowercase() == searched_l {
                            Some(Color::Black)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    let mut counts: std::collections::HashMap<MoveClass, (usize, usize)> = std::collections::HashMap::new();
                    for (i_m, m) in self.review.moves.iter().enumerate() {
                        if let Some(side) = target_side {
                            let is_white_mv = i_m % 2 == 0;
                            if (side == Color::White && !is_white_mv) || (side == Color::Black && is_white_mv) {
                                continue;
                            }
                        }
                        if let Some(mv) = m.as_ref() {
                            let entry = counts.entry(mv.class).or_insert((0, i_m + 1));
                            entry.0 += 1;
                        }
                    }
                    let res_str = self.game.result();
                    let is_win = match target_side {
                        Some(Color::White) => res_str == "1-0",
                        Some(Color::Black) => res_str == "0-1",
                        None => res_str == "1-0" || res_str == "0-1",
                    };
                    let priority = |c: MoveClass| -> i32 {
                        match c {
                            MoveClass::Brilliant => 100,
                            MoveClass::Great => 80,
                            MoveClass::Best => 70,
                            MoveClass::Blunder => if is_win { 10 } else { 65 },
                            MoveClass::Mistake => if is_win { 12 } else { 55 },
                            MoveClass::Miss => 50,
                            MoveClass::Forced => 40,
                            MoveClass::Inaccuracy => 35,
                            MoveClass::Excellent => if is_win { 62 } else { 25 },
                            MoveClass::Good => if is_win { 58 } else { 15 },
                            MoveClass::Book => 5,
                        }
                    };
                    let mut ranked: Vec<(MoveClass, usize, usize)> = counts
                        .into_iter()
                        .filter(|(c, (cnt, _))| *cnt > 0 && *c != MoveClass::Book)
                        .map(|(c, (cnt, first_ply))| (c, cnt, first_ply))
                        .collect();
                    ranked.sort_by(|a, b| priority(b.0).cmp(&priority(a.0)).then_with(|| b.1.cmp(&a.1)));
                    ranked.truncate(3);
                    let pb_id = egui::Id::new(("pb_scan_state", m_idx));
                    let state = std::sync::Arc::new(std::sync::Mutex::new(Some(Some(ranked))));
                    ctx.data_mut(|d| d.insert_temp(pb_id, state));
                }
                need_repaint = true;
            }
        }
        if let Some(_idx) = latest_ply {
            if !finished {
                if let Some(r) = &self.review_runner {
                    if r.done % 5 == 0 {
                        self.save_current_review_checkpoint();
                    }
                }
            }
        }
        if finished {
            self.review_runner = None;
            checkpoint::clear_checkpoint();
            self.pending_checkpoint = None;
            let eng_label = self
                .review_engine_label
                .clone()
                .unwrap_or_else(|| self.engine_choice.label());
            self.review_history.record_with_depth(&self.game, &self.review, &eng_label, self.review_depth);
            self.goto_ply(0);
            self.set_toast(format!("Review complete ({eng_label})."), false);
            if self.ai_auto_explain && self.ply > 0 {
                self.request_ai_explain(self.ply, false);
            }
        }

        // Groq AI explanation response.
        if let Some(rx) = &self.ai_rx {
            match rx.try_recv() {
                Ok((p, res)) => {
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
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.ai_rx = None;
                    self.ai_reply = Some("AI Error: request thread disconnected.".into());
                    need_repaint = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        // Full Engine vs Engine background simulation finished.
        if let Some(rx) = &self.eve_sim_rx {
            match rx.try_recv() {
                Ok(sim_game) => {
                    self.eve_sim_rx = None;
                    self.eve_sim_progress = None;
                    self.load_game(sim_game);
                    self.goto_ply(0);
                    self.set_toast("Engine match simulated. Browse moves from start to end.", false);
                    need_repaint = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.eve_sim_rx = None;
                    self.eve_sim_progress = None;
                    self.set_toast("Engine match simulation ended unexpectedly.", true);
                    need_repaint = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        // Engine reply in Play vs Engine or Engine vs Engine mode.
        if let Some(rx) = &self.engine_move_rx {
            match rx.try_recv() {
                Ok((gen, mv_opt)) => {
                    self.engine_move_rx = None;
                    self.engine_move_stop = None;
                    let now = ctx.input(|i| i.time);
                    if gen == self.engine_move_gen {
                        if let Some(m) = mv_opt {
                            let is_legal_now = self.explore.is_none()
                                && self.ply == self.game.len()
                                && self.game.positions.get(self.ply).is_some_and(|p| p.is_legal(&m));
                            if is_legal_now {
                                self.commit_live_move(m.clone());
                                self.ply += 1;
                                if !self.tree.current_node().pos.is_legal(&m) {
                                    self.tree.goto_mainline_ply(self.ply.saturating_sub(1));
                                }
                                self.tree.play_move(m.clone());
                                let game_over = if let Some(pos_after) = self.game.positions.get(self.ply).cloned() {
                                    self.play_move_sound(&pos_after, &m);
                                    pos_after.is_game_over()
                                } else {
                                    false
                                };
                                if game_over && (self.play_vs_engine.is_some() || self.engine_match.is_some()) {
                                    self.show_game_over = true;
                                }
                                self.trigger_live();
                                if !self.premove_queue.is_empty() && !game_over {
                                    if let Some(pos_after) = self.game.positions.get(self.ply) {
                                        let (pf, pt) = self.premove_queue.remove(0);
                                        let legal = pos_after.legal_moves();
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
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.engine_move_rx = None;
                    self.engine_move_stop = None;
                    self.set_toast("Engine move worker disconnected.", true);
                    need_repaint = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        // Engine vs Engine turn scheduler with human-like delay.
        if self.engine_move_rx.is_none() && self.explore.is_none() && self.ply == self.game.len() {
            if let Some(pos) = self.game.positions.get(self.ply).cloned() {
                if let Some(em) = &mut self.engine_match {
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
                            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                            let stop_bg = stop.clone();
                            let (tx, rx) = mpsc::channel();
                            let spawned = std::thread::Builder::new()
                                .name("eve-move".into())
                                .spawn(move || {
                                    let mv = match choice.create(1, 32) {
                                        Ok(mut eng) => eng
                                            .analyze(&pos, &hist, &Limits::depth(depth).with_movetime(ms), 1, &stop_bg, &mut |_| {})
                                            .ok()
                                            .and_then(|lines| lines.into_iter().next())
                                            .and_then(|l| l.pv.into_iter().next()),
                                        Err(_) => None,
                                    };
                                    let _ = tx.send((gen, mv));
                                });
                            if spawned.is_ok() {
                                self.engine_move_stop = Some(stop);
                                self.engine_move_rx = Some(rx);
                            } else {
                                em.paused = true;
                                self.set_toast("Failed to start engine vs engine thread.", true);
                            }
                            need_repaint = true;
                        }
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

        // Opening book download / background local load.
        if let Some(rx) = &self.book_dl {
            match rx.try_recv() {
                Ok(res) => {
                    if let Ok(book) = res {
                        self.book = book;
                        self.review.recompute_with_config(&self.game, &self.book, &self.settings.classification);
                    }
                    self.book_dl = None;
                    need_repaint = true;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.book_dl = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }

        // Incoming `rukh://import?...` browser deep links.
        if self.import_rx.is_none() {
            let next_target = self
                .pending_uris
                .lock()
                .ok()
                .and_then(|mut q| if q.is_empty() { None } else { Some(q.remove(0)) });
            if let Some(target) = next_target {
                self.import_tab = ImportTab::PgnOrUrl;
                self.import_pgn = target.clone();
                self.import_err = None;
                self.set_toast("Importing game from browser...", false);
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(import_url_or_pgn(&target));
                });
                self.import_rx = Some(rx);
                need_repaint = true;
            }
        }

        // Game import.
        if let Some(rx) = &self.import_rx {
            match rx.try_recv() {
                Ok(res) => {
                    match res {
                        Ok(list) => {
                            if list.len() == 1 {
                                let g = list[0].game.clone();
                                let searched = self.import_user.trim().to_lowercase();
                                let flip_to_black = self.import_tab != ImportTab::PgnOrUrl
                                    && !searched.is_empty()
                                    && g.headers
                                        .iter()
                                        .any(|(k, v)| k.eq_ignore_ascii_case("Black") && v.trim().to_lowercase() == searched);
                                self.reset_workspace_modes();
                                self.set_analysis_mode(false);
                                self.load_game(g);
                                self.flipped = flip_to_black;
                                self.go_to_screen(Screen::Workspace);
                                self.show_import = false;
                                self.import_results.clear();
                                self.start_review();
                            } else {
                                self.import_results = list;
                            }
                            self.import_err = None;
                        }
                        Err(e) => {
                            self.import_err = Some(e.clone());
                            self.set_toast(e, true);
                            if self.screen == Screen::Home && !self.show_import {
                                self.show_import = true;
                                self.import_tab = ImportTab::PgnOrUrl;
                            }
                        }
                    }
                    self.import_rx = None;
                    need_repaint = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let msg = "Import worker disconnected unexpectedly.".to_string();
                    self.import_err = Some(msg.clone());
                    self.set_toast(msg, true);
                    self.import_rx = None;
                    need_repaint = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        // Stockfish download.
        if let Some(rx) = &self.sf_dl_rx {
            match rx.try_recv() {
                Ok(res) => {
                    match res {
                        Ok(path) => {
                            let is_sf = path
                                .file_stem()
                                .map(|s| s.to_string_lossy().to_lowercase().contains("stockfish"))
                                .unwrap_or(false);
                            let choice = EngineChoice::Uci(path);
                            if !self.available_engines.contains(&choice) {
                                if is_sf {
                                    self.available_engines.insert(0, choice.clone());
                                } else {
                                    self.available_engines.push(choice.clone());
                                }
                            }
                            if is_sf {
                                self.compare_choice = EngineChoice::Pro;
                                self.compare_engine_name = self.compare_choice.label();
                            }
                            let label = choice.label();
                            self.switch_engine(choice);
                            let msg = format!("{label} installed and activated.");
                            self.sf_dl_status = Some(msg.clone());
                            self.set_toast(msg, false);
                        }
                        Err(e) => {
                            let msg = format!("Download failed: {e}");
                            self.sf_dl_status = Some(msg.clone());
                            self.set_toast(msg, true);
                        }
                    }
                    self.sf_dl_rx = None;
                    need_repaint = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let msg = "Download failed: worker thread disconnected.".to_string();
                    self.sf_dl_status = Some(msg.clone());
                    self.set_toast(msg, true);
                    self.sf_dl_rx = None;
                    need_repaint = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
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
            || (self.live_enabled && self.live_active)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        if self.any_modal_open() || ctx.wants_keyboard_input() {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.board_state.clear_annotations();
            self.board_state.reset_selection();
            self.premove_queue.clear();
            return;
        }
        let scroll = ctx.input(|i| i.raw_scroll_delta.y);
        let over_board = ctx
            .pointer_latest_pos()
            .map(|p| self.last_board_rect.contains(p))
            .unwrap_or(false);
        if over_board && scroll.abs() > 14.0 && self.review_runner.is_none() {
            if scroll > 0.0 {
                let mut moved_explore = false;
                let mut exit_explore = false;
                let mut in_explore = false;
                if let Some((ep, _)) = &mut self.explore {
                    in_explore = true;
                    if *ep > self.ply + 1 {
                        *ep -= 1;
                        moved_explore = true;
                    } else {
                        exit_explore = true;
                    }
                }
                if moved_explore {
                    self.trigger_live();
                } else if exit_explore {
                    self.explore = None;
                    self.explore_review = None;
                    self.tree.goto_mainline_ply(self.ply);
                    self.board_state.reset_selection();
                    self.trigger_live();
                } else if !in_explore && self.ply > 0 {
                    self.goto_ply(self.ply - 1);
                }
            } else if scroll < 0.0 {
                let mut moved_explore = false;
                let mut in_explore = false;
                if let Some((ep, eg)) = &mut self.explore {
                    in_explore = true;
                    if *ep < eg.len() {
                        *ep += 1;
                        moved_explore = true;
                    }
                }
                if moved_explore {
                    self.trigger_live();
                } else if !in_explore && self.ply < self.game.len() {
                    self.goto_ply(self.ply + 1);
                }
            }
        }

        // Fullscreen toggle (F11) and exit (Escape).
        if ctx.input(|i| i.key_pressed(Key::F11)) {
            self.board_fullscreen = !self.board_fullscreen;
        }
        if self.board_fullscreen && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.board_fullscreen = false;
        }

        // Standard desktop shortcuts: Ctrl+O (Import), Ctrl+H (History), Ctrl+N (New Board), Ctrl+Shift+C (Copy FEN), Ctrl+Z (Undo), Ctrl+Y / Ctrl+Shift+Z (Redo).
        let (ctrl_o, ctrl_h, ctrl_n, ctrl_shift_c, ctrl_z, ctrl_redo) = ctx.input(|i| {
            let cmd = i.modifiers.ctrl || i.modifiers.command;
            (
                cmd && !i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::O),
                cmd && !i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::H),
                cmd && !i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::N),
                cmd && i.modifiers.shift && !i.modifiers.alt && i.key_pressed(Key::C),
                cmd && !i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::Z),
                cmd && !i.modifiers.alt && (i.key_pressed(Key::Y) || (i.modifiers.shift && i.key_pressed(Key::Z))),
            )
        });
        let mode = self.workspace_mode();
        let caps = self.workspace_caps();
        if ctrl_z && caps.allow_explore_branching && self.explore.is_some() {
            let mut exit_explore = false;
            let mut undone = false;
            if let Some((ep, eg)) = &mut self.explore {
                if *ep > 0 {
                    *ep -= 1;
                    eg.truncate(*ep);
                    if let Some(er) = &mut self.explore_review {
                        er.positions.truncate(*ep + 1);
                        er.moves.truncate(*ep);
                    }
                    undone = true;
                } else {
                    exit_explore = true;
                }
            }
            if undone {
                self.board_state.reset_selection();
                self.trigger_live();
            } else if exit_explore {
                self.explore = None;
                self.explore_review = None;
                self.tree.goto_mainline_ply(self.ply);
                self.board_state.reset_selection();
                self.trigger_live();
            }
        } else if ctrl_z
            && matches!(mode, WorkspaceMode::AnalysisBoard)
            && self.explore.is_none()
            && self.game.source == rukh::game::GameSource::Free
            && !self.game.is_empty()
        {
            if let Some(last_m) = self.game.moves.last().cloned() {
                self.free_redo_stack.push(last_m);
                let new_len = self.game.len().saturating_sub(1);
                self.game.truncate(new_len);
                self.review.positions.truncate(new_len + 1);
                self.review.moves.truncate(new_len);
                self.ply = new_len;
                self.tree.goto_mainline_ply(new_len);
                self.board_state.reset_selection();
                self.trigger_live();
            }
        } else if ctrl_redo
            && matches!(mode, WorkspaceMode::AnalysisBoard)
            && self.explore.is_none()
            && self.game.source == rukh::game::GameSource::Free
            && self.ply == self.game.len()
        {
            if let Some(redo_m) = self.free_redo_stack.pop() {
                if self.active_pos().is_legal(&redo_m) {
                    if !self.tree.current_node().pos.is_legal(&redo_m) {
                        self.tree.goto_mainline_ply(self.ply);
                    }
                    self.tree.play_move(redo_m.clone());
                    self.game.push_move(redo_m.clone());
                    let n = self.game.len();
                    if self.review.positions.len() < n + 1 {
                        self.review.positions.resize(n + 1, None);
                    }
                    if self.review.moves.len() < n {
                        self.review.moves.resize(n, None);
                    }
                    self.ply = n;
                    self.play_move_sound(&self.game.positions[n], &redo_m);
                    self.board_state.reset_selection();
                    self.trigger_live();
                } else {
                    self.free_redo_stack.clear();
                }
            }
        }
        if ctrl_o && caps.allow_shortcuts_editing {
            self.show_import = true;
        }
        if ctrl_h && caps.allow_shortcuts_editing {
            self.show_history = true;
        }
        if ctrl_n && caps.allow_shortcuts_editing {
            self.reset_workspace_modes();
            self.load_game(GameRecord::default());
            self.set_toast("New board started.", false);
        }
        if ctrl_shift_c {
            let fen = shakmaty::fen::Fen::from_position(self.active_pos().clone(), shakmaty::EnPassantMode::Legal).to_string();
            ctx.copy_text(fen);
            self.set_toast("FEN copied to clipboard.", false);
        }

        // Dynamic OS window title reflecting active screen or loaded game.
        let want_title = match self.screen {
            Screen::Home => "Rukh — Chess Analyzer".to_string(),
            Screen::PlaySetup => "Rukh — Play vs Engine".to_string(),
            Screen::ReviewHub => "Rukh — Review Game".to_string(),
            Screen::Training => "Rukh — Training & Puzzles".to_string(),
            Screen::CustomPos => "Rukh — Custom Position".to_string(),
            Screen::EngineVsEngine => "Rukh — Engine vs Engine".to_string(),
            Screen::BatchSummary => "Rukh — Batch Review".to_string(),
            Screen::Journey => "Rukh — Chess Journey".to_string(),
            Screen::ClipStudio => "Rukh — Clip Studio".to_string(),
            Screen::Workspace => {
                if !self.game.is_empty() {
                    format!(
                        "Rukh — {} vs {}",
                        self.game.player(Color::White),
                        self.game.player(Color::Black)
                    )
                } else {
                    "Rukh — Analysis Board".to_string()
                }
            }
        };
        let title_id = egui::Id::new("last_win_title");
        let changed = ctx.data_mut(|d| {
            let prev = d.get_temp::<String>(title_id);
            if prev.as_deref() != Some(want_title.as_str()) {
                d.insert_temp(title_id, want_title.clone());
                true
            } else {
                false
            }
        });
        if changed {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(want_title));
        }

        let (left, right, home, end, flip, space, rev, imp, threat, heat, mute) = ctx.input(|i| {
            let plain = !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command;
            (
                plain && i.key_pressed(Key::ArrowLeft),
                plain && i.key_pressed(Key::ArrowRight),
                plain && i.key_pressed(Key::Home),
                plain && i.key_pressed(Key::End),
                plain && i.key_pressed(Key::F),
                plain && i.key_pressed(Key::Space),
                plain && i.key_pressed(Key::R),
                plain && i.key_pressed(Key::I),
                plain && i.key_pressed(Key::T),
                plain && i.key_pressed(Key::H),
                plain && i.key_pressed(Key::M),
            )
        });

        if left {
            let mut in_explore = false;
            let mut moved_explore = false;
            let mut exit_explore = false;
            if let Some((ep, _)) = &mut self.explore {
                in_explore = true;
                if *ep > 0 {
                    *ep -= 1;
                    moved_explore = true;
                } else {
                    exit_explore = true;
                }
            }
            if moved_explore {
                self.trigger_live();
            } else if exit_explore {
                self.explore = None;
                self.explore_review = None;
                self.tree.goto_mainline_ply(self.ply);
                self.trigger_live();
            } else if !in_explore && self.ply > 0 {
                self.goto_ply(self.ply - 1);
            }
        } else if right {
            let mut in_explore = false;
            let mut moved_explore = false;
            if let Some((ep, eg)) = &mut self.explore {
                in_explore = true;
                if *ep < eg.len() {
                    *ep += 1;
                    moved_explore = true;
                }
            }
            if moved_explore {
                self.trigger_live();
            } else if !in_explore && self.ply < self.game.len() {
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
        } else if space && caps.allow_live_tools {
            self.live_enabled = !self.live_enabled;
            self.trigger_live();
        } else if rev {
            if let Some(r) = self.review_runner.take() {
                r.cancel();
                self.review_status = Some("Review cancelled".into());
                self.set_toast("Review cancelled.", false);
            } else if caps.show_review_button {
                self.start_review();
            }
        } else if imp && caps.allow_shortcuts_editing {
            self.show_import = !self.show_import;
        } else if threat && caps.allow_live_tools {
            self.show_threat = !self.show_threat;
            if self.show_threat {
                self.trigger_threat();
            }
        } else if heat && caps.allow_live_tools {
            self.show_heatmap = !self.show_heatmap;
        } else if mute {
            self.sound.enabled = !self.sound.enabled;
            self.settings.sound_enabled = self.sound.enabled;
            self.settings.save();
            self.set_toast(if self.sound.enabled { "Sound enabled." } else { "Sound muted." }, false);
        }
    }

    fn current_window_subtitle(&self) -> String {
        match self.screen {
            Screen::Home => "Home".to_string(),
            Screen::PlaySetup => "Play vs Engine".to_string(),
            Screen::ReviewHub => "Review Game".to_string(),
            Screen::Training => "Training & Puzzles".to_string(),
            Screen::CustomPos => "Custom Position".to_string(),
            Screen::EngineVsEngine => "Engine vs Engine".to_string(),
            Screen::BatchSummary => "Batch Review".to_string(),
            Screen::Journey => "Chess Journey".to_string(),
            Screen::ClipStudio => "Clip Studio".to_string(),
            Screen::Workspace => {
                if !self.game.is_empty() {
                    format!(
                        "{} vs {}",
                        self.game.player(Color::White),
                        self.game.player(Color::Black)
                    )
                } else {
                    "Analysis Board".to_string()
                }
            }
        }
    }

    fn draw_title_bar(&mut self, ctx: &egui::Context) {
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let subtitle = self.current_window_subtitle();
        let bar_h = 38.0_f32;
        egui::TopBottomPanel::top("rukh_custom_titlebar")
            .exact_height(bar_h)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(SIDEBAR_BG)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, 0)),
            )
            .show(ctx, |ui| {
                let full_rect = ui.max_rect();
                let btn_w = 38.0_f32;
                let btn_h = 28.0_f32;
                let controls_w = btn_w * 3.0 + 16.0;

                // Drag zone across the entire bar except window buttons.
                let drag_rect = egui::Rect::from_min_max(
                    full_rect.min,
                    Pos2::new((full_rect.right() - controls_w).max(full_rect.left()), full_rect.bottom()),
                );
                let drag_resp = ui.interact(
                    drag_rect,
                    egui::Id::new("rukh_titlebar_drag"),
                    Sense::click_and_drag(),
                );
                if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if drag_resp.double_clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                }

                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = SPACE_SM;
                    if let Some(tex) = &self.app_icon_tex {
                        ui.image((tex.id(), Vec2::splat(18.0)));
                    }
                    egui::Frame::new()
                        .fill(ACCENT.gamma_multiply(0.18))
                        .stroke(Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.65)))
                        .corner_radius(CornerRadius::same(RADIUS_SM))
                        .inner_margin(egui::Margin::symmetric(SPACE_SM as i8, 2))
                        .show(ui, |ui| {
                            ui.label(RichText::new("RUKH").strong().size(11.0).color(ACCENT));
                        });
                    ui.label(RichText::new("|").color(Color32::from_gray(80)));
                    ui.add(
                        egui::Label::new(
                            RichText::new(subtitle)
                                .size(12.5)
                                .color(Color32::from_rgb(218, 215, 208)),
                        )
                        .truncate(),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = SPACE_XS;

                        let draw_win_btn = |ui: &mut Ui, id_salt: &str, kind: u8, hover_bg: Color32, tip: &str| -> bool {
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(btn_w, btn_h), Sense::click());
                            let hovered = resp.hovered();
                            let down = resp.is_pointer_button_down_on();
                            if hovered {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let bg = if down {
                                hover_bg.gamma_multiply(0.85)
                            } else if hovered {
                                hover_bg
                            } else {
                                Color32::from_rgb(30, 29, 26)
                            };
                            let border = if hovered {
                                if kind == 2 {
                                    Color32::from_rgb(235, 95, 90)
                                } else {
                                    ACCENT.gamma_multiply(0.75)
                                }
                            } else {
                                Color32::from_rgb(52, 50, 45)
                            };
                            let ic_col = if hovered {
                                Color32::WHITE
                            } else {
                                Color32::from_rgb(205, 203, 198)
                            };
                            let p = ui.painter_at(r);
                            p.rect(
                                r,
                                CornerRadius::same(RADIUS_SM),
                                bg,
                                Stroke::new(1.0_f32, border),
                                egui::StrokeKind::Inside,
                            );
                            let c = r.center();
                            let st = Stroke::new(1.5_f32, ic_col);
                            match kind {
                                0 => {
                                    // Minimize line
                                    p.line_segment(
                                        [Pos2::new(c.x - 5.0, c.y + 0.5), Pos2::new(c.x + 5.0, c.y + 0.5)],
                                        st,
                                    );
                                }
                                1 => {
                                    // Maximize / Restore square
                                    if is_maximized {
                                        let back = egui::Rect::from_center_size(Pos2::new(c.x + 1.5, c.y - 1.5), Vec2::splat(7.5));
                                        let front = egui::Rect::from_center_size(Pos2::new(c.x - 1.5, c.y + 1.5), Vec2::splat(7.5));
                                        p.rect_stroke(back, CornerRadius::same(1), st, egui::StrokeKind::Inside);
                                        p.rect(front, CornerRadius::same(1), bg, st, egui::StrokeKind::Inside);
                                    } else {
                                        let sq = egui::Rect::from_center_size(c, Vec2::splat(9.0));
                                        p.rect_stroke(sq, CornerRadius::same(1), st, egui::StrokeKind::Inside);
                                    }
                                }
                                _ => {
                                    // Close X
                                    p.line_segment([Pos2::new(c.x - 4.5, c.y - 4.5), Pos2::new(c.x + 4.5, c.y + 4.5)], st);
                                    p.line_segment([Pos2::new(c.x + 4.5, c.y - 4.5), Pos2::new(c.x - 4.5, c.y + 4.5)], st);
                                }
                            }
                            let _ = id_salt;
                            resp.on_hover_text(tip).clicked()
                        };

                        if draw_win_btn(ui, "win_close", 2, Color32::from_rgb(202, 56, 52), "Close") {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if draw_win_btn(
                            ui,
                            "win_max",
                            1,
                            Color32::from_rgb(48, 56, 44),
                            if is_maximized { "Restore" } else { "Maximize" },
                        ) {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                        }
                        if draw_win_btn(ui, "win_min", 0, Color32::from_rgb(48, 46, 42), "Minimize") {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                    });
                });
            });
    }

    fn board_fs_progress(&self, ctx: &egui::Context) -> f32 {
        let target = self.screen == Screen::Workspace && self.board_fullscreen;
        let raw = ctx.animate_bool_with_time(egui::Id::new("board_fs_anim"), target, 0.28);
        raw * raw * (3.0 - 2.0 * raw)
    }

    pub(super) fn draw_nav_sidebar(&mut self, ctx: &egui::Context) {
        let fs_t = self.board_fs_progress(ctx);
        if fs_t >= 0.995 {
            return;
        }
        let lang = self.settings.language;
        let compact_target = ctx.screen_rect().width() < 1080.0;
        let t_compact = ctx.animate_bool_with_time(egui::Id::new("nav_sidebar_compact"), compact_target, 0.18);
        let side_w = egui::lerp(184.0_f32..=56.0_f32, t_compact) * (1.0 - fs_t);
        let compact = t_compact > 0.5;

        egui::SidePanel::left("nav_sidebar")
            .resizable(false)
            .exact_width(side_w.max(1.0))
            .frame(
                egui::Frame::new()
                    .fill(SIDEBAR_BG)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(SPACE_SM as i8, SPACE_MD as i8)),
            )
            .show(ctx, |ui| {
                if fs_t > 0.005 {
                    ui.multiply_opacity(1.0 - fs_t);
                }
                ui.set_clip_rect(ui.max_rect());
                ui.spacing_mut().item_spacing.y = SPACE_XS;
                // Brand header.
                let brand_resp = ui.horizontal(|ui| {
                    if let Some(tex) = &self.app_icon_tex {
                        ui.image((tex.id(), Vec2::splat(if compact { 28.0 } else { 26.0 })));
                    }
                    if !compact {
                        ui.label(RichText::new("RUKH").strong().size(19.0).color(Color32::WHITE));
                    }
                });
                let br = ui.interact(brand_resp.response.rect, egui::Id::new("nav_brand_click"), Sense::click());
                if br.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if br.clicked() {
                    self.go_to_screen(Screen::Home);
                }

                ui.add_space(SPACE_MD);

                // Helper closure for clean Chess.com-style flat sidebar nav rows.
                let draw_item = |ui: &mut Ui, id_salt: &str, icon: Option<egui::TextureId>, label: &str, active: bool| -> bool {
                    let h = 36.0_f32;
                    let w = ui.available_width();
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
                    let hovered = resp.hovered();
                    let focused = resp.has_focus();
                    if hovered {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let bg = if active {
                        Color32::from_rgb(38, 40, 35)
                    } else if hovered {
                        Color32::from_rgb(32, 31, 28)
                    } else {
                        Color32::TRANSPARENT
                    };
                    let p = ui.painter_at(rect);
                    p.rect_filled(rect, CornerRadius::same(RADIUS_MD), bg);
                    if focused {
                        p.rect_stroke(rect, CornerRadius::same(RADIUS_MD), Stroke::new(2.0_f32, ACCENT), egui::StrokeKind::Inside);
                    }
                    if active {
                        let bar = egui::Rect::from_min_size(
                            Pos2::new(rect.left(), rect.top() + SPACE_SM),
                            Vec2::new(3.0, rect.height() - SPACE_LG),
                        );
                        p.rect_filled(bar, CornerRadius::same(2), ACCENT);
                    }
                    let _ = id_salt;
                    let resp = if compact {
                        if let Some(tex_id) = icon {
                            let ir = egui::Rect::from_center_size(rect.center(), Vec2::splat(20.0));
                            p.image(tex_id, ir, egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                        } else {
                            let ch = label.chars().next().unwrap_or('?').to_string();
                            p.text(rect.center(), egui::Align2::CENTER_CENTER, ch, egui::FontId::proportional(14.0), if active { ACCENT } else { Color32::from_gray(215) });
                        }
                        resp.on_hover_text(label)
                    } else {
                        let text_x = rect.left() + if icon.is_some() { 38.0 } else { 14.0 };
                        if let Some(tex_id) = icon {
                            let ir = egui::Rect::from_center_size(Pos2::new(rect.left() + 20.0, rect.center().y), Vec2::splat(18.0));
                            p.image(tex_id, ir, egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                        }
                        let fg = if active { Color32::WHITE } else { Color32::from_gray(205) };
                        p.text(
                            Pos2::new(text_x, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            label,
                            egui::FontId::proportional(13.5),
                            fg,
                        );
                        resp
                    };
                    resp.clicked()
                        || (focused
                            && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)))
                };

                let home_ic = self.menu_icons.home.as_ref().map(|t| t.id());
                let play_ic = self.menu_icons.play_engine.as_ref().map(|t| t.id());
                let ana_ic = self.menu_icons.analyze.as_ref().map(|t| t.id());
                let rev_ic = self.menu_icons.review.as_ref().map(|t| t.id());
                let train_ic = self.menu_icons.training.as_ref().map(|t| t.id());
                let custom_ic = self.menu_icons.custom_pos.as_ref().map(|t| t.id());
                let hist_ic = self.menu_icons.history.as_ref().map(|t| t.id());
                let eve_ic = self.menu_icons.engine_match.as_ref().map(|t| t.id());
                let set_ic = self.menu_icons.settings.as_ref().map(|t| t.id());

                let ws_mode = self.workspace_mode();
                let in_play = self.screen == Screen::Workspace
                    && matches!(ws_mode, WorkspaceMode::PlayVsEngine { .. });
                let in_ana = self.screen == Screen::Workspace
                    && matches!(ws_mode, WorkspaceMode::AnalysisBoard);
                let in_rev = self.screen == Screen::ReviewHub
                    || self.screen == Screen::BatchSummary
                    || self.show_import
                    || (self.screen == Screen::Workspace
                        && matches!(ws_mode, WorkspaceMode::GameReview { .. }));
                let in_eve = self.screen == Screen::EngineVsEngine
                    || (self.screen == Screen::Workspace
                        && matches!(ws_mode, WorkspaceMode::EngineMatch { .. }));

                if draw_item(ui, "home", home_ic, &tr(lang, "home"), self.screen == Screen::Home) {
                    self.go_to_screen(Screen::Home);
                }
                if draw_item(ui, "review", rev_ic, &tr(lang, "review_game"), in_rev) {
                    self.go_to_screen(Screen::ReviewHub);
                }
                if draw_item(ui, "eve", eve_ic, &tr(lang, "engine_vs_engine"), in_eve) {
                    self.go_to_screen(Screen::EngineVsEngine);
                }
                if draw_item(ui, "play", play_ic, &tr(lang, "play_vs_engine"), in_play || self.screen == Screen::PlaySetup) {
                    self.go_to_screen(Screen::PlaySetup);
                }
                if draw_item(ui, "analyze", ana_ic, &tr(lang, "analyze_board"), in_ana) {
                    if !in_ana {
                        self.reset_workspace_modes();
                        self.set_analysis_mode(true);
                        if self.game.is_empty() {
                            self.load_game(GameRecord::default());
                        }
                    }
                    self.go_to_screen(Screen::Workspace);
                }
                if draw_item(ui, "training", train_ic, &tr(lang, "training"), self.screen == Screen::Training) {
                    self.open_training(training_ui::TrainingTab::Puzzles, training_ui::PuzzleFilter::MyMistakes);
                }
                if !in_ana
                    && draw_item(ui, "custom", custom_ic, &tr(lang, "custom_position"), self.screen == Screen::CustomPos)
                {
                    self.sync_custom_fen();
                    self.custom_fen_err = None;
                    self.go_to_screen(Screen::CustomPos);
                }

                ui.add_space(SPACE_SM);
                ui.separator();
                ui.add_space(SPACE_SM);

                if draw_item(ui, "history", hist_ic, &format!("{} ({})", tr(lang, "history"), self.review_history.entries.len()), self.show_history) {
                    self.show_history = true;
                }

                // Bottom utility items pinned cleanly to footer.
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.spacing_mut().item_spacing.y = SPACE_XS;
                    if draw_item(ui, "settings", set_ic, &tr(lang, "settings"), self.show_settings) {
                        self.show_settings = !self.show_settings;
                    }
                    if draw_item(ui, "shortcuts", None, "Shortcuts (F1)", self.show_shortcuts) {
                        self.show_shortcuts = !self.show_shortcuts;
                    }
                    let lang_lbl = if lang.is_ar() {
                        "English".to_string()
                    } else {
                        shape_if_ar(Lang::Ar, "العربية")
                    };
                    if draw_item(ui, "lang", None, &lang_lbl, false) {
                        self.settings.language = if lang.is_ar() { Lang::En } else { Lang::Ar };
                        self.settings.save();
                    }
                    ui.separator();
                });
            });
    }

    pub(super) fn draw_screen_topbar(
        &mut self,
        ctx: &egui::Context,
        id: &'static str,
        title: &str,
        add_center: impl FnOnce(&mut Self, &mut Ui),
    ) {
        egui::TopBottomPanel::top(id)
            .frame(
                egui::Frame::new()
                    .fill(PANEL_BG_DARK)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(SPACE_LG as i8, SPACE_SM as i8)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.x = SPACE_MD;
                ui.horizontal(|ui| {
                    let back_btn = if let Some(tex) = &self.menu_icons.back {
                        egui::Button::image_and_text(
                            (tex.id(), Vec2::splat(16.0)),
                            RichText::new("Back").strong().size(13.0).color(Color32::WHITE),
                        )
                    } else {
                        egui::Button::new(RichText::new("< Back").strong().size(13.0).color(Color32::WHITE))
                    };
                    if ui.add(back_btn.fill(Color32::from_rgb(44, 52, 62)).min_size(Vec2::new(64.0, 28.0))).clicked() {
                        self.navigate_back();
                    }
                    ui.separator();
                    ui.label(RichText::new(title).strong().size(FONT_SECTION + 1.0).color(TEXT_PRIMARY));
                    ui.separator();
                    add_center(self, ui);
                });
            });
    }

    fn draw_toast_overlay(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let mut clear = false;
        if let Some((ref msg, is_err, ref mut expires)) = self.toast {
            let exp = *expires.get_or_insert(now + 4.0);
            if now >= exp {
                clear = true;
            } else {
                let border = if is_err {
                    Color32::from_rgb(220, 80, 75)
                } else {
                    ACCENT
                };
                let fg = if is_err {
                    Color32::from_rgb(255, 195, 190)
                } else {
                    Color32::WHITE
                };
                egui::Area::new(egui::Id::new("rukh_toast_overlay"))
                    .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -14.0))
                    .order(egui::Order::Tooltip)
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(28, 27, 25, 245))
                            .stroke(Stroke::new(1.5_f32, border))
                            .corner_radius(CornerRadius::same(RADIUS_MD))
                            .inner_margin(egui::Margin::symmetric(SPACE_LG as i8, SPACE_SM as i8))
                            .shadow(egui::Shadow {
                                offset: [0, 6],
                                blur: 18,
                                spread: 1,
                                color: Color32::from_black_alpha(150),
                            })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(msg).size(13.0).color(fg));
                                    if ui
                                        .add(egui::Button::new(RichText::new("x").strong()).min_size(Vec2::splat(28.0)))
                                        .on_hover_text("Dismiss")
                                        .clicked()
                                    {
                                        clear = true;
                                    }
                                });
                            });
                    });
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
        if clear {
            self.toast = None;
        }
    }
}

impl eframe::App for RukhApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.review_runner.is_some() {
            self.save_current_review_checkpoint();
        }
        self.settings.theme_name = self.theme_name.clone();
        self.settings.piece_set = self.atlas.current_set.clone();
        self.settings.sound_pack = self.sound.pack.clone();
        self.settings.sound_enabled = self.sound.enabled;
        self.settings.hold_and_release = self.hold_and_release;
        self.settings.allow_premove = self.allow_premove;
        self.settings.allow_multipremove = self.allow_multipremove;
        self.settings.review_depth = self.review_depth;
        self.settings.review_workers = self.review_workers;
        self.settings.multipv = self.multipv;
        self.settings.save();
        let session = rukh::session::SessionState {
            window_size: self.last_window_size,
            window_pos: self.last_window_pos,
            window_maximized: self.last_window_maximized,
            last_pgn: (!self.game.is_empty()).then(|| self.game.to_pgn()),
            last_ply: self.ply,
        };
        if let Err(e) = session.try_save() {
            eprintln!("session save error: {e}");
        }
        if let Some(ref sum) = self.last_batch_summary {
            if let Err(e) = sum.try_save() {
                eprintln!("batch summary save error: {e}");
            }
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Apply Light/Dark visuals and Reduced Motion only when toggled.
        let vis_id = egui::Id::new("rukh_visual_prefs_cache");
        let cur_prefs = (self.settings.light_mode, self.settings.reduced_motion);
        let prev_prefs = ctx.data(|d| d.get_temp::<(bool, bool)>(vis_id));
        if prev_prefs != Some(cur_prefs) {
            ctx.data_mut(|d| d.insert_temp(vis_id, cur_prefs));
            let mut style = (*ctx.style()).clone();
            style.visuals = if cur_prefs.0 {
                egui::Visuals::light()
            } else {
                egui::Visuals::dark()
            };
            style.animation_time = if cur_prefs.1 { 0.0 } else { 0.0833 };
            ctx.set_style(style);
        }
        // Track window geometry and auto-normalize UI zoom across displays.
        if true {
            ctx.input(|i| {
                let vp = i.viewport();
                if let Some(maxed) = vp.maximized {
                    self.last_window_maximized = Some(maxed);
                    if !maxed {
                        if let Some(ir) = vp.inner_rect {
                            let s = ir.size();
                            if s.x >= 800.0 && s.y >= 520.0 {
                                self.last_window_size = Some([s.x, s.y]);
                            }
                        }
                        if let Some(or) = vp.outer_rect {
                            let p = or.min;
                            if p.x > -1000.0 && p.y > -1000.0 && p.x < 10000.0 && p.y < 10000.0 {
                                self.last_window_pos = Some([p.x, p.y]);
                            }
                        }
                    }
                }
            });
            if self.settings.ui_scale > 0.01 {
                let target = self.settings.ui_scale.clamp(0.75, 1.50);
                if (ctx.zoom_factor() - target).abs() > 0.01 {
                    ctx.set_zoom_factor(target);
                }
            } else if let Some(mon) = ctx.input(|i| i.viewport().monitor_size) {
                let changed = self
                    .last_monitor_size
                    .map(|prev| (prev.x - mon.x).abs() > 8.0 || (prev.y - mon.y).abs() > 8.0)
                    .unwrap_or(true);
                if changed && mon.x > 400.0 && mon.y > 300.0 {
                    // Use unzoomed logical monitor dimensions (multiply by current zoom).
                    let cur_z = ctx.zoom_factor().max(0.5);
                    let raw_w = mon.x * cur_z;
                    let raw_h = mon.y * cur_z;
                    let scale = (raw_w / 1360.0).min(raw_h / 820.0).clamp(0.75, 1.35);
                    if (scale - cur_z).abs() > 0.04 {
                        ctx.set_zoom_factor(scale);
                    }
                    self.last_monitor_size = Some(mon);
                }
            }
        }
        self.poll_background(ctx);

        // Mouse side buttons (Extra1 = Back, Extra2 = Forward) navigate screen history.
        let (mouse_back, mouse_fwd) = ctx.input(|i| {
            (
                i.pointer.button_pressed(egui::PointerButton::Extra1),
                i.pointer.button_pressed(egui::PointerButton::Extra2),
            )
        });
        if mouse_back {
            self.navigate_back();
        } else if mouse_fwd {
            self.navigate_forward();
        }

        // Intercept window close if review, batch review, or an active PvE game is in progress.
        if !self.allow_force_close && ctx.input(|i| i.viewport().close_requested()) {
            let active_pve = self.play_vs_engine.is_some()
                && self.game.len() >= 2
                && self.manual_outcome.is_none()
                && !self
                    .game
                    .positions
                    .get(self.game.len())
                    .is_some_and(|p| p.is_game_over());
            if self.review_runner.is_some() || self.batch_ui.runner.is_some() || active_pve {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.show_close_confirm = true;
            }
        }

        // Global Escape closes any open modal; F1 toggles shortcuts; Alt+1..7 switches screens.
        let any_modal = self.any_modal_open();
        if any_modal && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.close_all_modals();
        }
        if !ctx.wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(Key::F1)) {
                self.show_shortcuts = !self.show_shortcuts;
            }
            if ctx.input(|i| i.key_pressed(Key::F8) || (i.modifiers.alt && i.key_pressed(Key::F5))) {
                self.close_all_modals();
                self.go_to_screen(Screen::ReviewHub);
            }
            if !any_modal {
                let alt_num = ctx.input(|i| {
                    if !i.modifiers.alt || i.modifiers.ctrl || i.modifiers.command {
                        return None;
                    }
                    for (idx, k) in [
                        Key::Num1,
                        Key::Num2,
                        Key::Num3,
                        Key::Num4,
                        Key::Num5,
                        Key::Num6,
                        Key::Num7,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if i.key_pressed(k) {
                            return Some(idx + 1);
                        }
                    }
                    None
                });
                match alt_num {
                    Some(1) => self.go_to_screen(Screen::Home),
                    Some(2) => self.go_to_screen(Screen::ReviewHub),
                    Some(3) => self.go_to_screen(Screen::Workspace),
                    Some(4) => self.open_training(
                        training_ui::TrainingTab::Puzzles,
                        training_ui::PuzzleFilter::All,
                    ),
                    Some(5) => self.go_to_screen(Screen::BatchSummary),
                    Some(6) => self.go_to_screen(Screen::Journey),
                    Some(7) => self.go_to_screen(Screen::ClipStudio),
                    _ => {}
                }
            }
        }

        // Drag & drop support for .pgn and .fen files.
        let (has_hovered_files, dropped_files) = ctx.input(|i| {
            (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone())
        });
        if has_hovered_files {
            egui::Area::new(egui::Id::new("rukh_dnd_overlay"))
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .order(egui::Order::Tooltip)
                .interactable(false)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(24, 28, 24, 238))
                        .stroke(Stroke::new(2.0_f32, ACCENT))
                        .corner_radius(CornerRadius::same(RADIUS_LG))
                        .inner_margin(egui::Margin::symmetric(SPACE_XL as i8, SPACE_LG as i8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Drop .pgn or .fen file to load")
                                    .strong()
                                    .size(18.0)
                                    .color(Color32::WHITE),
                            );
                        });
                });
        }
        if let Some(file) = dropped_files.into_iter().next() {
            let ext = file
                .path
                .as_ref()
                .and_then(|p| p.extension())
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let content_res = if let Some(path) = &file.path {
                std::fs::read_to_string(path).map_err(|e| format!("Failed to read file: {e}"))
            } else if let Some(bytes) = &file.bytes {
                std::str::from_utf8(bytes)
                    .map(|s| s.to_string())
                    .map_err(|e| format!("Invalid UTF-8 file: {e}"))
            } else {
                Err("Unsupported dropped item.".to_string())
            };
            match content_res {
                Ok(text) => {
                    let trimmed = text.trim();
                    let parsed_fen = if ext == "fen" || !trimmed.contains('\n') {
                        shakmaty::fen::Fen::from_ascii(trimmed.as_bytes())
                            .ok()
                            .and_then(|f| {
                                shakmaty::Chess::from_setup(
                                    f.into_setup(),
                                    shakmaty::CastlingMode::Standard,
                                )
                                .ok()
                            })
                    } else {
                        None
                    };
                    if let Some(pos) = parsed_fen {
                        self.reset_workspace_modes();
                        self.set_analysis_mode(true);
                        self.load_game(GameRecord::new_free(pos));
                        self.go_to_screen(Screen::Workspace);
                        self.set_toast("FEN loaded.", false);
                    } else if let Some(first_pgn) = rukh::pgn::parse_pgn(trimmed).into_iter().next() {
                        match GameRecord::from_pgn(&first_pgn, rukh::game::GameSource::Pgn) {
                            Ok(g) => {
                                self.reset_workspace_modes();
                                self.load_game(g);
                                self.go_to_screen(Screen::Workspace);
                                self.set_toast("PGN loaded.", false);
                            }
                            Err(e) => self.set_toast(format!("Invalid PGN: {e}"), true),
                        }
                    } else {
                        self.set_toast("Could not parse dropped .pgn or .fen file.", true);
                    }
                }
                Err(e) => self.set_toast(e, true),
            }
        }

        // Auto-collapse the More Engines list when leaving PlaySetup.
        if self.screen != Screen::PlaySetup {
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("play_show_more_engines"), false));
        }

        // Custom frameless window title bar matching Rukh theme.
        self.draw_title_bar(ctx);

        // Persistent Chess.com-style left navigation sidebar on all screens.
        self.draw_nav_sidebar(ctx);

        match self.screen {
            Screen::Home => {
                self.draw_home_screen(ctx);
            }
            Screen::PlaySetup => {
                self.draw_play_setup_screen(ctx);
            }
            Screen::ReviewHub => {
                self.draw_review_hub_screen(ctx);
            }
            Screen::Training => {
                self.draw_training_screen(ctx);
            }
            Screen::CustomPos => {
                self.draw_custom_pos_modal(ctx);
            }
            Screen::EngineVsEngine => {
                self.draw_eve_modal(ctx);
            }
            Screen::BatchSummary => {
                self.draw_batch_screen(ctx);
            }
            Screen::Journey => {
                self.draw_journey_screen(ctx);
            }
            Screen::ClipStudio => {
                self.draw_clip_studio_screen(ctx);
            }
            Screen::Workspace => {
                self.draw_workspace_screen(ctx);
            }
        }

        // Dim background behind open modal dialogs for clearer visual hierarchy.
        if any_modal {
            rukh::theme::draw_backdrop_dim(ctx);
        }

        if self.show_import {
            self.draw_import_modal(ctx);
        }
        if self.show_history {
            self.draw_history_modal(ctx);
        }
        if self.show_settings {
            self.draw_settings_modal(ctx);
        }
        if self.show_shortcuts {
            self.draw_shortcuts_modal(ctx);
        }
        if self.show_close_confirm {
            self.draw_close_confirm_modal(ctx);
        }
        if self.screen == Screen::Workspace {
            if self.show_arrow_confirm {
                self.draw_arrow_confirm_modal(ctx);
            }
            if self.show_game_over {
                self.draw_game_over_modal(ctx);
            }
            if self.show_review_picker {
                self.draw_review_picker_modal(ctx);
            }
            // Resign / Draw now use Lichess-style inline 2-click confirmation on the buttons.
        }
        if let Some((old_d, new_d)) = self.depth_prompt_open {
            let mut open = true;
            let mut close_it = false;
            let mut re_review = false;
            let bounds = ctx.screen_rect().shrink(20.0);
            egui::Window::new("Review with new depth?")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .constrain_to(bounds)
                .default_width(360.0)
                .show(ctx, |ui| {
                    let msg = if old_d > 0 {
                        format!(
                            "This game was already reviewed at depth {old_d}.\nDo you want to review with {new_d} depth?"
                        )
                    } else {
                        format!("Do you want to review with {new_d} depth?")
                    };
                    ui.label(RichText::new(msg).size(14.0).color(Color32::WHITE));
                    ui.add_space(SPACE_MD);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("Yes, review at depth {new_d}"))
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(ACCENT),
                            )
                            .clicked()
                        {
                            re_review = true;
                        }
                        if ui.button("No, keep saved").clicked() {
                            close_it = true;
                        }
                    });
                });
            if re_review {
                self.depth_prompt_open = None;
                self.start_review();
            } else if !open || close_it {
                self.depth_prompt_open = None;
            }
        }
        self.draw_toast_overlay(ctx);
    }
}

impl RukhApp {
    fn draw_workspace_screen(&mut self, ctx: &egui::Context) {
        self.handle_keys(ctx);
        let lang = self.settings.language;
        let caps = self.workspace_caps();
        let fs_t = self.board_fs_progress(ctx);

        // Streamlined workspace top bar (global nav lives in left sidebar; hidden in fullscreen).
        if fs_t < 0.995 {
        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::new()
                    .fill(PANEL_BG_DARK)
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(46, 44, 40)))
                    .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, SPACE_SM as i8)),
            )
            .show(ctx, |ui| {
                if fs_t > 0.005 {
                    ui.multiply_opacity(1.0 - fs_t);
                }
                ui.spacing_mut().item_spacing.x = SPACE_SM;
                ui.spacing_mut().button_padding = Vec2::new(SPACE_SM, SPACE_XS);
                let btn_h = BTN_SM;
                ui.horizontal(|ui| {
                    // Always show a clear Back button on Workspace / Review.
                    let back_lbl = if self.explore.is_some() {
                        tr(lang, "back_to_game")
                    } else if self.time_machine_backup.is_some() {
                        tr(lang, "return_to_review")
                    } else {
                        "Back".to_string()
                    };
                    let back_btn = if let Some(tex) = &self.menu_icons.back {
                        egui::Button::image_and_text(
                            (tex.id(), Vec2::splat(16.0)),
                            RichText::new(back_lbl).strong().size(13.0).color(Color32::WHITE),
                        )
                    } else {
                        egui::Button::new(RichText::new(format!("< {back_lbl}")).strong().size(13.0).color(Color32::WHITE))
                    };
                    if ui.add(back_btn.fill(Color32::from_rgb(44, 52, 62)).min_size(Vec2::new(66.0, btn_h))).clicked() {
                        if self.explore.is_some() {
                            self.explore = None;
                            self.explore_review = None;
                            self.tree.goto_mainline_ply(self.ply);
                            self.board_state.reset_selection();
                            self.trigger_live();
                        } else if self.time_machine_backup.is_some() {
                            self.exit_time_machine();
                        } else if self.review_runner.is_some() || self.review.positions.iter().any(|p| p.is_some()) {
                            self.go_to_screen(Screen::ReviewHub);
                        } else {
                            self.go_to_screen(Screen::Home);
                        }
                    }
                    ui.separator();
                    if caps.show_import_and_history {
                        if {
                            let btn = if let Some(tex) = &self.menu_icons.review {
                                egui::Button::image_and_text(
                                    (tex.id(), Vec2::splat(15.0)),
                                    RichText::new(tr(lang, "import_game")).strong().size(13.0).color(Color32::WHITE),
                                )
                            } else {
                                egui::Button::new(RichText::new(tr(lang, "import_game")).strong().size(13.0).color(Color32::WHITE))
                            };
                            ui.add(btn.fill(Color32::from_rgb(56, 110, 175)).min_size(Vec2::new(78.0, btn_h)))
                                .on_hover_text("Import Game (Lichess / Chess.com / PGN)")
                                .clicked()
                        } {
                            self.show_import = true;
                        }
                        if {
                            let lbl = RichText::new(format!("{} ({})", tr(lang, "history"), self.review_history.entries.len()))
                                .size(13.0)
                                .color(Color32::WHITE);
                            let btn = if let Some(tex) = &self.menu_icons.history {
                                egui::Button::image_and_text((tex.id(), Vec2::splat(14.0)), lbl)
                            } else {
                                egui::Button::new(lbl)
                            };
                            ui.add(btn.min_size(Vec2::new(0.0, btn_h))).clicked()
                        } {
                            self.show_history = true;
                        }
                    }

                    if caps.show_review_button {
                        let has_review = self.review_engine_label.is_some()
                            || self.review.positions.iter().any(|p| p.is_some());
                        let (btn_text, btn_fill) = if has_review {
                            (tr(lang, "re_review"), Color32::from_rgb(66, 120, 178))
                        } else {
                            (tr(lang, "review"), ACCENT)
                        };
                        if ui
                            .add(
                                egui::Button::new(RichText::new(btn_text).strong().size(13.0).color(Color32::WHITE))
                                    .fill(btn_fill)
                                    .min_size(Vec2::new(78.0, btn_h)),
                            )
                            .on_hover_text("Review game with engine")
                            .clicked()
                        {
                            self.show_review_picker = true;
                        }
                    }

                    if caps.show_new_board_in_menu {
                        let is_analysis_board =
                            matches!(self.workspace_mode(), WorkspaceMode::AnalysisBoard);
                        let btn_key = if is_analysis_board { "reset_board" } else { "new_board" };
                        let tip = if is_analysis_board {
                            "Reset board to starting position (Ctrl+N)"
                        } else {
                            "Start a new board (Ctrl+N)"
                        };
                        let nb_label = RichText::new(tr(lang, btn_key)).strong().size(13.0).color(Color32::WHITE);
                        let nb_btn = egui::Button::new(nb_label)
                            .fill(PANEL_BG)
                            .stroke(Stroke::new(1.5_f32, Color32::from_gray(85)))
                            .min_size(Vec2::new(82.0, btn_h));
                        if ui
                            .add(nb_btn)
                            .on_hover_text(tip)
                            .clicked()
                        {
                            self.reset_workspace_modes();
                            self.load_game(GameRecord::default());
                            if is_analysis_board {
                                self.set_toast("Board reset to starting position.", false);
                            }
                        }
                    }

                    if caps.show_replay_button {
                        let app_busy = self.review_runner.is_some()
                            || self.engine_move_rx.is_some()
                            || self.import_rx.is_some()
                            || self.sf_dl_rx.is_some();
                        let play_lbl = if self.replay_playing {
                            format!("Pause ({}x) v", self.replay_speed)
                        } else {
                            "Play v".to_string()
                        };
                        let play_fill = if self.replay_playing {
                            Color32::from_rgb(185, 85, 55)
                        } else {
                            Color32::from_rgb(56, 110, 175)
                        };
                        ui.menu_button(
                            RichText::new(play_lbl).strong().size(13.0).color(Color32::WHITE),
                            |ui| {
                                let action_lbl = if self.replay_playing { "Pause Replay" } else { "Play Replay" };
                                if ui.add_enabled(!app_busy, egui::Button::new(action_lbl)).clicked() {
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
                                    ui.close_menu();
                                }
                                ui.separator();
                                ui.label(RichText::new("Replay Speed").small().color(TEXT_DIM));
                                ui.horizontal(|ui| {
                                    for spd in [1.0_f32, 2.0_f32, 4.0_f32] {
                                        let sel = (self.replay_speed - spd).abs() < 0.1;
                                        if ui
                                            .add(
                                                egui::Button::new(format!("{spd}x"))
                                                    .fill(if sel { play_fill } else { PANEL_BG }),
                                            )
                                            .clicked()
                                        {
                                            self.replay_speed = spd;
                                        }
                                    }
                                });
                            },
                        );
                    }

                    if caps.show_engine_match_controls {
                        if let Some(em) = &mut self.engine_match {
                            let lbl = if em.paused { "Resume" } else { "Pause" };
                            if ui.add(egui::Button::new(lbl).min_size(Vec2::new(0.0, btn_h))).clicked() {
                                em.paused = !em.paused;
                            }
                        }
                    }
                    if caps.show_resign {
                        // Show Resign (with new SVG pennant icon) only after both sides have played 1 move.
                        let resign_armed = self.show_resign_confirm == Some(true);
                        let res_text = if resign_armed { "Confirm?" } else { "Resign" };
                        let res_color = if resign_armed { Color32::WHITE } else { Color32::from_rgb(235, 115, 115) };
                        let res_label = RichText::new(res_text).strong().color(res_color);
                        let mut res_btn = if let Some(tex) = &self.menu_icons.resign {
                            egui::Button::image_and_text((tex.id(), Vec2::splat(16.0)), res_label)
                        } else {
                            egui::Button::new(res_label)
                        };
                        if resign_armed {
                            res_btn = res_btn.fill(Color32::from_rgb(195, 58, 52));
                        }
                        if ui.add(res_btn.min_size(Vec2::new(0.0, btn_h))).on_hover_text(if resign_armed { "Click again to resign" } else { "Resign (2-click confirm)" }).clicked() {
                            if resign_armed {
                                self.play_vs_engine = None;
                                self.manual_outcome = Some(("You Lost", Color32::from_rgb(215, 70, 65), "Resignation"));
                                self.show_resign_confirm = None;
                                self.set_toast("Game resigned.", false);
                            } else {
                                self.show_resign_confirm = Some(true);
                            }
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(format!("Engine: {}", self.live_engine_name)).small().color(TEXT_DIM));
                        if !self.game.is_empty()
                            && ui.add(egui::Button::new(tr(lang, "export_pgn")).min_size(Vec2::new(0.0, btn_h))).on_hover_text("Copy PGN & save to exports/").clicked()
                        {
                            let pgn = self.game.to_pgn();
                            ctx.copy_text(pgn.clone());
                            let _ = std::fs::create_dir_all("exports");
                            let ts = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs())
                                .unwrap_or(0);
                            let path = format!("exports/rukh_game_{ts}.pgn");
                            if std::fs::write(&path, pgn).is_ok() {
                                self.set_toast(format!("PGN copied & saved to {path}"), false);
                            } else {
                                self.set_toast("PGN copied to clipboard.", false);
                            }
                        }
                        if ui.add(egui::Button::new(tr(lang, "flip")).min_size(Vec2::new(0.0, btn_h))).clicked() {
                            self.flipped = !self.flipped;
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    if lang.is_ar() {
                                        rukh::i18n::shape_if_ar(lang, "ملء الشاشة")
                                    } else {
                                        "Full Screen".to_string()
                                    },
                                )
                                .min_size(Vec2::new(0.0, btn_h)),
                            )
                            .on_hover_text("Toggle full screen board (F11)")
                            .clicked()
                        {
                            self.board_fullscreen = !self.board_fullscreen;
                        }
                    });
                });
            });
        }

        // Right panel: moves, review, live engine lines, eval graph (smoothly collapses in fullscreen).
        if fs_t < 0.995 {
        let screen_w = ctx.screen_rect().width();
        let side_max_w = (screen_w * 0.36).max(280.0).min(460.0);
        let side_default_w = 360.0_f32.min(side_max_w);
        let mut right_panel = egui::SidePanel::right("side_panel").frame(
            egui::Frame::new()
                .fill(PANEL_BG)
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(52, 50, 46)))
                .inner_margin(SPACE_MD),
        );
        if fs_t > 0.005 {
            right_panel = right_panel
                .resizable(false)
                .exact_width((side_default_w * (1.0 - fs_t)).max(1.0));
        } else {
            right_panel = right_panel
                .default_width(side_default_w)
                .min_width(260.0)
                .max_width(side_max_w);
        }
        let _side_resp = right_panel.show(ctx, |ui| {
                if fs_t > 0.005 {
                    ui.multiply_opacity(1.0 - fs_t);
                }
                ui.set_clip_rect(ui.max_rect());
                // Analysis toggles live inside the right panel so the board keeps identical height across all modes.
                if self.analysis_mode && caps.allow_analysis_subbar {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(30, 29, 26))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(48, 46, 42)))
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(egui::Margin::symmetric(SPACE_SM as i8, SPACE_XS as i8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(SPACE_MD, SPACE_XS);
                                if ui.checkbox(&mut self.live_enabled, tr(lang, "live_engine")).changed() {
                                    self.trigger_live();
                                }
                                let mut arrow_toggle = self.show_best_arrow;
                                if ui.checkbox(&mut arrow_toggle, tr(lang, "best_arrow")).changed() {
                                    if arrow_toggle && self.play_vs_engine.is_some() && !self.active_pos().is_game_over() {
                                        self.show_arrow_confirm = true;
                                    } else {
                                        self.show_best_arrow = arrow_toggle;
                                    }
                                }
                                if ui.checkbox(&mut self.show_threat, tr(lang, "threat")).changed() && self.show_threat {
                                    self.trigger_threat();
                                }
                                ui.checkbox(&mut self.show_heatmap, tr(lang, "heatmap"));
                                ui.checkbox(&mut self.show_hanging, tr(lang, "hanging"));
                            });
                        });
                    ui.add_space(SPACE_SM);
                }
                self.draw_side_panel(ui);
            });
        }

        // Center: eval bar + board + player headers + transport.
        let mut banner_cancel = false;
        let mut banner_pause = false;
        let is_reviewing_now = self.review_runner.is_some();
        let last_rev_id = egui::Id::new("review_banner_last_state");
        if let Some(r) = self.review_runner.as_ref() {
            let lbl = self
                .review_engine_label
                .clone()
                .unwrap_or_else(|| self.engine_choice.label());
            ctx.data_mut(|d| d.insert_temp(last_rev_id, (r.done, r.total.max(1), lbl)));
        }
        let slide_t = ctx.animate_bool_with_time(
            egui::Id::new("review_banner_slide"),
            is_reviewing_now,
            0.24,
        );
        if slide_t > 0.01 {
            if let Some((done, total, eng_name)) =
                ctx.data_mut(|d| d.get_temp::<(usize, usize, String)>(last_rev_id))
            {
                let frac = (done as f32 / total as f32).clamp(0.0, 1.0);
                let pct = (frac * 100.0) as u32;
                egui::TopBottomPanel::top("review_progress_banner")
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::new()
                            .fill(Color32::from_rgb(22, 21, 19))
                            .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, SPACE_XS as i8)),
                    )
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(Color32::from_rgb(26, 30, 26).gamma_multiply(slide_t))
                            .stroke(Stroke::new(1.5_f32, ACCENT.gamma_multiply(0.9 * slide_t)))
                            .corner_radius(CornerRadius::same(RADIUS_MD))
                            .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, SPACE_SM as i8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.multiply_opacity(slide_t);
                                ui.allocate_ui_with_layout(
                                    Vec2::new(ui.available_width(), BTN_MD),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        let eng_low = eng_name.to_lowercase();
                                        let eng_icon = if eng_low.contains("stockfish") {
                                            self.menu_icons.stockfish.as_ref()
                                        } else if eng_low.contains("rukh") {
                                            self.menu_icons.analyze.as_ref()
                                        } else {
                                            self.menu_icons.engine_match.as_ref()
                                        };
                                        if let Some(tex) = eng_icon {
                                            ui.image((tex.id(), Vec2::splat(24.0)));
                                        }
                                        if is_reviewing_now {
                                            ui.add(egui::Spinner::new().size(18.0));
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(format!("Reviewing with {eng_name}"))
                                                    .strong()
                                                    .size(13.0)
                                                    .color(Color32::WHITE),
                                            )
                                            .truncate(),
                                        );
                                        ui.label(
                                            RichText::new(format!("{pct}%"))
                                                .strong()
                                                .size(12.5)
                                                .color(ACCENT),
                                        );
                                        let right_reserve = 196.0_f32;
                                        let bar_w = (ui.available_width() - right_reserve).min(380.0);
                                        if bar_w >= 95.0 {
                                            ui.add_space(4.0);
                                            let bar_h = 10.0_f32;
                                            let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, bar_h), Sense::hover());
                                            let p = ui.painter();
                                            p.rect_filled(bar_rect, CornerRadius::same(RADIUS_SM), Color32::from_rgb(18, 20, 18));
                                            let clamped = frac.clamp(0.0, 1.0);
                                            if clamped > 0.0 {
                                                let fill_w = (bar_rect.width() * clamped).max(6.0_f32.min(bar_rect.width()));
                                                let fill_rect = egui::Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_h));
                                                p.rect_filled(fill_rect, CornerRadius::same(RADIUS_SM), ACCENT);
                                            }
                                        }
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if ui
                                                .add_enabled(
                                                    is_reviewing_now,
                                                    egui::Button::new(
                                                        RichText::new(tr(lang, "cancel_review"))
                                                            .strong()
                                                            .size(12.5)
                                                            .color(Color32::WHITE),
                                                    )
                                                    .fill(Color32::from_rgb(198, 52, 48))
                                                    .min_size(Vec2::new(104.0, 26.0)),
                                                )
                                                .clicked()
                                            {
                                                banner_cancel = true;
                                            }
                                            if ui
                                                .add_enabled(
                                                    is_reviewing_now,
                                                    egui::Button::new(RichText::new("Pause").size(12.5))
                                                        .min_size(Vec2::new(62.0, 26.0)),
                                                )
                                                .clicked()
                                            {
                                                banner_pause = true;
                                            }
                                        });
                                    },
                                );
                            });
                    });
            }
        }
        if banner_pause {
            self.save_current_review_checkpoint();
            if let Some(r) = self.review_runner.take() {
                r.cancel();
            }
            self.pending_checkpoint = checkpoint::load_checkpoint();
            self.review_status = Some("Review paused & saved.".into());
            self.set_toast("Review paused & saved.", false);
        } else if banner_cancel {
            checkpoint::clear_checkpoint();
            self.pending_checkpoint = None;
            if let Some(r) = self.review_runner.take() {
                r.cancel();
            }
            self.review_status = Some("Review cancelled".into());
            self.set_toast("Review cancelled.", false);
        }

        if let Some(prog) = &self.eve_sim_progress {
            let done = prog.load(std::sync::atomic::Ordering::Relaxed);
            let total = 160usize;
            let frac = (done as f32 / total as f32).clamp(0.0, 1.0);
            let pct = (frac * 100.0) as u32;
            egui::TopBottomPanel::top("eve_sim_progress_banner")
                .show_separator_line(false)
                .frame(
                    egui::Frame::new()
                        .fill(Color32::from_rgb(22, 21, 19))
                        .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, SPACE_XS as i8)),
                )
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(26, 30, 26))
                        .stroke(Stroke::new(1.5_f32, ACCENT.gamma_multiply(0.9)))
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, SPACE_SM as i8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.allocate_ui_with_layout(
                                Vec2::new(ui.available_width(), BTN_MD),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.add(egui::Spinner::new().size(18.0));
                                    ui.label(
                                        RichText::new(format!("Simulating Engine vs Engine — Move {done}/{total}"))
                                            .strong()
                                            .size(13.0)
                                            .color(Color32::WHITE),
                                    );
                                    ui.label(
                                        RichText::new(format!("{pct}%"))
                                            .strong()
                                            .size(12.5)
                                            .color(ACCENT),
                                    );
                                    let bar_w = (ui.available_width() - 16.0).min(380.0);
                                    if bar_w >= 80.0 {
                                        let bar_h = 10.0_f32;
                                        let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, bar_h), Sense::hover());
                                        let p = ui.painter();
                                        p.rect_filled(bar_rect, CornerRadius::same(RADIUS_SM), Color32::from_rgb(18, 20, 18));
                                        if frac > 0.0 {
                                            let fill_w = (bar_rect.width() * frac).max(6.0_f32.min(bar_rect.width()));
                                            p.rect_filled(
                                                egui::Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_h)),
                                                CornerRadius::same(RADIUS_SM),
                                                ACCENT,
                                            );
                                        }
                                    }
                                },
                            );
                        });
                });
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::from_rgb(22, 21, 19)).inner_margin(SPACE_SM))
            .show(ctx, |ui| {
                self.draw_board_area(ui);
            });

        // Floating minimal controls in fullscreen (fade in/out smoothly with fs_t).
        if fs_t > 0.02 {
            egui::Area::new(egui::Id::new("board_fs_exit_area"))
                .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-14.0, 14.0))
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    ui.multiply_opacity(fs_t);
                    egui::Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(32, 31, 28, 225))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(72, 70, 64)))
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if ui
                                    .add(egui::Button::new(tr(lang, "flip")).min_size(Vec2::new(0.0, BTN_SM)))
                                    .clicked()
                                {
                                    self.flipped = !self.flipped;
                                }
                                let exit_lbl = if lang.is_ar() {
                                    rukh::i18n::shape_if_ar(lang, "تصغير")
                                } else {
                                    "Exit Full Screen".to_string()
                                };
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(exit_lbl).strong().color(Color32::WHITE))
                                            .fill(ACCENT)
                                            .min_size(Vec2::new(0.0, BTN_SM)),
                                    )
                                    .on_hover_text("Exit full screen (Esc / F11)")
                                    .clicked()
                                {
                                    self.board_fullscreen = false;
                                }
                            });
                        });
                });
        }
    }
    fn draw_board_area(&mut self, ui: &mut Ui) {
        let mode = self.workspace_mode();
        let caps = mode.capabilities(self.explore.is_some(), self.game.len());
        let avail = ui.available_size();
        let fixed_bar_w = if avail.x < 500.0 { 22.0 } else { 26.0 };
        let bar_w = if caps.allow_eval_bar { fixed_bar_w } else { 0.0 };
        let narrow = avail.x < 620.0;
        let has_explore = self.explore.is_some();
        let has_tm = self.time_machine_backup.is_some();
        let transport_h = if narrow { 98.0 } else { 66.0 };
        let banners_h = (if has_explore { 36.0 } else { 0.0 }) + (if has_tm { 34.0 } else { 0.0 });
        let header_h = 48.0 + 48.0 + transport_h + banners_h + 38.0;
        let board_max = (avail.y - header_h).min(avail.x - fixed_bar_w - 14.0).max(240.0);
        let sq = (board_max / 8.0).floor();
        let board_size = sq * 8.0;

        if ui.ctx().input(|i| i.pointer.secondary_clicked()) {
            self.premove_queue.clear();
        }
        let top_color = if self.flipped { Color::White } else { Color::Black };
        let bot_color = top_color.other();
        let board_row_w = board_size + if bar_w > 0.0 { bar_w + 8.0 } else { 0.0 };

        ui.vertical_centered(|ui| {
            ui.set_max_width(avail.x.max(board_row_w));
            if let Some((ep, eg)) = self.explore.as_ref().map(|(ep, eg)| (*ep, eg.len())) {
                let mut do_exit = false;
                let mut do_reanalyze = false;
                let mut do_copy_fen = false;
                let delta_txt = self
                    .review
                    .white_score_at(&self.game, self.ply)
                    .zip(self.live_lines.first().map(|l| {
                        let wt = self.active_pos().turn() == Color::White;
                        l.score.for_white(wt)
                    }))
                    .map(|(orig, cur)| {
                        let diff = (cur.to_cp() - orig.to_cp()) as f64 / 100.0;
                        format!("{:+.2} vs game", diff)
                    });
                egui::Frame::new()
                    .fill(Color32::from_rgb(95, 62, 36))
                    .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(190, 140, 90)))
                    .corner_radius(CornerRadius::same(RADIUS_MD))
                    .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, SPACE_XS as i8))
                    .show(ui, |ui| {
                        ui.set_max_width(board_row_w);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("Custom line {ep}/{eg}"))
                                    .strong()
                                    .size(12.5)
                                    .color(Color32::WHITE),
                            );
                            let _ = (&delta_txt, &mut do_reanalyze, &mut do_copy_fen);
                            if ui
                                .add(egui::Button::new(RichText::new("Back to game").strong().color(Color32::WHITE)).fill(ACCENT))
                                .clicked()
                            {
                                do_exit = true;
                            }
                        });
                    });
                if do_reanalyze {
                    self.live_enabled = true;
                    self.trigger_live();
                }
                if do_copy_fen {
                    let fen = shakmaty::fen::Fen::from_position(
                        self.active_pos().clone(),
                        shakmaty::EnPassantMode::Legal,
                    )
                    .to_string();
                    ui.ctx().copy_text(fen);
                    self.set_toast("Custom position FEN copied.", false);
                }
                if do_exit {
                    self.explore = None;
                    self.explore_review = None;
                    self.tree.goto_mainline_ply(self.ply);
                    self.board_state.reset_selection();
                    self.trigger_live();
                }
                ui.add_space(SPACE_XS);
            }
            let replay_deduct = if self.replay_playing {
                let now = ui.input(|i| i.time);
                let elapsed = self.replay_step_start.map(|s| ((now - s).max(0.0) as f32) * self.replay_speed).unwrap_or(0.0);
                Some((self.active_pos().turn(), elapsed))
            } else {
                None
            };
            if self.time_machine_backup.is_some() {
                egui::Frame::new()
                    .fill(Color32::from_rgb(66, 46, 92))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(165, 130, 220)))
                    .corner_radius(CornerRadius::same(RADIUS_MD))
                    .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, SPACE_XS as i8))
                    .show(ui, |ui| {
                        ui.set_max_width(board_row_w);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Time Machine (What-If Replay)").strong().color(Color32::WHITE));
                            if ui.small_button(tr(self.settings.language, "return_to_review")).clicked() {
                                self.exit_time_machine();
                            }
                        });
                    });
                ui.add_space(SPACE_XS);
            }
            let cur_pos = self.active_pos().clone();
            let mut board_mutated = false;
            ui.allocate_ui(Vec2::new(board_row_w, 0.0), |ui| {
                draw_player_bar(ui, &self.game, &cur_pos, top_color, &self.review, self.ply, &mut self.avatars, &mut self.atlas, replay_deduct);
            });

            ui.allocate_ui(Vec2::new(board_row_w, board_size), |ui| {
            ui.horizontal(|ui| {
                if caps.allow_eval_bar {
                    let live_white_score = self
                        .live_lines
                        .first()
                        .map(|l| l.score.for_white(cur_pos.turn() == Color::White))
                        .or_else(|| {
                            (self.explore.is_none())
                                .then(|| self.review.white_score_at(&self.game, self.ply))
                                .flatten()
                        });
                    draw_eval_bar(ui, bar_w, board_size, live_white_score, self.flipped);
                    ui.add_space(SPACE_SM);
                }

                let badge = if caps.allow_live_tools || matches!(mode, WorkspaceMode::GameReview { .. }) {
                    if let Some((eply, eg)) = &self.explore {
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
                    }
                } else {
                    None
                };

                let best_arrow = if !caps.allow_live_tools {
                    None
                } else if self.show_missed_best {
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
                } else if self.show_best_arrow && self.explore.is_some() {
                    self.live_lines
                        .first()
                        .and_then(|l| l.pv.first())
                        .map(move_squares)
                } else if self.show_best_arrow
                    && self.explore.is_none()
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

                let threat_arrow = if caps.allow_live_tools && self.show_threat {
                    let key = hash_position(&cur_pos);
                    self.threat_cache
                        .as_ref()
                        .filter(|t| t.key == key)
                        .and_then(|t| t.mv.as_ref())
                        .map(move_squares)
                } else {
                    None
                };

                let last_move = self.active_last_move();
                let active_theme = if self.explore.is_some() {
                    theme_by_name_with_plugins("Brown", &self.plugins.themes)
                } else {
                    theme_by_name_with_plugins(&self.theme_name, &self.plugins.themes)
                };
                let compare_arrow = if caps.allow_live_tools && self.compare_enabled {
                    self.compare_lines
                        .first()
                        .and_then(|l| l.pv.first())
                        .map(move_squares)
                } else {
                    None
                };
                let mut extra_arrows = Vec::new();
                if caps.allow_live_tools {
                    if let Some((hf, ht)) = self.hover_pv_arrow {
                        extra_arrows.push(Arrow {
                            from: hf,
                            to: ht,
                            color: Color32::from_rgba_unmultiplied(245, 200, 65, 200),
                        });
                    } else if self.settings.show_secondary_arrows && self.live_enabled {
                        for (idx, line) in self.live_lines.iter().enumerate().skip(1).take(2) {
                            if let Some(m) = line.pv.first() {
                                let (af, at) = move_squares(m);
                                let alpha = if idx == 1 { 125 } else { 85 };
                                extra_arrows.push(Arrow {
                                    from: af,
                                    to: at,
                                    color: Color32::from_rgba_unmultiplied(110, 195, 130, alpha),
                                });
                            }
                        }
                    }
                }
                let board_interactive = match mode {
                    WorkspaceMode::PlayVsEngine { finished: false, .. } => {
                        self.ply == self.game.len()
                            && self.manual_outcome.is_none()
                            && !self.replay_playing
                    }
                    _ => {
                        caps.allow_board_input
                            && self.manual_outcome.is_none()
                            && !self.replay_playing
                    }
                };
                let inp = BoardInput {
                    pos: &cur_pos,
                    flipped: self.flipped,
                    theme: active_theme,
                    last_move,
                    badge,
                    best_arrow,
                    compare_arrow,
                    threat_arrow,
                    extra_arrows,
                    show_heatmap: self.show_heatmap && caps.allow_live_tools,
                    show_hanging: self.show_hanging && caps.allow_live_tools,
                    interactive: board_interactive,
                    human_color: if self.explore.is_some() { None } else { self.play_vs_engine },
                    allow_premove: self.allow_premove,
                    allow_drag: self.hold_and_release,
                    premoves: &self.premove_queue,
                    colorblind: self.settings.colorblind,
                };
                let board_top = ui.cursor().min;
                let board_px_sq = (board_size / 8.0).floor() * 8.0;
                self.last_board_rect = egui::Rect::from_min_size(board_top, Vec2::splat(board_px_sq));
                if let Some(action) = draw_board(ui, board_size, &mut self.atlas, &mut self.badges, &mut self.board_state, &inp) {
                    match action {
                        BoardAction::Move(m) => {
                            self.play_user_move(m);
                            board_mutated = true;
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
                        BoardAction::CancelPremoves => {
                            self.premove_queue.clear();
                        }
                    }
                }
                // Show animated circular red resign/timeout badge popping out from the losing king's square.
                let resign_anim_id = egui::Id::new("resign_king_badge_anim");
                let mut showed_resign_badge = false;
                if self.explore.is_none() && self.ply == self.game.len() && !self.game.is_empty() {
                    let end_pos = &self.game.positions[self.ply];
                    let res = self.game.result();
                    let term = self.game.header("Termination").unwrap_or("").to_lowercase();
                    let is_resign_or_time = term.contains("resign")
                        || term.contains("time")
                        || term.contains("abandon")
                        || term.contains("forfeit")
                        || !end_pos.is_checkmate();
                    let loser = if res == "1-0" {
                        Some(Color::Black)
                    } else if res == "0-1" {
                        Some(Color::White)
                    } else {
                        None
                    };
                    if is_resign_or_time {
                        if let Some(lose_col) = loser {
                            if let Some(king_sq) = end_pos.board().king_of(lose_col) {
                                showed_resign_badge = true;
                                let now = ui.input(|i| i.time);
                                let game_len = self.game.len();
                                let start_time = ui.ctx().data_mut(|d| {
                                    match d.get_temp::<(Square, usize, f64)>(resign_anim_id) {
                                        Some((prev_sq, prev_len, t)) if prev_sq == king_sq && prev_len == game_len => t,
                                        _ => {
                                            d.insert_temp(resign_anim_id, (king_sq, game_len, now));
                                            now
                                        }
                                    }
                                });
                                let elapsed = (now - start_time).max(0.0) as f32;
                                if elapsed < 0.72 {
                                    ui.ctx().request_repaint();
                                }
                                let sq_sz = board_px_sq / 8.0;
                                let f = u32::from(king_sq.file()) as f32;
                                let r = u32::from(king_sq.rank()) as f32;
                                let col = if self.flipped { 7.0 - f } else { f };
                                let row = if self.flipped { r } else { 7.0 - r };
                                let sq_rect = egui::Rect::from_min_size(
                                    Pos2::new(self.last_board_rect.left() + col * sq_sz, self.last_board_rect.top() + row * sq_sz),
                                    Vec2::splat(sq_sz),
                                );
                                let big_sz = (sq_sz * 0.58).clamp(26.0, 50.0);
                                let small_sz = (sq_sz * 0.42).clamp(20.0, 34.0);
                                let start_c = sq_rect.center();
                                let end_c = Pos2::new(
                                    sq_rect.right() - small_sz * 0.30,
                                    sq_rect.top() + small_sz * 0.30,
                                );
                                let painter = ui.painter();
                                let (center, cur_sz) = if elapsed < 0.42 {
                                    let p = (elapsed / 0.26).min(1.0);
                                    let c1 = 1.70158_f32;
                                    let c3 = c1 + 1.0;
                                    let scale = (1.0 + c3 * (p - 1.0).powi(3) + c1 * (p - 1.0).powi(2)).max(0.0);
                                    let ring_alpha = ((1.0 - elapsed / 0.42) * 180.0).clamp(0.0, 180.0) as u8;
                                    painter.rect_stroke(
                                        sq_rect.shrink(2.0),
                                        CornerRadius::same(4),
                                        egui::Stroke::new(2.5_f32, Color32::from_rgba_unmultiplied(220, 48, 44, ring_alpha)),
                                        egui::StrokeKind::Inside,
                                    );
                                    (start_c, (big_sz * scale).max(6.0))
                                } else {
                                    let morph = ((elapsed - 0.42) / 0.28).clamp(0.0, 1.0);
                                    let smooth = morph * morph * (3.0 - 2.0 * morph);
                                    let cx = start_c.x + (end_c.x - start_c.x) * smooth;
                                    let cy = start_c.y + (end_c.y - start_c.y) * smooth;
                                    let sz = big_sz + (small_sz - big_sz) * smooth;
                                    (Pos2::new(cx, cy), sz)
                                };
                                painter.circle_filled(
                                    center + Vec2::new(0.0, 1.5),
                                    cur_sz * 0.50,
                                    Color32::from_rgba_unmultiplied(0, 0, 0, 105),
                                );
                                if let Some(tex) = &self.menu_icons.resign_badge {
                                    let br = egui::Rect::from_center_size(center, Vec2::splat(cur_sz));
                                    painter.image(
                                        tex.id(),
                                        br,
                                        egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                        Color32::WHITE,
                                    );
                                } else {
                                    painter.circle_filled(center, cur_sz * 0.48, Color32::from_rgb(214, 54, 50));
                                    painter.circle_stroke(center, cur_sz * 0.48, egui::Stroke::new(1.5_f32, Color32::WHITE));
                                }
                            }
                        }
                    }
                }
                if !showed_resign_badge {
                    ui.ctx().data_mut(|d| {
                        d.remove::<(Square, usize, f64)>(resign_anim_id);
                    });
                }
            });
            });

            let cur_pos_bot: std::borrow::Cow<'_, Chess> = if board_mutated {
                std::borrow::Cow::Owned(self.active_pos().clone())
            } else {
                std::borrow::Cow::Borrowed(&cur_pos)
            };
            ui.allocate_ui_with_layout(
                Vec2::new(board_row_w, 0.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.allocate_ui(Vec2::new((board_row_w - 40.0).max(120.0), 0.0), |ui| {
                        draw_player_bar(ui, &self.game, &cur_pos_bot, bot_color, &self.review, self.ply, &mut self.avatars, &mut self.atlas, replay_deduct);
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let icon_opt = if self.sound.enabled {
                            self.menu_icons.sound_on.as_ref()
                        } else {
                            self.menu_icons.sound_off.as_ref()
                        };
                        let sbtn = if let Some(tex) = icon_opt {
                            egui::Button::image((tex.id(), Vec2::splat(16.0)))
                        } else {
                            egui::Button::new(tr(self.settings.language, "sound"))
                        };
                        let stip = if self.sound.enabled { "Mute sound (M)" } else { "Unmute sound (M)" };
                        if ui.add(sbtn.min_size(Vec2::new(30.0, 28.0))).on_hover_text(stip).clicked() {
                            self.sound.enabled = !self.sound.enabled;
                            self.settings.sound_enabled = self.sound.enabled;
                            self.settings.save();
                        }
                    });
                },
            );
            ui.add_space(SPACE_SM);
            let btn_h = 46.0_f32;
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
            let show_best_san: Option<String> = if caps.show_best_move_chip {
                best_ev
                    .filter(|ev| !matches!(ev.class, MoveClass::Best | MoveClass::Book | MoveClass::Forced) && !ev.best_san.is_empty())
                    .map(|ev| ev.best_san.clone())
            } else {
                None
            };

            // Helper: draw bold monochrome white vector icon matching the SVG nav style.
            let draw_nav_svg_btn = |ui: &mut Ui, id_salt: &str, w: f32, kind: u8, tip: &str| -> bool {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, btn_h), Sense::click());
                let fill = if resp.is_pointer_button_down_on() {
                    Color32::from_rgb(62, 60, 55)
                } else if resp.hovered() {
                    Color32::from_rgb(52, 50, 46)
                } else {
                    Color32::from_rgb(38, 36, 33)
                };
                let focused = resp.has_focus();
                let stroke = if focused {
                    Stroke::new(2.0_f32, ACCENT)
                } else {
                    Stroke::new(1.0_f32, Color32::from_rgb(64, 61, 56))
                };
                let painter = ui.painter();
                painter.rect(rect, CornerRadius::same(8), fill, stroke, egui::StrokeKind::Inside);
                let c = rect.center();
                let ic = Color32::from_rgb(245, 245, 245);
                let st = Stroke::new(3.2_f32, ic);
                let hs = 8.0_f32;
                match kind {
                    0 => {
                        // |<
                        painter.line_segment([egui::pos2(c.x - 6.5, c.y - hs), egui::pos2(c.x - 6.5, c.y + hs)], st);
                        painter.line_segment([egui::pos2(c.x + 6.5, c.y - hs + 1.0), egui::pos2(c.x - 1.0, c.y)], st);
                        painter.line_segment([egui::pos2(c.x - 1.0, c.y), egui::pos2(c.x + 6.5, c.y + hs - 1.0)], st);
                    }
                    1 => {
                        // <
                        painter.line_segment([egui::pos2(c.x + 4.5, c.y - hs), egui::pos2(c.x - 4.5, c.y)], st);
                        painter.line_segment([egui::pos2(c.x - 4.5, c.y), egui::pos2(c.x + 4.5, c.y + hs)], st);
                    }
                    2 => {
                        // >
                        painter.line_segment([egui::pos2(c.x - 4.5, c.y - hs), egui::pos2(c.x + 4.5, c.y)], st);
                        painter.line_segment([egui::pos2(c.x + 4.5, c.y), egui::pos2(c.x - 4.5, c.y + hs)], st);
                    }
                    4 => {
                        // Takeback text label
                        painter.text(
                            c,
                            egui::Align2::CENTER_CENTER,
                            "takeback",
                            egui::FontId::proportional(14.0),
                            ic,
                        );
                    }
                    _ => {
                        // >|
                        painter.line_segment([egui::pos2(c.x - 6.5, c.y - hs + 1.0), egui::pos2(c.x + 1.0, c.y)], st);
                        painter.line_segment([egui::pos2(c.x + 1.0, c.y), egui::pos2(c.x - 6.5, c.y + hs - 1.0)], st);
                        painter.line_segment([egui::pos2(c.x + 6.5, c.y - hs), egui::pos2(c.x + 6.5, c.y + hs)], st);
                    }
                }
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let _ = id_salt;
                let resp = resp.on_hover_text(tip);
                resp.clicked()
                    || (focused
                        && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)))
            };

            ui.allocate_ui(Vec2::new(board_row_w, btn_h), |ui| {
                ui.horizontal(|ui| {
                    let gap = 8.0_f32;
                    ui.spacing_mut().item_spacing.x = gap;
                    let show_takeback = caps.show_takeback;
                    let nav_count = if show_takeback { 5.0 } else { 4.0 };
                    let gap_count = if show_takeback { 4.0 } else { 3.0 };
                    let best_reserve = if caps.show_best_move_chip { 132.0 + gap } else { 0.0 };
                    let nav_total = (board_row_w - best_reserve - gap * gap_count)
                        .max(if show_takeback { 250.0 } else { 200.0 });
                    let nav_w = nav_total / nav_count;

                    if draw_nav_svg_btn(ui, "nav_start", nav_w, 0, "Start [Home]") {
                        if let Some((ep, _)) = &mut self.explore {
                            *ep = 0;
                            self.trigger_live();
                        } else {
                            self.goto_ply(0);
                        }
                    }
                    if draw_nav_svg_btn(ui, "nav_prev", nav_w, 1, "Previous move [Left]") {
                        if let Some((ep, _)) = &mut self.explore {
                            if *ep > 0 {
                                *ep -= 1;
                                self.trigger_live();
                            }
                        } else if self.ply > 0 {
                            self.goto_ply(self.ply - 1);
                        }
                    }
                    if show_takeback && draw_nav_svg_btn(ui, "nav_takeback", nav_w, 4, "Take back move") {
                        self.cancel_engine_move();
                        self.premove_queue.clear();
                        if !self.game.is_empty() {
                            let drop = if self.game.len() >= 2 && self.ply == self.game.len() {
                                2
                            } else {
                                1
                            };
                            let new_len = self.ply.saturating_sub(drop).min(self.game.len());
                            self.game.truncate(new_len);
                            self.review.positions.truncate(new_len + 1);
                            self.review.moves.truncate(new_len);
                            self.ply = new_len;
                            self.tree.goto_mainline_ply(new_len);
                            self.board_state.reset_selection();
                            self.trigger_live();
                            self.maybe_trigger_engine_move();
                        }
                    }
                    if draw_nav_svg_btn(ui, "nav_next", nav_w, 2, "Next move [Right]") {
                        if let Some((ep, eg)) = &mut self.explore {
                            if *ep < eg.len() {
                                *ep += 1;
                                self.trigger_live();
                            }
                        } else if self.ply < self.game.len() {
                            self.goto_ply(self.ply + 1);
                        }
                    }
                    if draw_nav_svg_btn(ui, "nav_end", nav_w, 3, "End [End]") {
                        if let Some((ep, eg)) = &mut self.explore {
                            *ep = eg.len();
                            self.trigger_live();
                        } else {
                            self.goto_ply(self.game.len());
                        }
                    }

                    if caps.show_best_move_chip {
                        if let Some(best_san) = &show_best_san {
                            let label = format!("Best: {best_san}");
                            let bg = if self.show_missed_best { ACCENT } else { Color32::from_rgb(56, 108, 62) };
                            let stroke = if self.show_missed_best { Color32::WHITE } else { ACCENT };
                            let btn = if let Some(tex) = self.badges.texture(MoveClass::Best) {
                                egui::Button::image_and_text(
                                    (tex.id(), Vec2::splat(18.0)),
                                    RichText::new(label).strong().size(14.0).color(Color32::WHITE),
                                )
                            } else {
                                egui::Button::new(RichText::new(label).strong().size(14.0).color(Color32::WHITE))
                            };
                            if ui
                                .add(btn.fill(bg).stroke(Stroke::new(1.2_f32, stroke)).min_size(Vec2::new(132.0, btn_h)))
                                .on_hover_text("Toggle best move arrow for this turn")
                                .clicked()
                            {
                                self.show_missed_best = !self.show_missed_best;
                            }
                        } else {
                            let btn = egui::Button::new(
                                RichText::new("Best: —")
                                    .strong()
                                    .size(14.0)
                                    .color(rukh::theme::DISABLED_FG),
                            )
                            .fill(rukh::theme::DISABLED_BG)
                            .stroke(Stroke::new(1.0_f32, rukh::theme::BORDER_SUBTLE))
                            .min_size(Vec2::new(132.0, btn_h));
                            ui.add_enabled(false, btn);
                        }
                    }
                });
            });
        });
    }

    fn draw_side_panel(&mut self, ui: &mut Ui) {
        // Persistent opening name box visible from start to end of game & during review.
        let cur_hash = hash_position(self.active_pos());
        let cache_id = egui::Id::new("opening_name_cache");
        let cached: Option<(u64, Option<String>)> = ui.ctx().data_mut(|d| d.get_temp(cache_id));
        let cur_name = match cached {
            Some((h, name)) if h == cur_hash => name,
            _ => {
                let name = self.book.lookup(cur_hash).map(|o| o.name.clone());
                ui.ctx().data_mut(|d| d.insert_temp(cache_id, (cur_hash, name.clone())));
                name
            }
        };

        let last_op_id = egui::Id::new("last_known_opening_name");
        let game_root_hash = self.game.hashes.first().copied().unwrap_or(0);
        let prev_saved: Option<(u64, String)> = ui.ctx().data_mut(|d| d.get_temp(last_op_id));
        let fallback_name = self
            .review
            .opening_name
            .clone()
            .or_else(|| {
                prev_saved
                    .filter(|(rh, _)| *rh == game_root_hash)
                    .map(|(_, n)| n)
            })
            .unwrap_or_else(|| "Opening".to_string());
        let display_name = if let Some(name) = cur_name {
            ui.ctx().data_mut(|d| d.insert_temp(last_op_id, (game_root_hash, name.clone())));
            name
        } else {
            fallback_name
        };

        egui::Frame::new()
            .fill(PANEL_BG_DARK)
            .corner_radius(CornerRadius::same(RADIUS_MD))
            .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, SPACE_SM as i8))
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(&display_name)
                            .strong()
                            .size(22.0)
                            .color(Color32::from_rgb(130, 195, 255)),
                    )
                    .wrap(),
                );
            });
        ui.add_space(4.0);

        let caps = self.workspace_caps();
        if self.right_tab == RightTab::Review && !caps.allow_review_tab {
            self.right_tab = RightTab::Moves;
        }
        if self.right_tab == RightTab::Engine && !caps.allow_tools_tab {
            self.right_tab = RightTab::Moves;
        }
        // Right-panel tabs (scoped to active workspace mode).
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.right_tab, RightTab::Moves, "Moves");
            if caps.allow_review_tab {
                ui.selectable_value(&mut self.right_tab, RightTab::Review, "Review");
            }
            if caps.allow_tools_tab {
                ui.selectable_value(&mut self.right_tab, RightTab::Engine, "Tools");
            }
        });
        ui.separator();

        match self.right_tab {
            RightTab::Moves => self.draw_moves_list(ui),
            RightTab::Review => self.draw_review_tab(ui),
            RightTab::Engine => self.draw_tools_tab(ui),
        }
    }

    fn draw_context_cards(&mut self, ui: &mut Ui) {
        let caps = self.workspace_caps();
        if !caps.allow_live_tools {
            return;
        }
        // MultiPV & Dual Engine Comparison (#1, #5).
        if self.live_enabled {
            self.draw_multipv_and_compare_box(ui);
            ui.add_space(4.0);
        }
        // Syzygy Endgame Tablebase (#3).
        self.draw_tablebase_box(ui);

        // Move reason & Rukh AI note card.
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
                .corner_radius(CornerRadius::same(8))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    if let Some(ev) = &active_ev {
                        ui.label(
                            RichText::new(format!("{}: {}", class_ui_label(self.settings.language, ev.class), ev.reason))
                                .strong()
                                .size(13.5)
                                .color(ev.class.color()),
                        );
                    }
                    if let Some(note) = &active_note {
                        ui.add_space(SPACE_XS);
                        ui.label(
                            RichText::new(format!("Rukh: {note}"))
                                .size(12.5)
                                .color(Color32::from_gray(235)),
                        );
                    }
                });
            ui.add_space(4.0);
        }
    }

    fn draw_moves_list(&mut self, ui: &mut Ui) {
        let caps = self.workspace_caps();
        self.draw_context_cards(ui);
        if caps.allow_variation_tree {
            self.draw_variation_tree_panel(ui);
        }
        let chip_w = ((ui.available_width() - 44.0) * 0.5).max(76.0);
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
                        ui.add_sized(Vec2::new(28.0, 20.0), egui::Label::new(RichText::new(format!("{fullmove}.")).color(TEXT_DIM).size(12.0)));
                        if is_white_row {
                            let sel = *eply == i + 1;
                            let san = &eg.sans[i];
                            let ev_opt = self.explore_review.as_ref().and_then(|er| er.moves.get(i)).and_then(|o| o.as_ref());
                            let btn = if let Some(ev) = ev_opt {
                                let col = ev.class.color();
                                if let Some(tex) = self.badges.texture(ev.class) {
                                    egui::Button::image_and_text((tex.id(), Vec2::splat(14.0)), RichText::new(san).color(col).size(13.0))
                                } else {
                                    egui::Button::new(RichText::new(format!("{san}{}", ev.class.nag())).color(col).size(13.0))
                                }
                            } else {
                                egui::Button::new(RichText::new(san).color(Color32::from_gray(225)).size(13.0))
                            };
                            if ui
                                .add(
                                    btn.fill(if sel { Color32::from_rgb(95, 62, 36) } else { Color32::TRANSPARENT })
                                        .min_size(Vec2::new(chip_w, 22.0)),
                                )
                                .clicked()
                            {
                                jump_var = Some(i + 1);
                            }
                            i += 1;
                        } else {
                            ui.add_sized(Vec2::new(chip_w, 22.0), egui::Label::new(RichText::new("...").color(TEXT_DIM)));
                        }
                        if i < n {
                            let sel = *eply == i + 1;
                            let san = &eg.sans[i];
                            let ev_opt = self.explore_review.as_ref().and_then(|er| er.moves.get(i)).and_then(|o| o.as_ref());
                            let btn = if let Some(ev) = ev_opt {
                                let col = ev.class.color();
                                if let Some(tex) = self.badges.texture(ev.class) {
                                    egui::Button::image_and_text((tex.id(), Vec2::splat(14.0)), RichText::new(san).color(col).size(13.0))
                                } else {
                                    egui::Button::new(RichText::new(format!("{san}{}", ev.class.nag())).color(col).size(13.0))
                                }
                            } else {
                                egui::Button::new(RichText::new(san).color(Color32::from_gray(225)).size(13.0))
                            };
                            if ui
                                .add(
                                    btn.fill(if sel { Color32::from_rgb(95, 62, 36) } else { Color32::TRANSPARENT })
                                        .min_size(Vec2::new(chip_w, 22.0)),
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
                self.explore_review = None;
                self.tree.goto_mainline_ply(self.ply);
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
                ui.label(RichText::new("Play moves on the board or click 'Import'.").color(TEXT_DIM));
                return;
            }
            let start_white = self.game.positions[0].turn() == Color::White;
            let mut fullmove = u32::from(self.game.positions[0].fullmoves());
            let mut i = 0usize;
            while i < n {
                let is_white_row = if i == 0 { start_white } else { true };
                ui.horizontal(|ui| {
                    ui.add_sized(Vec2::new(28.0, 20.0), egui::Label::new(RichText::new(format!("{fullmove}.")).color(TEXT_DIM).size(12.0)));
                    if is_white_row {
                        if self.draw_move_chip(ui, i, chip_w) {
                            jump_to = Some(i + 1);
                        }
                        i += 1;
                    } else {
                        ui.add_sized(Vec2::new(chip_w, 22.0), egui::Label::new(RichText::new("...").color(TEXT_DIM)));
                    }
                    if i < n {
                        if self.draw_move_chip(ui, i, chip_w) {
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

    fn draw_move_chip(&self, ui: &mut Ui, i: usize, chip_w: f32) -> bool {
        let san = &self.game.sans[i];
        let selected = self.explore.is_none() && self.ply == i + 1;
        let eval = self.review.moves.get(i).and_then(|o| o.as_ref());
        let btn = if let Some(ev) = eval {
            let color = ev.class.color();
            if let Some(tex) = self.badges.texture(ev.class) {
                egui::Button::image_and_text(
                    (tex.id(), Vec2::splat(14.0)),
                    RichText::new(san).color(color).size(13.0),
                )
            } else {
                egui::Button::new(
                    RichText::new(format!("{san}{}", ev.class.nag()))
                        .color(color)
                        .size(13.0),
                )
            }
        } else {
            egui::Button::new(RichText::new(san).color(Color32::from_gray(225)).size(13.0))
        }
        .fill(if selected { Color32::from_rgb(72, 95, 50) } else { Color32::TRANSPARENT })
        .min_size(Vec2::new(chip_w, 22.0));
        let resp = ui.add(btn);
        if let Some(ev) = eval {
            if resp.hovered() {
                resp.clone().on_hover_ui(|ui| {
                    ui.label(format!(
                        "{} (Accuracy {:.0}%)",
                        class_ui_label(self.settings.language, ev.class),
                        ev.accuracy
                    ));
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

        let w = self.review.white.clone();
        let b = self.review.black.clone();
        let mut jump: Option<usize> = None;
        let mut open_picker = false;

        ScrollArea::vertical().id_salt("review_tab_scroll").auto_shrink([false, false]).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            let eng_label = self
                .review_engine_label
                .as_deref()
                .unwrap_or("Not reviewed yet");
            ui.add(egui::Label::new(RichText::new(format!("Reviewed by: {eng_label}")).strong().size(13.0).color(ACCENT)).truncate());
            if ui.small_button("Change engine").clicked() {
                open_picker = true;
            }
        });
        ui.add_space(SPACE_SM);

        // Large accuracy cards for White & Black.
        ui.columns(2, |cols| {
            for (idx, (name, st, bg, fg)) in [
                (self.game.player(Color::White), &w, Color32::from_rgb(235, 235, 230), Color32::BLACK),
                (self.game.player(Color::Black), &b, Color32::from_rgb(48, 46, 42), Color32::WHITE),
            ]
            .into_iter()
            .enumerate()
            {
                egui::Frame::new()
                    .fill(bg)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(8.0)
                    .show(&mut cols[idx], |ui| {
                        ui.add(egui::Label::new(RichText::new(name).strong().size(12.5).color(fg)).truncate());
                        ui.label(RichText::new(format!("{:.1}%", st.accuracy)).strong().size(22.0).color(ACCENT));
                    });
            }
        });

        ui.add_space(8.0);
        if let Some((prev_name, prev_rev)) = &self.prev_review {
            let cur_name = self.review_engine_label.as_deref().unwrap_or("Current");
            egui::Frame::new()
                .fill(PANEL_BG_DARK)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.label(RichText::new("Engine Comparison").strong().size(13.0).color(ACCENT));
                    egui::Grid::new("duel_grid").num_columns(3).spacing([SPACE_MD, SPACE_XS]).show(ui, |ui| {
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
            ui.add_space(SPACE_SM);
        }

        let grid_w = ui.available_width();
        let label_col_w = (grid_w * 0.56).max(120.0);
        let num_col_w = ((grid_w - label_col_w) * 0.5).max(36.0);
        let primary_rows = [
            (MoveClass::Brilliant, w.brilliant, b.brilliant),
            (MoveClass::Great, w.great, b.great),
            (MoveClass::Best, w.best, b.best),
            (MoveClass::Book, w.book, b.book),
            (MoveClass::Excellent, w.excellent, b.excellent),
            (MoveClass::Mistake, w.mistake, b.mistake),
            (MoveClass::Blunder, w.blunder, b.blunder),
        ];
        let detail_rows = [
            (MoveClass::Good, w.good, b.good),
            (MoveClass::Forced, w.forced, b.forced),
            (MoveClass::Inaccuracy, w.inaccuracy, b.inaccuracy),
            (MoveClass::Miss, w.miss, b.miss),
        ];

        let mut draw_cls_rows = |ui: &mut Ui, id_salt: &str, rows: &[(MoveClass, usize, usize)]| {
            egui::Grid::new(id_salt)
                .striped(true)
                .spacing([SPACE_SM, SPACE_SM])
                .min_col_width(num_col_w)
                .num_columns(3)
                .show(ui, |ui| {
                    for &(class, wc, bc) in rows {
                        let col = class.color();
                        let group = review_class_group(class);
                        let mut items: Vec<(usize, MoveClass, String, bool)> = Vec::new();
                        for i in 0..self.game.len().min(self.review.moves.len()) {
                            if let Some(ev) = self.review.moves[i].as_ref() {
                                if group.contains(&ev.class) {
                                    if let (Some(pos), Some(san)) = (self.game.positions.get(i), self.game.sans.get(i)) {
                                        let white_moved = pos.turn() == Color::White;
                                        items.push((i, ev.class, san.clone(), white_moved));
                                    }
                                }
                            }
                        }
                        let is_expanded = self.review_expanded_class == Some(class);
                        let row = ui.allocate_ui(Vec2::new(label_col_w, 28.0), |ui| {
                            ui.horizontal(|ui| {
                                if let Some(tex) = self.badges.texture(class) {
                                    ui.image((tex.id(), Vec2::splat(24.0)));
                                }
                                ui.label(
                                    RichText::new(class_ui_label(self.settings.language, class))
                                        .strong()
                                        .size(14.0)
                                        .color(col),
                                );
                            });
                        });
                        let r = ui.interact(row.response.rect, egui::Id::new(("cls_row", class.label())), Sense::click());
                        let cur_ply = self.ply;
                        if r.hovered() && !items.is_empty() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if r.clicked() && !items.is_empty() {
                            if is_expanded {
                                self.review_expanded_class = None;
                            } else {
                                self.review_expanded_class = Some(class);
                                let target = items.iter().find(|it| it.0 + 1 > cur_ply).unwrap_or(&items[0]);
                                jump = Some(target.0 + 1);
                            }
                        }
                        ui.label(RichText::new(wc.to_string()).strong().size(15.0));
                        ui.label(RichText::new(bc.to_string()).strong().size(15.0));
                        ui.end_row();
                    }
                });
        };

        draw_cls_rows(ui, "review_grid_primary", &primary_rows);

        ui.add_space(4.0);
        let toggle_lbl = if self.review_details_expanded {
            tr(self.settings.language, "review_hide_details")
        } else {
            tr(self.settings.language, "review_more_details")
        };
        let (bar_rect, bar_resp) = ui.allocate_exact_size(Vec2::new(grid_w, 26.0), Sense::click());
        let bar_bg = if bar_resp.hovered() {
            Color32::from_rgb(56, 54, 50)
        } else {
            PANEL_BG_DARK
        };
        let painter = ui.painter();
        painter.rect_filled(bar_rect, CornerRadius::same(RADIUS_SM), bar_bg);
        painter.rect_stroke(
            bar_rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(1.0_f32, Color32::from_gray(72)),
            egui::StrokeKind::Inside,
        );
        let fg = if bar_resp.hovered() { Color32::WHITE } else { TEXT_DIM };
        painter.text(
            bar_rect.center() - Vec2::new(8.0, 0.0),
            egui::Align2::CENTER_CENTER,
            toggle_lbl,
            egui::FontId::proportional(12.5),
            fg,
        );
        let ac = Pos2::new(bar_rect.right() - 16.0, bar_rect.center().y);
        let arrow_pts = if self.review_details_expanded {
            vec![ac + Vec2::new(-5.0, 2.5), ac + Vec2::new(5.0, 2.5), ac + Vec2::new(0.0, -3.5)]
        } else {
            vec![ac + Vec2::new(-5.0, -2.5), ac + Vec2::new(5.0, -2.5), ac + Vec2::new(0.0, 3.5)]
        };
        painter.add(egui::Shape::convex_polygon(arrow_pts, fg, Stroke::NONE));
        if bar_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if bar_resp.clicked() {
            self.review_details_expanded = !self.review_details_expanded;
        }

        if self.review_details_expanded {
            ui.add_space(4.0);
            draw_cls_rows(ui, "review_grid_details", &detail_rows);
        } else if let Some(exp) = self.review_expanded_class {
            if matches!(
                exp,
                MoveClass::Good
                    | MoveClass::Forced
                    | MoveClass::Inaccuracy
                    | MoveClass::Miss
            ) {
                self.review_expanded_class = None;
            }
        }

        if let Some(exp_cls) = self.review_expanded_class {
            let group = review_class_group(exp_cls);
            let mut items: Vec<(usize, MoveClass, String, bool)> = Vec::new();
            for i in 0..self.game.len().min(self.review.moves.len()) {
                if let Some(ev) = self.review.moves[i].as_ref() {
                    if group.contains(&ev.class) {
                        if let (Some(pos), Some(san)) = (self.game.positions.get(i), self.game.sans.get(i)) {
                            let white_moved = pos.turn() == Color::White;
                            items.push((i, ev.class, san.clone(), white_moved));
                        }
                    }
                }
            }
            if !items.is_empty() {
                ui.add_space(4.0);
                egui::Frame::new()
                    .fill(PANEL_BG_DARK)
                    .stroke(Stroke::new(1.0_f32, exp_cls.color().gamma_multiply(0.7)))
                    .corner_radius(CornerRadius::same(RADIUS_MD))
                    .inner_margin(SPACE_SM)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} moves ({})",
                                    class_ui_label(self.settings.language, exp_cls),
                                    items.len()
                                ))
                                .small()
                                .strong()
                                .color(exp_cls.color()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("x").clicked() {
                                    self.review_expanded_class = None;
                                }
                            });
                        });
                        ui.add_space(4.0);
                        let white_items: Vec<_> = items.iter().filter(|it| it.3).collect();
                        let black_items: Vec<_> = items.iter().filter(|it| !it.3).collect();
                        let white_name = self.game.player(Color::White).to_string();
                        let black_name = self.game.player(Color::Black).to_string();

                        for (side_label, side_color, side_items) in [
                            (format!("{} ({})", white_name, white_items.len()), Color32::from_rgb(235, 235, 230), white_items),
                            (format!("{} ({})", black_name, black_items.len()), Color32::from_rgb(160, 165, 175), black_items),
                        ] {
                            egui::Frame::new()
                                .fill(Color32::from_rgb(28, 30, 35))
                                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(48, 52, 60)))
                                .corner_radius(CornerRadius::same(RADIUS_SM))
                                .inner_margin(egui::Margin::symmetric(SPACE_SM as i8, SPACE_XS as i8))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(side_label).small().strong().color(side_color));
                                    if side_items.is_empty() {
                                        ui.label(RichText::new("—").small().color(TEXT_DIM));
                                    } else {
                                        ui.horizontal(|ui| {
                                            for (i, cls, san, white_moved) in side_items {
                                                let num = i / 2 + 1;
                                                let txt = if *white_moved { format!("{num}. {san}") } else { format!("{num}... {san}") };
                                                let sel = self.ply == i + 1;
                                                if ui
                                                    .add(
                                                        egui::Button::new(RichText::new(txt).small().color(if sel { Color32::WHITE } else { cls.color() }))
                                                            .fill(if sel { Color32::from_rgb(72, 95, 50) } else { PANEL_BG }),
                                                    )
                                                    .clicked()
                                                {
                                                    jump = Some(i + 1);
                                                }
                                            }
                                        });
                                    }
                                });
                            ui.add_space(4.0);
                        }
                    });
            }
        }

        });

        if open_picker {
            self.show_review_picker = true;
        }
        if let Some(p) = jump {
            self.goto_ply(p);
        }
    }

    fn draw_tools_tab(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().id_salt("tools_tab_scroll").auto_shrink([false, false]).show(ui, |ui| {
        ui.label("Load FEN:");
        ui.horizontal(|ui| {
            let fen_w = (ui.available_width() - 52.0).max(120.0);
            ui.add(egui::TextEdit::singleline(&mut self.fen_input).desired_width(fen_w));
            if ui.button("Set").clicked() {
                match GameRecord::from_fen(&self.fen_input) {
                    Ok(g) => {
                        self.reset_workspace_modes();
                        self.load_game(g);
                        self.set_toast("FEN loaded.", false);
                    }
                    Err(e) => self.set_toast(e, true),
                }
            }
        });
        ui.add_space(SPACE_SM);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Copy FEN").clicked() {
                let fen = shakmaty::fen::Fen::from_position(
                    self.active_pos().clone(),
                    shakmaty::EnPassantMode::Legal,
                )
                .to_string();
                ui.ctx().copy_text(fen);
                self.set_toast("FEN copied.", false);
            }
            if ui.button("Copy PGN").clicked() {
                let pgn = self
                    .explore
                    .as_ref()
                    .map(|(_, eg)| eg.to_pgn())
                    .unwrap_or_else(|| self.game.to_pgn());
                ui.ctx().copy_text(pgn);
                self.set_toast("PGN copied.", false);
            }
        });
        ui.add_space(SPACE_MD);
        ui.label(RichText::new("AI Chess Coach (Rukh / Groq)").strong());
        ui.checkbox(&mut self.ai_auto_explain, "Auto-explain moves after review");
        let missing_inet = !self.settings.allow_internet;
        let missing_key = self.ai_cfg.api_key.trim().is_empty();
        if missing_inet || missing_key {
            ui.horizontal_wrapped(|ui| {
                let msg = if missing_inet {
                    "Internet access is disabled."
                } else {
                    "Groq API key not set yet."
                };
                ui.label(RichText::new(msg).small().color(Color32::from_rgb(240, 185, 90)));
                if ui.small_button("Open Settings...").clicked() {
                    self.settings_tab = if missing_inet {
                        settings_ui::SettingsTab::General
                    } else {
                        settings_ui::SettingsTab::Ai
                    };
                    self.show_settings = true;
                }
            });
        }
        let ai_busy = self.ai_rx.is_some();
        if ui
            .add_enabled(
                !ai_busy,
                egui::Button::new(RichText::new(if ai_busy { "Asking Rukh..." } else { "Ask Rukh to Explain" }).color(Color32::WHITE))
                    .fill(Color32::from_rgb(56, 110, 175)),
            )
            .clicked()
        {
            self.request_ai_explain(self.ply, true);
        }
        if let Some(reply) = self.ai_reply.as_deref().filter(|s| !s.trim().is_empty()) {
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(PANEL_BG_DARK)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        ui.label(RichText::new(reply).size(12.5).color(Color32::from_gray(230)));
                    });
                });
        }
        ui.add_space(SPACE_MD);
        ui.label(RichText::new("Unique tools").strong());
        ui.label(RichText::new("- Control Heatmap: blue = White control, red = Black control.").small().color(TEXT_DIM));
        ui.label(RichText::new("- Threat: shows what the opponent threatens if it were their turn.").small().color(TEXT_DIM));
        ui.label(RichText::new("- Sharpness (!): highlights only-moves where alternatives drop >= 15%.").small().color(TEXT_DIM));
        ui.label(RichText::new("- Time Trouble: correlates clock < 30s with mistakes.").small().color(TEXT_DIM));
        });
    }

    fn draw_import_body(&mut self, ui: &mut Ui, list_max_h: f32) {
                let busy = self.import_rx.is_some();
                let lang = self.settings.language;

                match self.import_tab {
                    ImportTab::Lichess | ImportTab::ChessCom => {
                        if !self.settings.allow_internet {
                            egui::Frame::new()
                                .fill(Color32::from_rgb(48, 42, 34))
                                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(220, 165, 70)))
                                .corner_radius(CornerRadius::same(RADIUS_MD))
                                .inner_margin(SPACE_SM)
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Internet access is disabled. Enable it to fetch online games.").small().color(Color32::from_rgb(245, 200, 95)));
                                        if ui.button(tr(lang, "enable_internet")).clicked() {
                                            self.settings.allow_internet = true;
                                            self.settings.save();
                                        }
                                    });
                                });
                            ui.add_space(SPACE_SM);
                        }
                        let is_lichess = self.import_tab == ImportTab::Lichess;
                        let plat_col = if is_lichess {
                            Color32::from_rgb(70, 145, 165)
                        } else {
                            ACCENT
                        };
                        let mut trigger_fetch: Option<String> = None;
                        ui.horizontal(|ui| {
                            ui.label("Username:");
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut self.import_user)
                                    .desired_width(220.0)
                                    .hint_text(if is_lichess { "Lichess username..." } else { "Chess.com username..." }),
                            );
                            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                            let can_fetch = !busy && self.settings.allow_internet;
                            if ui.add_enabled(can_fetch, egui::Button::new(RichText::new("Fetch Recent").strong().color(Color32::WHITE)).fill(plat_col)).clicked() || (enter && can_fetch) {
                                if self.import_user.trim().is_empty() {
                                    self.import_err = Some("Enter a username first.".into());
                                } else {
                                    trigger_fetch = Some(self.import_user.clone());
                                }
                            }
                            let u = self.import_user.trim().to_string();
                            let refresh_btn = if let Some(tex) = &self.menu_icons.refresh {
                                egui::Button::image((tex.id(), Vec2::splat(16.0)))
                                    .min_size(Vec2::splat(26.0))
                            } else {
                                egui::Button::new("R")
                            };
                            if ui
                                .add_enabled(can_fetch && !u.is_empty(), refresh_btn)
                                .on_hover_text("Refresh games")
                                .clicked()
                            {
                                self.import_results.clear();
                                trigger_fetch = Some(u.clone());
                            }
                            if !u.is_empty() {
                                let is_starred = self
                                    .starred_users
                                    .iter()
                                    .any(|(li, n)| *li == is_lichess && n.eq_ignore_ascii_case(&u));
                                let lbl = if is_starred { "Starred" } else { "Star" };
                                let star_btn = if let Some(tex) = &self.menu_icons.review {
                                    egui::Button::image_and_text((tex.id(), Vec2::splat(14.0)), lbl)
                                } else {
                                    egui::Button::new(lbl)
                                };
                                if ui.add(star_btn).on_hover_text("Pin this account to Review Game panel").clicked() {
                                    let added = self.toggle_starred_user(is_lichess, &u);
                                    if added {
                                        self.set_toast(format!("Starred {u}."), false);
                                    } else {
                                        self.set_toast(format!("Removed {u}."), false);
                                    }
                                }
                            }
                        });
                        let recents = if is_lichess {
                            self.recent_users.lichess.clone()
                        } else {
                            self.recent_users.chesscom.clone()
                        };
                        if !recents.is_empty() {
                            let mut remove_recent: Option<String> = None;
                            let mut clear_recents = false;
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Recent:").small().color(TEXT_DIM));
                                for name in recents {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = SPACE_XS;
                                        if ui.add_enabled(!busy && self.settings.allow_internet, egui::Button::new(RichText::new(&name).small())).clicked() {
                                            self.import_user = name.clone();
                                            trigger_fetch = Some(name.clone());
                                        }
                                        if ui.add(egui::Button::new(RichText::new("x").small().color(TEXT_DIM))).on_hover_text("Remove").clicked() {
                                            remove_recent = Some(name);
                                        }
                                    });
                                }
                                if ui.small_button("Clear").on_hover_text("Clear all recent searches").clicked() {
                                    clear_recents = true;
                                }
                            });
                            if clear_recents {
                                self.recent_users.clear(is_lichess);
                            } else if let Some(name) = remove_recent {
                                self.recent_users.remove(is_lichess, &name);
                            }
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
                        ui.label("Paste Lichess/Chess.com game URL, game ID, or PGN (PGN works offline):");
                        ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut self.import_pgn)
                                    .desired_rows(6)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                        if ui.add_enabled(!busy, egui::Button::new("Load")).clicked() {
                            let input = self.import_pgn.trim().to_string();
                            if input.is_empty() {
                                self.import_err = Some("Paste a game URL or PGN first.".into());
                            } else if is_remote_url(&input) && !self.settings.allow_internet {
                                self.import_err = Some("Internet access is disabled. Enable it in Settings -> General to fetch URLs.".into());
                            } else {
                                let (tx, rx) = mpsc::channel();
                                std::thread::spawn(move || {
                                    let _ = tx.send(import_url_or_pgn(&input));
                                });
                                self.import_rx = Some(rx);
                                self.import_err = None;
                            }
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
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{} games fetched", self.import_results.len())).small().color(TEXT_DIM));
                        if ui
                            .add(egui::Button::new(RichText::new("Batch Review All & Summary").strong().color(Color32::WHITE)).fill(Color32::from_rgb(52, 74, 118)))
                            .clicked()
                        {
                            let games: Vec<GameRecord> = self.import_results.iter().map(|i| i.game.clone()).collect();
                            self.batch_ui.player_name = self.import_user.trim().to_string();
                            self.show_import = false;
                            self.go_to_screen(Screen::BatchSummary);
                            self.launch_batch_runner(games);
                        }
                    });
                    ui.add_space(4.0);
                    let mut chosen = None;
                    let mut chosen_pb_scan = None;
                    let mut chosen_qr_jump: Option<(usize, usize)> = None;
                    ScrollArea::vertical()
                        .id_salt("import_games_list_scroll")
                        .auto_shrink([false, false])
                        .max_height(list_max_h)
                        .show(ui, |ui| {
                        for (idx, item) in self.import_results.iter().enumerate() {
                            let w = item.game.player(Color::White);
                            let b = item.game.player(Color::Black);
                            let we = item.game.elo(Color::White).unwrap_or_else(|| "?".into());
                            let be = item.game.elo(Color::Black).unwrap_or_else(|| "?".into());
                            let res = item.game.result();
                            let try_cc = item.game.source == rukh::game::GameSource::ChessCom;
                            let item_date = item.game.header("Date").unwrap_or("").trim();
                            let item_plies = item.game.len();
                            let saved_idx = self.review_history.entries.iter().position(|e| {
                                e.white.eq_ignore_ascii_case(&w)
                                    && e.black.eq_ignore_ascii_case(&b)
                                    && e.moves.len() == item_plies
                                    && (e.date == item_date || item_date.is_empty() || e.date.is_empty())
                            });
                            let is_reviewed = saved_idx.is_some();
                            let card_bg = if is_reviewed {
                                Color32::from_rgb(44, 72, 46)
                            } else {
                                PANEL_BG_DARK
                            };
                            let card_stroke = if is_reviewed {
                                egui::Stroke::new(1.0_f32, Color32::from_rgb(122, 200, 96))
                            } else {
                                egui::Stroke::NONE
                            };

                            let frame_resp = egui::Frame::new()
                                .fill(card_bg)
                                .stroke(card_stroke)
                                .corner_radius(CornerRadius::same(RADIUS_MD))
                                .inner_margin(SPACE_SM)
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
                                                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                                                let p = ui.painter();
                                                let c = icon_rect.center();
                                                let st = egui::Stroke::new(1.6_f32, t_col);
                                                match t_lbl {
                                                    "Resigned" => {
                                                        // Vector flag
                                                        p.line_segment([Pos2::new(c.x - 4.0, c.y + 6.0), Pos2::new(c.x - 4.0, c.y - 6.0)], st);
                                                        let flag = vec![
                                                            Pos2::new(c.x - 4.0, c.y - 6.0),
                                                            Pos2::new(c.x + 5.0, c.y - 3.5),
                                                            Pos2::new(c.x - 4.0, c.y - 0.5),
                                                        ];
                                                        p.add(egui::Shape::convex_polygon(flag, t_col, egui::Stroke::NONE));
                                                    }
                                                    "Timeout" => {
                                                        // Vector clock
                                                        p.circle_stroke(c, 6.0, st);
                                                        p.line_segment([c, Pos2::new(c.x, c.y - 3.5)], st);
                                                        p.line_segment([c, Pos2::new(c.x + 3.0, c.y + 1.0)], st);
                                                    }
                                                    "Checkmate" => {
                                                        // Vector crown
                                                        let pts = vec![
                                                            Pos2::new(c.x - 6.0, c.y + 4.0),
                                                            Pos2::new(c.x - 6.0, c.y - 2.0),
                                                            Pos2::new(c.x - 2.5, c.y + 1.0),
                                                            Pos2::new(c.x, c.y - 5.0),
                                                            Pos2::new(c.x + 2.5, c.y + 1.0),
                                                            Pos2::new(c.x + 6.0, c.y - 2.0),
                                                            Pos2::new(c.x + 6.0, c.y + 4.0),
                                                        ];
                                                        p.add(egui::Shape::closed_line(pts, st));
                                                    }
                                                    "Disconnected" => {
                                                        // Vector X
                                                        p.line_segment([Pos2::new(c.x - 4.5, c.y - 4.5), Pos2::new(c.x + 4.5, c.y + 4.5)], st);
                                                        p.line_segment([Pos2::new(c.x + 4.5, c.y - 4.5), Pos2::new(c.x - 4.5, c.y + 4.5)], st);
                                                    }
                                                    _ => {
                                                        // Vector equals (Draw / Agreement / Stalemate / Repetition / Insufficient)
                                                        p.line_segment([Pos2::new(c.x - 5.0, c.y - 2.5), Pos2::new(c.x + 5.0, c.y - 2.5)], st);
                                                        p.line_segment([Pos2::new(c.x - 5.0, c.y + 2.5), Pos2::new(c.x + 5.0, c.y + 2.5)], st);
                                                    }
                                                }
                                                ui.label(RichText::new(t_lbl).strong().small().color(t_col));
                                            }
                                        });
                                    });
                                    ui.label(RichText::new(&item.subtitle).small().color(TEXT_DIM));
                                })
                                .response
                                .interact(Sense::click());
                            if is_reviewed {
                                let r = frame_resp.rect;
                                let bar_rect = egui::Rect::from_min_max(
                                    Pos2::new(r.left() + 8.0, r.top()),
                                    Pos2::new(r.right() - 8.0, r.top() + 3.0),
                                );
                                ui.painter().rect_filled(
                                    bar_rect,
                                    CornerRadius::same(2),
                                    Color32::from_rgb(142, 224, 112),
                                );
                            }
                            if frame_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if frame_resp.clicked() {
                                chosen = Some((idx, saved_idx));
                            }
                            let _ = &frame_resp;
                            let searched_l = self.import_user.trim().to_lowercase();
                            let qr_sig = format!("{}|{}|{}|{}|{}", searched_l, w.to_lowercase(), b.to_lowercase(), item_plies, item_date);
                            let qr_cache_id = egui::Id::new("qr_recent_cache");
                            let cached_qr = ui.ctx().data_mut(|d| {
                                d.get_temp::<Vec<(String, Vec<(MoveClass, usize, usize)>)>>(qr_cache_id)
                                    .and_then(|v| v.into_iter().find(|(k, _)| k == &qr_sig).map(|(_, r)| r))
                            });
                            let pb_id = egui::Id::new(("pb_scan_state", idx));
                            let pb_state = ui.ctx().data_mut(|d| {
                                d.get_temp::<std::sync::Arc<std::sync::Mutex<Option<Option<Vec<(MoveClass, usize, usize)>>>>>>(pb_id)
                            });
                            let history_qr: Option<Vec<(MoveClass, usize, usize)>> = saved_idx
                                .and_then(|si| self.review_history.entries.get(si))
                                .map(|entry| {
                                    let target_side: Option<Color> = if !searched_l.is_empty() {
                                        if entry.white.trim().to_lowercase() == searched_l {
                                            Some(Color::White)
                                        } else if entry.black.trim().to_lowercase() == searched_l {
                                            Some(Color::Black)
                                        } else {
                                            None
                                        }
                                    } else {
                                        None
                                    };
                                    let mut counts: std::collections::HashMap<MoveClass, (usize, usize)> =
                                        std::collections::HashMap::new();
                                    for (i_m, m) in entry.moves.iter().enumerate() {
                                        if let Some(side) = target_side {
                                            let is_white_mv = i_m % 2 == 0;
                                            if (side == Color::White && !is_white_mv) || (side == Color::Black && is_white_mv) {
                                                continue;
                                            }
                                        }
                                        let cls = MoveClass::from_label(&m.class_label);
                                        let e = counts.entry(cls).or_insert((0, i_m + 1));
                                        e.0 += 1;
                                    }
                                    let res_s = entry.result.as_str();
                                    let is_win = match target_side {
                                        Some(Color::White) => res_s == "1-0",
                                        Some(Color::Black) => res_s == "0-1",
                                        None => res_s == "1-0" || res_s == "0-1",
                                    };
                                    let priority = |c: MoveClass| -> i32 {
                                        match c {
                                            MoveClass::Brilliant => 100,
                                            MoveClass::Great => 80,
                                            MoveClass::Best => 70,
                                            MoveClass::Blunder => if is_win { 10 } else { 65 },
                                            MoveClass::Mistake => if is_win { 12 } else { 55 },
                                            MoveClass::Miss => if is_win { 14 } else { 50 },
                                            MoveClass::Inaccuracy => 35,
                                            MoveClass::Excellent => 30,
                                            MoveClass::Good => 20,
                                            MoveClass::Book | MoveClass::Forced => 5,
                                        }
                                    };
                                    let mut ranked: Vec<(MoveClass, usize, usize)> = counts
                                        .into_iter()
                                        .filter(|(c, (n, _))| *n > 0 && !matches!(c, MoveClass::Book | MoveClass::Forced))
                                        .map(|(c, (n, fp))| (c, n, fp))
                                        .collect();
                                    ranked.sort_by(|a, b| priority(b.0).cmp(&priority(a.0)).then_with(|| b.1.cmp(&a.1)));
                                    ranked.truncate(3);
                                    ranked
                                })
                                .filter(|v| !v.is_empty());
                            let cur_status = pb_state
                                .as_ref()
                                .and_then(|arc| arc.lock().ok().and_then(|g| g.clone()))
                                .or_else(|| cached_qr.map(Some))
                                .or_else(|| history_qr.map(Some));
                            if let Some(Some(ref r)) = cur_status {
                                if !r.is_empty() {
                                    let r_clone = r.clone();
                                    ui.ctx().data_mut(|d| {
                                        let mut cache = d
                                            .get_temp::<Vec<(String, Vec<(MoveClass, usize, usize)>)>>(qr_cache_id)
                                            .unwrap_or_default();
                                        cache.retain(|(k, _)| k != &qr_sig);
                                        cache.insert(0, (qr_sig.clone(), r_clone));
                                        cache.truncate(5);
                                        d.insert_temp(qr_cache_id, cache);
                                    });
                                }
                            }
                            match cur_status {
                                Some(Some(top3)) => {
                                    ui.add_space(-ui.spacing().item_spacing.y);
                                    let pill_resp = egui::Frame::new()
                                        .fill(Color32::from_rgb(28, 30, 28))
                                        .stroke(egui::Stroke::NONE)
                                        .corner_radius(CornerRadius { nw: 0, ne: 0, sw: RADIUS_SM, se: RADIUS_SM })
                                        .shadow(egui::epaint::Shadow {
                                            offset: [0, 3],
                                            blur: 6,
                                            spread: 0,
                                            color: Color32::from_black_alpha(60),
                                        })
                                        .inner_margin(egui::Margin::symmetric(SPACE_MD as i8, SPACE_XS as i8))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                for (cls, cnt, first_ply) in top3 {
                                                    let btn_resp = ui.horizontal(|ui| {
                                                        if let Some(tex) = self.badges.texture(cls) {
                                                            ui.image((tex.id(), Vec2::splat(20.0)));
                                                        }
                                                        ui.label(
                                                            RichText::new(format!("{} {cnt}", class_ui_label(self.settings.language, cls)))
                                                                .strong()
                                                                .size(12.0)
                                                                .color(cls.color()),
                                                        );
                                                    }).response.interact(Sense::click());
                                                    if btn_resp.hovered() {
                                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                                    }
                                                    if btn_resp.clicked() {
                                                        chosen_qr_jump = Some((idx, first_ply));
                                                    }
                                                    ui.add_space(SPACE_SM);
                                                }
                                            });
                                        });
                                    let pr = pill_resp.response.rect;
                                    let pst = egui::Stroke::new(1.0_f32, Color32::from_gray(55));
                                    ui.painter().line_segment([pr.left_top(), pr.left_bottom()], pst);
                                    ui.painter().line_segment([pr.left_bottom(), pr.right_bottom()], pst);
                                    ui.painter().line_segment([pr.right_top(), pr.right_bottom()], pst);
                                }
                                Some(None) => {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(RichText::new("Quick reviewing...").small().color(TEXT_DIM));
                                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
                                    });
                                }
                                None => {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Quick Review")
                                                    .strong()
                                                    .size(11.5)
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(Color32::from_rgb(27, 172, 166)),
                                        )
                                        .on_hover_text("Fast scan showing the top 3 move highlights")
                                        .clicked()
                                    {
                                        chosen_pb_scan = Some(idx);
                                    }
                                }
                            }
                            ui.add_space(SPACE_SM);
                        }
                        if self.import_tab != ImportTab::PgnOrUrl
                            && !self.import_user.trim().is_empty()
                            && self.import_results.len() < 200
                        {
                            let next_count = (self.import_results.len() + 20).min(200);
                            ui.add_space(4.0);
                            if ui
                                .add_enabled(
                                    !busy,
                                    egui::Button::new(
                                        RichText::new(format!("Load More Games (+20)"))
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgb(52, 74, 118))
                                    .min_size(Vec2::new(ui.available_width(), 30.0)),
                                )
                                .clicked()
                            {
                                let user = self.import_user.trim().to_string();
                                let is_lichess = self.import_tab == ImportTab::Lichess;
                                let (tx, rx) = mpsc::channel();
                                std::thread::spawn(move || {
                                    let r = if is_lichess {
                                        lichess::fetch_user_games(&user, next_count)
                                    } else {
                                        chesscom::fetch_user_games(&user, next_count)
                                    };
                                    let _ = tx.send(r);
                                });
                                self.import_rx = Some(rx);
                                self.import_err = None;
                            }
                        }
                    });
                    if let Some((gidx, jump_ply)) = chosen_qr_jump {
                        let g = self.import_results[gidx].game.clone();
                        self.reset_workspace_modes();
                        self.set_analysis_mode(false);
                        self.load_game(g);
                        self.go_to_screen(Screen::Workspace);
                        self.show_import = false;
                        self.start_review();
                        self.goto_ply(jump_ply);
                    }
                    if let Some(idx) = chosen_pb_scan {
                        let g = self.import_results[idx].game.clone();
                        let searched_l = self.import_user.trim().to_lowercase();
                        let eng_choice = self.engine_choice.clone();
                        let book = self.book.clone();
                        let cls_cfg = self.settings.classification.clone();
                        let workers = self.review_workers.clamp(2, 4);
                        let pb_opts = self.uci_opts_for(&eng_choice, 1, 64);
                        let pb_id = egui::Id::new(("pb_scan_state", idx));
                        let state = std::sync::Arc::new(std::sync::Mutex::new(Some(None)));
                        ui.ctx().data_mut(|d| d.insert_temp(pb_id, state.clone()));
                        let ctx_bg = ui.ctx().clone();
                        std::thread::spawn(move || {
                            let mut rev = GameReview::empty(g.len());
                            let fast_limits = Limits::depth(10).with_movetime(400);
                            let mut tasks = Vec::with_capacity(g.len() + 1);
                            for i in 0..=g.len() {
                                tasks.push(ReviewTask {
                                    index: i,
                                    pos: g.positions[i].clone(),
                                    history: g.history_before(i),
                                });
                            }
                            let runner = ReviewRunner::start_with_options(
                                eng_choice.clone(),
                                workers,
                                pb_opts,
                                tasks,
                                fast_limits,
                                2,
                            );
                            let mut done = 0usize;
                            let total = g.len() + 1;
                            while done < total {
                                match runner.rx.recv() {
                                    Ok(msg) => match msg {
                                        rukh::engine::jobs::ReviewEvent::Result { index, lines } => {
                                            if index < rev.positions.len() {
                                                rev.positions[index] = Some(lines);
                                            }
                                            done += 1;
                                        }
                                        rukh::engine::jobs::ReviewEvent::Finished => break,
                                        _ => {}
                                    },
                                    Err(_) => break,
                                }
                            }
                            rev.recompute_with_config(&g, &book, &cls_cfg);
                            let target_side: Option<Color> = if !searched_l.is_empty() {
                                if g.player(Color::White).trim().to_lowercase() == searched_l {
                                    Some(Color::White)
                                } else if g.player(Color::Black).trim().to_lowercase() == searched_l {
                                    Some(Color::Black)
                                } else {
                                    None
                                }
                            } else {
                                None
                            };
                            // Filter genuine sacrifice candidates for the searched player only: non-trivial, non-winning (>+6.0 excluded unless mate).
                            let mut sac_candidates: Vec<usize> = Vec::new();
                            let mut already_brilliant = false;
                            for (idx_m, m) in rev.moves.iter().enumerate() {
                                if let Some(side) = target_side {
                                    let is_white_mv = idx_m % 2 == 0;
                                    if (side == Color::White && !is_white_mv) || (side == Color::Black && is_white_mv) {
                                        continue;
                                    }
                                }
                                if let Some(mv) = m.as_ref() {
                                    if mv.class == MoveClass::Brilliant {
                                        already_brilliant = true;
                                        break;
                                    }
                                    let pv_end = (idx_m + 5).min(g.moves.len());
                                    let is_sac = mv.reason.to_lowercase().contains("sac")
                                        || rukh::engine::see::detect_sacrifice(
                                            &g.positions[idx_m],
                                            &g.positions[idx_m + 1],
                                            &g.moves[idx_m],
                                            &g.moves[idx_m + 1..pv_end],
                                        )
                                        .is_some_and(|s| s.role != shakmaty::Role::Pawn);
                                    let not_trivially_won = mv.ep_before < 0.90 || mv.reason.to_lowercase().contains("mate");
                                    let mat_deficit_in_favor = g.positions.get(idx_m + 1).map(|pos| {
                                        let mover = g.positions[idx_m].turn();
                                        let b = pos.board();
                                        let val = |c: Color| -> i32 {
                                            b.by_color(c).into_iter().map(|sq| match b.role_at(sq) {
                                                Some(shakmaty::Role::Pawn) => 1,
                                                Some(shakmaty::Role::Knight) | Some(shakmaty::Role::Bishop) => 3,
                                                Some(shakmaty::Role::Rook) => 5,
                                                Some(shakmaty::Role::Queen) => 9,
                                                _ => 0,
                                            }).sum()
                                        };
                                        let diff = val(mover) - val(mover.other());
                                        diff <= -3 && mv.ep_after >= 0.55
                                    }).unwrap_or(false);
                                    if (is_sac && (mv.win_loss <= 3.5 || mv.ep_after + 0.005 >= mv.ep_before) && not_trivially_won) || mat_deficit_in_favor {
                                        sac_candidates.push(idx_m);
                                    }
                                }
                            }
                            // Deep stability check on i, i+1, i+2 at depth 16 (2000ms) for sacrifice candidates.
                            if !already_brilliant && !sac_candidates.is_empty() {
                                let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                                let deep_limits = Limits::depth(16).with_movetime(2000);
                                if let Ok(mut eng) = eng_choice.create(1, 64) {
                                    for i in sac_candidates {
                                        for j in [i, i + 1, i + 2] {
                                            if j <= g.len() {
                                                let pos = g.positions[j].clone();
                                                let hist = g.history_before(j);
                                                if let Ok(lines) = eng.analyze(&pos, &hist, &deep_limits, 2, &stop, &mut |_| {}) {
                                                    rev.positions[j] = Some(lines);
                                                }
                                            }
                                        }
                                    }
                                }
                                rev.recompute_with_config(&g, &book, &cls_cfg);
                            }
                            // Build smart Top 3 classification summary:
                            // - Brilliant always comes first if present (then Great, Best, ...).
                            // - Otherwise rank by impact: Blunder, Mistake, Miss, Great, Best, Inaccuracy, Excellent, Good.
                            let mut counts: std::collections::HashMap<MoveClass, (usize, usize)> = std::collections::HashMap::new();
                            for (i_m, m) in rev.moves.iter().enumerate() {
                                if let Some(side) = target_side {
                                    let is_white_mv = i_m % 2 == 0;
                                    if (side == Color::White && !is_white_mv) || (side == Color::Black && is_white_mv) {
                                        continue;
                                    }
                                }
                                if let Some(mv) = m.as_ref() {
                                    let entry = counts.entry(mv.class).or_insert((0, i_m + 1));
                                    entry.0 += 1;
                                }
                            }
                            let res_str = g.result();
                            let is_win = match target_side {
                                Some(Color::White) => res_str == "1-0",
                                Some(Color::Black) => res_str == "0-1",
                                None => res_str == "1-0" || res_str == "0-1",
                            };
                            let priority = |c: MoveClass| -> i32 {
                                match c {
                                    MoveClass::Brilliant => 100,
                                    MoveClass::Great => 80,
                                    MoveClass::Best => 70,
                                    MoveClass::Blunder => if is_win { 10 } else { 65 },
                                    MoveClass::Mistake => if is_win { 12 } else { 55 },
                                    MoveClass::Miss => 50,
                                    MoveClass::Inaccuracy => 35,
                                    MoveClass::Excellent => if is_win { 62 } else { 25 },
                                    MoveClass::Good => if is_win { 58 } else { 15 },
                                    MoveClass::Book => 5,
                                    MoveClass::Forced => 40,
                                }
                            };
                            let mut ranked: Vec<(MoveClass, usize, usize)> = counts
                                .into_iter()
                                .filter(|(c, (cnt, _))| *cnt > 0 && *c != MoveClass::Book)
                                .map(|(c, (cnt, first_ply))| (c, cnt, first_ply))
                                .collect();
                            ranked.sort_by(|a, b| priority(b.0).cmp(&priority(a.0)).then_with(|| b.1.cmp(&a.1)));
                            ranked.truncate(3);
                            if let Ok(mut guard) = state.lock() {
                                *guard = Some(Some(ranked));
                            }
                            ctx_bg.request_repaint();
                        });
                    }
                    if let Some((idx, saved_idx)) = chosen {
                        let g = self.import_results[idx].game.clone();
                        let searched = self.import_user.trim().to_lowercase();
                        let flip_to_black = self.import_tab != ImportTab::PgnOrUrl
                            && !searched.is_empty()
                            && g.headers
                                .iter()
                                .any(|(k, v)| k.eq_ignore_ascii_case("Black") && v.trim().to_lowercase() == searched);
                        self.reset_workspace_modes();
                        self.set_analysis_mode(false);
                        self.load_game(g.clone());
                        self.flipped = flip_to_black;
                        self.go_to_screen(Screen::Workspace);
                        self.show_import = false;
                        if let Some(sidx) = saved_idx {
                            if let Some(entry) = self.review_history.entries.get(sidx).cloned() {
                                self.review = entry.to_game_review(&g, &self.book);
                                self.review_engine_label = Some(entry.engine.clone());
                                self.right_tab = RightTab::Review;
                                if entry.depth != self.review_depth && entry.depth > 0 {
                                    self.depth_prompt_open = Some((entry.depth, self.review_depth));
                                } else {
                                    self.set_toast("Loaded saved review from History.", false);
                                }
                            } else {
                                self.start_review();
                            }
                        } else {
                            self.start_review();
                        }
                    }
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

#[allow(clippy::too_many_arguments)]
fn showcase_player_meta(name: &str) -> Option<(&'static str, u16, &'static str)> {
    let target = name.trim();
    if target.is_empty() {
        return None;
    }
    for sg in rukh::showcase::SHOWCASE_GAMES {
        let mut w_name = None;
        let mut b_name = None;
        for line in sg.pgn.lines() {
            if let Some(rest) = line.strip_prefix("[White \"") {
                w_name = rest.strip_suffix("\"]");
            } else if let Some(rest) = line.strip_prefix("[Black \"") {
                b_name = rest.strip_suffix("\"]");
            }
            if w_name.is_some() && b_name.is_some() {
                break;
            }
        }
        if w_name.is_some_and(|w| w.eq_ignore_ascii_case(target)) {
            return Some((sg.white_title, sg.white_elo, sg.white_slug));
        }
        if b_name.is_some_and(|b| b.eq_ignore_ascii_case(target)) {
            return Some((sg.black_title, sg.black_elo, sg.black_slug));
        }
    }
    None
}

fn load_showcase_avatar_tex(
    ctx: &egui::Context,
    slug: &str,
    av_sz: f32,
) -> Option<egui::TextureHandle> {
    let target_px = (av_sz * ctx.pixels_per_point()).round().clamp(30.0, 256.0) as u32;
    let avatar_id = egui::Id::new(("sc_avatar", slug, target_px));
    if let Some(cached) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(avatar_id)) {
        return cached;
    }
    let mut found: Option<egui::TextureHandle> = None;
    for ext in ["png", "jpg", "jpeg", "webp"] {
        let path = format!("assets/players/{slug}.{ext}");
        if let Ok(bytes) = std::fs::read(&path) {
            if let Ok(img) = image::load_from_memory(&bytes) {
                let (w, h) = (img.width(), img.height());
                let side = w.min(h);
                let x = (w - side) / 2;
                let y = (h - side) / 4;
                let resized = img.crop_imm(x, y, side, side).resize_exact(
                    target_px,
                    target_px,
                    image::imageops::FilterType::Lanczos3,
                );
                let rgba = resized.to_rgba8();
                let cimg = egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                );
                found = Some(ctx.load_texture(
                    format!("sc_avatar_{slug}_{target_px}"),
                    cimg,
                    egui::TextureOptions::LINEAR,
                ));
                break;
            }
        }
    }
    ctx.data_mut(|d| d.insert_temp(avatar_id, found.clone()));
    found
}

fn draw_player_bar(
    ui: &mut Ui,
    game: &GameRecord,
    pos: &Chess,
    color: Color,
    review: &GameReview,
    ply: usize,
    avatars: &mut AvatarCache,
    atlas: &mut PieceAtlas,
    replay_deduct: Option<(Color, f32)>,
) {
    let mat = compute_captured_material(pos);
    let captured_roles = if color == Color::White {
        &mat.white_captured_black
    } else {
        &mat.black_captured_white
    };
    let captured_color = color.other();
    let adv = if color == Color::White {
        mat.white_advantage
    } else {
        -mat.white_advantage
    };

    ui.horizontal(|ui| {
        let name = game.player(color);
        let sc_meta = showcase_player_meta(&name);
        let try_cc = game.source == rukh::game::GameSource::ChessCom;
        let local_tex = sc_meta.and_then(|(_, _, slug)| load_showcase_avatar_tex(ui.ctx(), slug, 30.0));
        if let Some(tex) = local_tex {
            ui.image((tex.id(), Vec2::splat(30.0)));
        } else if let Some(tex) = avatars.get(&name, try_cc) {
            ui.image((tex.id(), Vec2::splat(30.0)));
        } else {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
            let hash = name.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
            let bg = if color == Color::White {
                Color32::from_rgb(70 + (hash % 80) as u8, 120 + ((hash >> 3) % 70) as u8, 175)
            } else {
                Color32::from_rgb(130 + (hash % 60) as u8, 75 + ((hash >> 3) % 50) as u8, 95)
            };
            ui.painter().circle_filled(r.center(), 14.0, bg);
            let ch = name.chars().next().unwrap_or('?').to_ascii_uppercase().to_string();
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                ch,
                egui::FontId::proportional(14.0),
                Color32::WHITE,
            );
        }

        // Chess.com-style 2-row block: [Title] Name+(Elo) above, mini captured pieces + (+N) directly underneath.
        let max_name_w = (ui.available_width() - 125.0).max(90.0);
        ui.vertical(|ui| {
            ui.set_max_width(max_name_w);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.horizontal(|ui| {
                let pgn_title = game
                    .headers
                    .iter()
                    .find(|(k, _)| {
                        k.eq_ignore_ascii_case(if color == Color::White { "WhiteTitle" } else { "BlackTitle" })
                    })
                    .map(|(_, v)| v.as_str())
                    .unwrap_or("");
                let title = if !pgn_title.is_empty() {
                    pgn_title
                } else {
                    sc_meta.map(|(t, _, _)| t).unwrap_or("")
                };
                if !title.is_empty() {
                    let tf = egui::FontId::new(10.5, egui::FontFamily::Proportional);
                    let galley = ui.painter().layout_no_wrap(title.to_string(), tf, Color32::WHITE);
                    let pill_sz = Vec2::new(galley.size().x + 8.0, galley.size().y + 3.0);
                    let (pr, _) = ui.allocate_exact_size(pill_sz, Sense::hover());
                    ui.painter().rect_filled(pr, CornerRadius::same(RADIUS_SM), Color32::from_rgb(138, 38, 38));
                    ui.painter().galley(
                        Pos2::new(pr.left() + 4.0, pr.center().y - galley.size().y * 0.5),
                        galley,
                        Color32::WHITE,
                    );
                }
                ui.add(egui::Label::new(RichText::new(&name).strong().size(13.5)).truncate());
                if let Some(elo) = game.elo(color) {
                    ui.label(RichText::new(format!("({elo})")).small().color(TEXT_DIM));
                } else if let Some((_, elo, _)) = sc_meta {
                    ui.label(RichText::new(format!("({elo})")).small().color(TEXT_DIM));
                }
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let row_h = 28.0_f32;
                let piece_sz = 26.0_f32;
                let step = 24.0_f32;
                let overlap = 8.0_f32;
                if captured_roles.is_empty() && adv <= 0 {
                    ui.allocate_exact_size(Vec2::new(1.0, row_h), Sense::hover());
                } else {
                    let mut est_w = 0.0_f32;
                    let mut prev_role = None;
                    for &role in captured_roles {
                        est_w += if prev_role == Some(role) { step - overlap } else { step };
                        prev_role = Some(role);
                    }
                    let pad_x = if captured_color == Color::Black && !captured_roles.is_empty() { 4.0 } else { 0.0 };
                    let cap_w = (est_w + 4.0 + pad_x * 2.0).min((max_name_w - 46.0).max(24.0)).max(1.0);
                    let (crect, _) = ui.allocate_exact_size(Vec2::new(cap_w, row_h), Sense::hover());
                    let painter = ui.painter_at(crect);
                    if captured_color == Color::Black && !captured_roles.is_empty() {
                        painter.rect_filled(
                            crect.shrink2(Vec2::new(0.0, 2.0)),
                            CornerRadius::same(RADIUS_SM),
                            Color32::from_rgba_unmultiplied(212, 216, 222, 165),
                        );
                    }
                    let mut x = crect.left() + pad_x;
                    let mut prev = None;
                    for &role in captured_roles {
                        if prev == Some(role) {
                            x -= overlap;
                        }
                        if x + piece_sz > crect.right() + 4.0 {
                            break;
                        }
                        let pr = egui::Rect::from_min_size(Pos2::new(x, crect.center().y - piece_sz * 0.5), Vec2::splat(piece_sz));
                        let piece = shakmaty::Piece { color: captured_color, role };
                        if let Some(tex) = atlas.texture(piece) {
                            painter.image(
                                tex.id(),
                                pr,
                                egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        } else {
                            let glyph = role.upper_char().to_string();
                            painter.text(pr.center(), egui::Align2::CENTER_CENTER, glyph, egui::FontId::proportional(17.0), TEXT_DIM);
                        }
                        x += step;
                        prev = Some(role);
                    }
                    if adv > 0 {
                        ui.add_space(SPACE_SM);
                        ui.label(RichText::new(format!("+{adv}")).strong().size(17.5).color(Color32::from_gray(235)));
                    }
                }
            });
        });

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
                    .corner_radius(CornerRadius::same(RADIUS_SM))
                    .inner_margin(egui::Margin::symmetric(SPACE_SM as i8, SPACE_XS as i8))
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

fn class_ui_label(lang: Lang, c: MoveClass) -> String {
    let key = match c {
        MoveClass::Brilliant => "cls_brilliant",
        MoveClass::Great => "cls_great",
        MoveClass::Best => "cls_best",
        MoveClass::Excellent => "cls_excellent",
        MoveClass::Good => "cls_good",
        MoveClass::Book => "cls_book",
        MoveClass::Forced => "cls_forced",
        MoveClass::Inaccuracy => "cls_inaccuracy",
        MoveClass::Mistake => "cls_mistake",
        MoveClass::Miss => "cls_miss",
        MoveClass::Blunder => "cls_blunder",
    };
    tr(lang, key)
}

fn review_class_group(class: MoveClass) -> &'static [MoveClass] {
    match class {
        MoveClass::Brilliant => &[MoveClass::Brilliant],
        MoveClass::Great => &[MoveClass::Great],
        MoveClass::Best => &[MoveClass::Best],
        MoveClass::Excellent => &[MoveClass::Excellent],
        MoveClass::Good => &[MoveClass::Good],
        MoveClass::Book => &[MoveClass::Book],
        MoveClass::Inaccuracy => &[MoveClass::Inaccuracy],
        MoveClass::Mistake => &[MoveClass::Mistake],
        MoveClass::Miss => &[MoveClass::Miss],
        MoveClass::Blunder => &[MoveClass::Blunder],
        MoveClass::Forced => &[MoveClass::Forced],
    }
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
                out.push_str(ev.class.nag());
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

#[allow(dead_code)]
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

fn engine_est_elo_for_depth(choice: &EngineChoice, depth: u32) -> String {
    let base: f32 = engine_est_elo(choice)
        .trim_end_matches('+')
        .parse()
        .unwrap_or(2800.0);
    let d = depth.clamp(1, 24) as f32;
    let factor = if d >= 18.0 {
        1.0
    } else {
        0.32 + 0.68 * ((d - 1.0) / 17.0).powf(0.62)
    };
    let elo = ((base * factor) / 10.0).round() * 10.0;
    format!("{}", elo.max(400.0) as u32)
}

fn simulate_full_engine_match(
    cfg: &EngineMatchConfig,
    progress: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> GameRecord {
    let mut g = GameRecord::default();
    g.headers = vec![
        ("Event".into(), "Engine vs Engine (Simulated)".into()),
        ("White".into(), cfg.white.label()),
        ("Black".into(), cfg.black.label()),
        ("WhiteElo".into(), engine_est_elo_for_depth(&cfg.white, cfg.white_depth)),
        ("BlackElo".into(), engine_est_elo_for_depth(&cfg.black, cfg.black_depth)),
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
            progress.store(ply + 1, std::sync::atomic::Ordering::Relaxed);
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

fn is_remote_url(s: &str) -> bool {
    let low = s.trim().to_ascii_lowercase();
    low.starts_with("http://")
        || low.starts_with("https://")
        || low.contains("lichess.org/")
        || low.contains("chess.com/")
}

fn setup_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let playful_candidates = [
        "assets/fonts/playful.ttf",
        r"C:\Windows\Fonts\comicbd.ttf",
        r"C:\Windows\Fonts\segoeprb.ttf",
        r"C:\Windows\Fonts\trebucbd.ttf",
    ];
    let mut loaded_playful = false;
    for candidate in playful_candidates {
        if let Ok(bytes) = std::fs::read(candidate) {
            fonts.font_data.insert(
                "PlayfulBold".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            loaded_playful = true;
            break;
        }
    }
    fonts.font_data.insert(
        "SpaceGrotesk".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/app_font.ttf"))),
    );
    // Load bundled Arabic font first, then Windows system fallbacks with Presentation Forms-B coverage.
    let arabic_font_candidates = [
        "assets/fonts/arabic.ttf",
        r"C:\Windows\Fonts\tahoma.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ];
    let mut has_ar_font = false;
    for candidate in arabic_font_candidates {
        if let Ok(bytes) = std::fs::read(candidate) {
            fonts.font_data.insert(
                "ArabicFallback".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            has_ar_font = true;
            break;
        }
    }
    if let Some(vec) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        vec.insert(0, "SpaceGrotesk".to_owned());
        if loaded_playful {
            vec.insert(0, "PlayfulBold".to_owned());
        }
        if has_ar_font {
            vec.push("ArabicFallback".to_owned());
        }
    }
    if has_ar_font {
        if let Some(vec) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            vec.push("ArabicFallback".to_owned());
        }
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.panel_fill = SURFACE_BG;
    style.visuals.window_fill = PANEL_BG;
    style.visuals.window_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    style.visuals.window_corner_radius = CornerRadius::same(RADIUS_MD);
    style.visuals.menu_corner_radius = CornerRadius::same(RADIUS_SM);
    style.visuals.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    style.visuals.hyperlink_color = ACCENT;
    style.visuals.error_fg_color = COLOR_DANGER;
    style.visuals.extreme_bg_color = SIDEBAR_BG;
    style.visuals.faint_bg_color = PANEL_BG_DARK;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(56, 58, 52);
    style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(44, 42, 38);
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_SM);
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(68, 70, 62);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_SM);
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    style.visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_SM);
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, ACCENT);
    style.visuals.widgets.open.corner_radius = CornerRadius::same(RADIUS_SM);

    // 8pt/4pt spacing rhythm across all desktop controls.
    style.spacing.item_spacing = Vec2::new(SPACE_SM, SPACE_SM);
    style.spacing.button_padding = Vec2::new(SPACE_MD, SPACE_XS);
    style.spacing.window_margin = egui::Margin::same(SPACE_LG as i8);
    style.spacing.interact_size = Vec2::new(40.0, BTN_MD);
    style.spacing.slider_width = 160.0;
    style.spacing.slider_rail_height = SPACE_XS;
    style.spacing.scroll.bar_width = SPACE_SM;

    // Cohesive desktop typography scale.
    use egui::{FontFamily, FontId, TextStyle};
    style.text_styles.insert(TextStyle::Heading, FontId::new(FONT_TITLE, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Body, FontId::new(FONT_BODY, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Button, FontId::new(FONT_BODY, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Small, FontId::new(FONT_SMALL, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Monospace, FontId::new(FONT_SMALL, FontFamily::Monospace));
    let _ = FONT_SECTION;

    ctx.set_style(style);
}

fn reviewed_result_badge(
    white: &str,
    black: &str,
    result: &str,
    import_user: &str,
    starred_users: &[(bool, String)],
) -> (String, Color32) {
    let r = result.trim();
    if r == "1/2-1/2" || r == "½-½" {
        return ("Draw".to_string(), Color32::from_rgb(175, 178, 184));
    }
    let w_low = white.trim().to_ascii_lowercase();
    let b_low = black.trim().to_ascii_lowercase();
    let search_low = import_user.trim().to_ascii_lowercase();
    let is_white_target = if !search_low.is_empty() && w_low == search_low {
        Some(true)
    } else if !search_low.is_empty() && b_low == search_low {
        Some(false)
    } else if starred_users.iter().any(|(_, u)| u.trim().to_ascii_lowercase() == w_low) {
        Some(true)
    } else if starred_users.iter().any(|(_, u)| u.trim().to_ascii_lowercase() == b_low) {
        Some(false)
    } else {
        None
    };
    match (r, is_white_target) {
        ("1-0", Some(true)) | ("0-1", Some(false)) => ("Win".to_string(), ACCENT),
        ("0-1", Some(true)) | ("1-0", Some(false)) => ("Loss".to_string(), Color32::from_rgb(220, 82, 74)),
        ("1-0", None) => ("White Win".to_string(), ACCENT),
        ("0-1", None) => ("Black Win".to_string(), ACCENT),
        _ => (r.to_string(), TEXT_DIM),
    }
}

