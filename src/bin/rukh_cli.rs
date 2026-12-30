//! CLI tool for quick engine benchmarking and PGN game review from the terminal.

use rukh::engine::jobs::{terminal_line, ReviewEvent, ReviewRunner, ReviewTask};
use rukh::engine::lite::LiteEngine;
use rukh::engine::{EngineChoice, Limits};
use rukh::game::{GameRecord, GameSource};
use rukh::hardware::HardwareProfile;
use rukh::openings::OpeningBook;
use rukh::pgn::parse_pgn;
use rukh::review::{ClassificationConfig, GameReview, MoveClass};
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
                eprintln!("Usage: rukh_cli review <file.pgn> [depth] [--lite]");
                std::process::exit(1);
            };
            let use_lite = args.iter().skip(3).any(|a| a == "--lite");
            let sf_path = PathBuf::from("engines/stockfish.exe");
            let use_sf = !use_lite && sf_path.exists();
            let depth: u32 = args
                .iter()
                .skip(3)
                .find(|a| a.as_str() != "--lite")
                .and_then(|s| s.parse().ok())
                .unwrap_or(if use_sf { 15 } else { 10 });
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
            let (choice, workers, limits) = if use_sf {
                (
                    EngineChoice::Uci(sf_path),
                    hw.default_workers().min(4),
                    Limits::depth(depth).with_movetime(900),
                )
            } else {
                (
                    EngineChoice::Lite,
                    hw.default_workers(),
                    Limits::depth(depth).with_movetime(1500),
                )
            };
            let choice_label = choice.label();
            let runner = ReviewRunner::start(choice, workers, 16, tasks, limits, 2);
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
            rev.recompute_with_config(&game, &book, &ClassificationConfig::default());
            println!("Engine: {choice_label} (depth {depth})");
            println!(
                "{} vs {} ({})",
                game.player(Color::White),
                game.player(Color::Black),
                game.result()
            );
            if let Some(op) = &rev.opening_name {
                println!("Opening: {} {op}", rev.opening_eco.as_deref().unwrap_or(""));
            }
            for (side_name, st) in [("White", &rev.white), ("Black", &rev.black)] {
                println!(
                    "{side_name}: accuracy {:.1}% | est_rating {} | acpl {:.1} | book {} | forced {} | brilliant {} | great {} | best {} | excellent {} | good {} | inaccuracy {} | mistake {} | miss {} | blunder {}",
                    st.accuracy,
                    st.est_rating,
                    st.acpl,
                    st.book,
                    st.forced,
                    st.brilliant,
                    st.great,
                    st.best,
                    st.excellent,
                    st.good,
                    st.inaccuracy,
                    st.mistake,
                    st.miss,
                    st.blunder,
                );
            }
            println!("Opening (first 6 plies):");
            for i in 0..game.len().min(6) {
                let move_no = i / 2 + 1;
                let sep = if i % 2 == 0 { "." } else { "..." };
                if let Some(ev) = rev.moves.get(i).and_then(|o| o.as_ref()) {
                    println!(
                        "  {move_no}{sep} {} [{}] loss={:.1}% best={} | {}",
                        game.sans[i],
                        ev.class.label(),
                        ev.win_loss,
                        ev.best_san,
                        ev.reason
                    );
                } else {
                    println!("  {move_no}{sep} {} [n/a]", game.sans[i]);
                }
            }
            println!("Notable moves (Blunder/Mistake/Miss/Brilliant):");
            for (i, ev_opt) in rev.moves.iter().enumerate() {
                let Some(ev) = ev_opt.as_ref() else { continue };
                if matches!(
                    ev.class,
                    MoveClass::Blunder | MoveClass::Mistake | MoveClass::Miss | MoveClass::Brilliant
                ) {
                    let move_no = i / 2 + 1;
                    let sep = if i % 2 == 0 { "." } else { "..." };
                    println!(
                        "  {move_no}{sep} {} [{}] loss={:.1}% best={} | {}",
                        game.sans[i],
                        ev.class.label(),
                        ev.win_loss,
                        ev.best_san,
                        ev.reason
                    );
                }
            }
        }
        _ => {
            println!("rukh_cli bench [depth]");
            println!("rukh_cli review <file.pgn> [depth] [--lite]");
        }
    }
}
