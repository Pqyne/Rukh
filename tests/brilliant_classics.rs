use rukh::engine::see::detect_sacrifice;
use rukh::showcase::SHOWCASE_GAMES;
use rukh::game::{GameRecord, GameSource};
use rukh::pgn::parse_pgn;
use shakmaty::san::San;
use shakmaty::Position;

#[test]
fn inspect_all_showcase_sacrifices_with_detect_sacrifice() {
    let mut missed = Vec::new();
    for sg in SHOWCASE_GAMES {
        let pgn = parse_pgn(sg.pgn).into_iter().next().expect("valid pgn");
        let game = GameRecord::from_pgn(&pgn, GameSource::Pgn).expect("valid game");

        let mut plies = vec![sg.brilliant_ply];
        plies.extend_from_slice(sg.extra_brilliant_plies);
        plies.sort_unstable();
        plies.dedup();

        for ply in plies {
            let pos_before = &game.positions[ply];
            let pos_after = &game.positions[ply + 1];
            let played = &game.moves[ply];
            let san = San::from_move(pos_before, played).to_string();
            let pv_end = (ply + 5).min(game.moves.len());
            let pv: Vec<_> = game.moves[ply + 1..pv_end].to_vec();

            let sac_with_pv = detect_sacrifice(pos_before, pos_after, played, &pv);
            let sac_no_pv = detect_sacrifice(pos_before, pos_after, played, &[]);
            let see = rukh::engine::see::see_square(pos_after.board(), played.to());
            let cap = played.capture().map(|r| format!("{r:?}")).unwrap_or_else(|| "-".into());
            println!(
                "{:<36} ply {:>2} {:<8} cap={:<6} see={:>5} | with_pv={:?} | no_pv={:?}",
                sg.title, ply, san, cap, see,
                sac_with_pv.as_ref().map(|s| (&s.role, s.value_lost)),
                sac_no_pv.as_ref().map(|s| (&s.role, s.value_lost)),
            );
            // Non-capturable tactical moves (pinned recapturer or defended piece) are not
            // static material sacrifices; verify all true sacrifices are detected.
            let is_non_capturable_tactic =
                (sg.title.contains("Steinitz") && ply == 48) // 25. Rxh7+ (defended by Rg7)
                    || (sg.title.contains("Evergreen") && ply == 38) // 20. Rxe7+ (net +120 via Bxe7; real sac is 21. Qxd7+ at ply 40)
                    || (sg.title.contains("Capablanca") && ply == 68); // 35. Kg3! (king march sacrificing c3/f4 pawns)
            let is_declined_offer =
                sg.title.contains("Adams") && matches!(ply, 34 | 36 | 38 | 42) && sac_no_pv.is_some();
            if !is_non_capturable_tactic && !is_declined_offer && sac_with_pv.is_none() {
                missed.push(format!("{} ply {} ({}) [no_pv={:?}]", sg.title, ply, san, sac_no_pv));
            }
        }
    }
    assert!(
        missed.is_empty(),
        "Classic sacrifices missed by detect_sacrifice:\n  {}",
        missed.join("\n  ")
    );
}
