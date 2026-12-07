//! CLI tool for quick engine benchmarking and PGN game review from the terminal.

use rukh::engine::jobs::{terminal_line, ReviewEvent, ReviewRunner, ReviewTask};
use rukh::engine::lite::LiteEngine;
use rukh::engine::{EngineChoice, Limits};
use rukh::game::{GameRecord, GameSource};
use rukh::hardware::HardwareProfile;
use rukh::openings::OpeningBook;
use rukh::pgn::parse_pgn;
use rukh::review::GameReview;
use shakmaty::{Chess, Color};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("help");
    let hw = HardwareProfile::detect();

    match cmd {
        "bench" => {
            let depth: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(8);
            let mut eng = LiteEngine::new(32);
            let pos = Chess::default();
            let stop = AtomicBool::new(false);
            let t0 = Instant::now();
            let lines = eng.search(&pos, &[], &Limits::depth(depth), 1, &stop, &mut |_| {});
            let dt = t0.elapsed().as_secs_f64();
            let nodes = eng.nodes();
            let nps = (nodes as f64 / dt.max(0.0001)) as u64;
            println!("Hardware: {}", hw.summary());
            println!("Depth {depth}: {nodes} nodes in {dt:.3}s ({nps} nps)");
            if let Some(l) = lines.first() {
                println!("Eval: {}", l.score.display());
            }
        }
        "review" => {
            let Some(path) = args.get(2) else {
                eprintln!("Usage: rukh_cli review <file.pgn> [depth]");
                std::process::exit(1);
            };
            let depth: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10);
            let text = std::fs::read_to_string(path).expect("cannot read PGN file");
            let parsed = parse_pgn(&text);
            let first = parsed.first().expect("no game in PGN");
            let game = GameRecord::from_pgn(first, GameSource::Pgn).expect("invalid game");
            let book = OpeningBook::load_local(&PathBuf::from("assets/openings"));

            let mut tasks = Vec::with_capacity(game.len() + 1);
            for i in 0..=game.len() {
                tasks.push(ReviewTask {
                    index: i,
                    pos: game.positions[i].clone(),
                    history: game.history_before(i),
                });
            }
            let runner = ReviewRunner::start(
                EngineChoice::Lite,
                hw.default_workers(),
                16,
                tasks,
                Limits::depth(depth).with_movetime(1500),
                2,
            );
            let mut rev = GameReview::empty(game.len());
            while let Ok(ev) = runner.rx.recv() {
                match ev {
                    ReviewEvent::Result { index, lines } => {
                        rev.positions[index] = Some(lines);
                    }
                    ReviewEvent::Error(e) => eprintln!("Error: {e}"),
                    ReviewEvent::Finished => break,
                }
            }
            let _ = terminal_line(&Chess::default());
            rev.recompute(&game, &book);
            println!(
                "{} vs {} ({})",
                game.player(Color::White),
                game.player(Color::Black),
                game.result()
            );
            if let Some(op) = &rev.opening_name {
                println!("Opening: {} {op}", rev.opening_eco.as_deref().unwrap_or(""));
            }
            println!(
                "White accuracy: {:.1}% (blunders: {}, mistakes: {}, brilliant: {}, great: {})",
                rev.white.accuracy, rev.white.blunder, rev.white.mistake, rev.white.brilliant, rev.white.great
            );
            println!(
                "Black accuracy: {:.1}% (blunders: {}, mistakes: {}, brilliant: {}, great: {})",
                rev.black.accuracy, rev.black.blunder, rev.black.mistake, rev.black.brilliant, rev.black.great
            );
        }
        _ => {
            println!("rukh_cli bench [depth]");
            println!("rukh_cli review <file.pgn> [depth]");
        }
    }
}
