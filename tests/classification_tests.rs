use rukh::engine::see::{detect_sacrifice, see_square};
use rukh::engine::{PvLine, Score};
use rukh::game::{GameRecord, GameSource};
use rukh::openings::OpeningBook;
use rukh::pgn::parse_pgn;
use rukh::review::{GameReview, MoveClass};
use shakmaty::fen::Fen;
use shakmaty::san::San;
use shakmaty::{CastlingMode, Chess, Position, Role, Square};
use std::path::PathBuf;

#[test]
fn detects_greek_gift_bishop_sacrifice() {
    // Classic Greek Gift position: White can play Bxh7+!
    let fen = "r1bq1rk1/pppn1ppp/4pn2/3p4/1b1P4/2NBPN2/PP3PPP/R1BQK2R w KQ - 2 7";
    let pos_before: Chess = Fen::from_ascii(fen.as_bytes())
        .unwrap()
        .into_position(CastlingMode::Standard)
        .unwrap();
    let mv = San::from_ascii(b"Bxh7+").unwrap().to_move(&pos_before).unwrap();
    let mut pos_after = pos_before.clone();
    pos_after.play_unchecked(&mv);

    let see = see_square(pos_after.board(), Square::H7);
    assert!(see <= -150, "Expected Bxh7+ to lose material on h7 via SEE, got {see}");

    let sac = detect_sacrifice(&pos_before, &pos_after, &mv, &[]);
    assert!(sac.is_some(), "Expected Greek Gift Bxh7+ to be detected as a sacrifice");
    assert_eq!(sac.unwrap().role, Role::Bishop);
}

#[test]
fn classifies_brilliant_great_book_and_blunder() {
    let pgn = r#"[Event "Test"]
1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 *"#;
    let parsed = parse_pgn(pgn);
    let game = GameRecord::from_pgn(&parsed[0], GameSource::Pgn).unwrap();
    let book = OpeningBook::load_local(&PathBuf::from("assets/openings"));
    let mut rev = GameReview::empty(game.len());

    // Populate mock MultiPV lines for each ply.
    for i in 0..=game.len() {
        let best_mv = game.moves.get(i).cloned();
        rev.positions[i] = Some(vec![PvLine {
            score: Score::Cp(20),
            depth: 12,
            pv: best_mv.into_iter().collect(),
        }]);
    }
    rev.recompute(&game, &book);
    assert_eq!(rev.moves[0].as_ref().unwrap().class, MoveClass::Book);
    assert_eq!(rev.moves[4].as_ref().unwrap().class, MoveClass::Book);

    // Test Greek Gift Brilliant classification via GameReview.
    let fen = "r1bq1rk1/pppn1ppp/4pn2/3p4/1b1P4/2NBPN2/PP3PPP/R1BQK2R w KQ - 2 7";
    let mut gg = GameRecord::from_fen(fen).unwrap();
    let bxh7 = San::from_ascii(b"Bxh7+").unwrap().to_move(&gg.positions[0]).unwrap();
    let kxh7 = San::from_ascii(b"Kxh7").unwrap().to_move(&{
        let mut p = gg.positions[0].clone();
        p.play_unchecked(&bxh7);
        p
    }).unwrap();
    gg.push_move(bxh7.clone());
    gg.push_move(kxh7);

    let mut gg_rev = GameReview::empty(gg.len());
    // Before Bxh7+: best is Bxh7+ (+1.20), second best is (+0.30) -> sharpness > 8%
    let alt_mv = San::from_ascii(b"O-O").unwrap().to_move(&gg.positions[0]).unwrap();
    gg_rev.positions[0] = Some(vec![
        PvLine { score: Score::Cp(120), depth: 14, pv: vec![bxh7] },
        PvLine { score: Score::Cp(30), depth: 14, pv: vec![alt_mv] },
    ]);
    // After Bxh7+: Black's turn, score is -120 cp for Black (so +120 cp for White)
    gg_rev.positions[1] = Some(vec![PvLine {
        score: Score::Cp(-120),
        depth: 14,
        pv: vec![],
    }]);
    gg_rev.positions[2] = Some(vec![PvLine {
        score: Score::Cp(120),
        depth: 14,
        pv: vec![],
    }]);
    gg_rev.recompute(&gg, &book);
    let m0 = gg_rev.moves[0].as_ref().unwrap();
    assert_eq!(m0.class, MoveClass::Brilliant, "Expected Bxh7+ to be Brilliant, got {:?}", m0.class);
    assert!(m0.reason.contains("Bishop sacrifice"), "Unexpected reason: {}", m0.reason);
}

#[test]
fn knight_takes_defended_rook_is_not_a_sacrifice() {
    // White knight on f3 takes a defended Black rook on e5 (Black pawn on d6 defends e5).
    // Net exchange: +500 (Rook) - 320 (Knight) = +180 -> winning the exchange, NOT a sacrifice.
    let fen = "4k3/8/3p4/4r3/8/5N2/8/4K3 w - - 0 1";
    let pos_before: Chess = Fen::from_ascii(fen.as_bytes())
        .unwrap()
        .into_position(CastlingMode::Standard)
        .unwrap();
    let mv = San::from_ascii(b"Nxe5").unwrap().to_move(&pos_before).unwrap();
    let mut pos_after = pos_before.clone();
    pos_after.play_unchecked(&mv);

    let sac = detect_sacrifice(&pos_before, &pos_after, &mv, &[]);
    assert!(sac.is_none(), "Taking a rook with a knight should NOT be classified as a sacrifice");
}

#[test]
fn theory_book_prefix_bad_opening_exit_and_early_fools_mate_blunder() {
    let book = OpeningBook::load_local(&PathBuf::from("assets/openings"));

    // 1. Continuous sound opening prefix stays Book.
    let sound_pgn = "[Event \"Book\"]\n1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 *";
    let sound_game = GameRecord::from_pgn(&parse_pgn(sound_pgn)[0], GameSource::Pgn).unwrap();
    let mut sound_rev = GameReview::empty(sound_game.len());
    for i in 0..=sound_game.len() {
        let best_mv = sound_game.moves.get(i).cloned();
        sound_rev.positions[i] = Some(vec![PvLine {
            score: Score::Cp(20),
            depth: 12,
            pv: best_mv.into_iter().collect(),
        }]);
    }
    sound_rev.recompute(&sound_game, &book);
    for ply in 0..sound_game.len() {
        assert_eq!(
            sound_rev.moves[ply].as_ref().unwrap().class,
            MoveClass::Book,
            "Expected continuous theory move at ply {ply} to be Book"
        );
    }

    // 2. Bad early move (1. e4 e5 2. Qh5 dropping > book_max_loss) is NOT Book.
    let wayward_pgn = "[Event \"Wayward\"]\n1. e4 e5 2. Qh5 Nc6 *";
    let wayward_game = GameRecord::from_pgn(&parse_pgn(wayward_pgn)[0], GameSource::Pgn).unwrap();
    let nf3 = San::from_ascii(b"Nf3")
        .unwrap()
        .to_move(&wayward_game.positions[2])
        .unwrap();
    let mut wayward_rev = GameReview::empty(wayward_game.len());
    wayward_rev.positions[0] = Some(vec![PvLine {
        score: Score::Cp(25),
        depth: 12,
        pv: vec![wayward_game.moves[0].clone()],
    }]);
    wayward_rev.positions[1] = Some(vec![PvLine {
        score: Score::Cp(-25),
        depth: 12,
        pv: vec![wayward_game.moves[1].clone()],
    }]);
    wayward_rev.positions[2] = Some(vec![PvLine {
        score: Score::Cp(30),
        depth: 12,
        pv: vec![nf3],
    }]);
    // After 2. Qh5, Black is better (+100 cp -> White win_after ≈ 40.9%, loss ≈ 11.9% > book_max_loss 6.5%)
    wayward_rev.positions[3] = Some(vec![PvLine {
        score: Score::Cp(100),
        depth: 12,
        pv: vec![wayward_game.moves[3].clone()],
    }]);
    wayward_rev.positions[4] = Some(vec![PvLine {
        score: Score::Cp(-100),
        depth: 12,
        pv: vec![],
    }]);
    wayward_rev.recompute(&wayward_game, &book);
    assert_eq!(wayward_rev.moves[0].as_ref().unwrap().class, MoveClass::Book);
    assert_eq!(wayward_rev.moves[1].as_ref().unwrap().class, MoveClass::Book);
    let qh5 = wayward_rev.moves[2].as_ref().unwrap();
    assert_ne!(
        qh5.class,
        MoveClass::Book,
        "2. Qh5 losing > book_max_loss must NOT be classified as Book"
    );

    // 3. Fool's Mate (1. f3 e5 2. g4?? Qh4#): 2. g4?? allows forced mate at ply 2 (< 4) -> Blunder, NOT Book!
    let fools_pgn = "[Event \"FoolsMate\"]\n1. f3 e5 2. g4 Qh4# 0-1";
    let fools_game = GameRecord::from_pgn(&parse_pgn(fools_pgn)[0], GameSource::Pgn).unwrap();
    let d4 = San::from_ascii(b"d4")
        .unwrap()
        .to_move(&fools_game.positions[2])
        .unwrap();
    let alt_nf6 = San::from_ascii(b"Nf6")
        .unwrap()
        .to_move(&fools_game.positions[3])
        .unwrap();
    let mut fools_rev = GameReview::empty(fools_game.len());
    fools_rev.positions[0] = Some(vec![PvLine {
        score: Score::Cp(20),
        depth: 12,
        pv: vec![],
    }]);
    fools_rev.positions[1] = Some(vec![PvLine {
        score: Score::Cp(50),
        depth: 12,
        pv: vec![fools_game.moves[1].clone()],
    }]);
    fools_rev.positions[2] = Some(vec![PvLine {
        score: Score::Cp(-50),
        depth: 12,
        pv: vec![d4],
    }]);
    fools_rev.positions[3] = Some(vec![
        PvLine {
            score: Score::Mate(1),
            depth: 12,
            pv: vec![fools_game.moves[3].clone()],
        },
        PvLine {
            score: Score::Cp(40),
            depth: 12,
            pv: vec![alt_nf6],
        },
    ]);
    fools_rev.positions[4] = Some(vec![PvLine {
        score: Score::Mate(0),
        depth: 0,
        pv: vec![],
    }]);
    fools_rev.recompute(&fools_game, &book);

    let g4 = fools_rev.moves[2].as_ref().unwrap();
    assert_eq!(
        g4.class,
        MoveClass::Blunder,
        "2. g4?? allowing Qh4# must be Blunder even at ply < 4 (got {:?}: {})",
        g4.class,
        g4.reason
    );
    let qh4 = fools_rev.moves[3].as_ref().unwrap();
    assert_ne!(qh4.class, MoveClass::Book);
    assert!(!qh4.class.is_bad(), "2... Qh4# checkmate must not be bad, got {:?}", qh4.class);
}

#[test]
fn positional_blunder_without_sacrifice_and_crushing_position_guard() {
    use rukh::review::ClassificationConfig;

    let book = OpeningBook::default();

    // 1. Positional blunder dropping >= 20% win chance WITHOUT any piece sacrifice -> Blunder.
    let quiet_fen = "r1bq1rk1/ppp2ppp/2np1n2/2b1p3/2B1P3/2NP1N2/PPP2PPP/R1BQ1RK1 w - - 0 7";
    let mut game = GameRecord::from_fen(quiet_fen).unwrap();
    let best_bg5 = San::from_ascii(b"Bg5").unwrap().to_move(&game.positions[0]).unwrap();
    let quiet_kh1 = San::from_ascii(b"Kh1").unwrap().to_move(&game.positions[0]).unwrap();
    game.push_move(quiet_kh1.clone());

    assert!(
        detect_sacrifice(&game.positions[0], &game.positions[1], &quiet_kh1, &[]).is_none(),
        "Quiet Kh1 must not be a sacrifice"
    );

    let mut rev = GameReview::empty(game.len());
    // Before Kh1: +100 cp (win_before ≈ 59.1%); After Kh1: Black +200 cp (win_after ≈ 32.4%, loss ≈ 26.7% >= 20%)
    rev.positions[0] = Some(vec![PvLine {
        score: Score::Cp(100),
        depth: 14,
        pv: vec![best_bg5],
    }]);
    rev.positions[1] = Some(vec![PvLine {
        score: Score::Cp(200),
        depth: 14,
        pv: vec![],
    }]);
    rev.recompute(&game, &book);

    let m0 = rev.moves[0].as_ref().unwrap();
    assert_eq!(
        m0.class,
        MoveClass::Blunder,
        "Positional collapse dropping >= blunder_min_loss must be Blunder even without hanging a piece, got {:?} ({})",
        m0.class,
        m0.reason
    );

    // 2. Still-crushing move (win_after >= 88%, no mate allowed) is NEVER Blunder (even under strict config).
    let crushing_fen = "4k3/8/8/8/8/8/3Q4/4K3 w - - 0 1";
    let mut crush_game = GameRecord::from_fen(crushing_fen).unwrap();
    let best_qd6 = San::from_ascii(b"Qd6").unwrap().to_move(&crush_game.positions[0]).unwrap();
    let played_kd1 = San::from_ascii(b"Kd1").unwrap().to_move(&crush_game.positions[0]).unwrap();
    crush_game.push_move(played_kd1);

    let mut crush_rev = GameReview::empty(crush_game.len());
    // Before: +1000 cp (win_before ≈ 97.5%); After: Black -560 cp (White +560 cp -> win_after ≈ 88.7% >= 88%)
    crush_rev.positions[0] = Some(vec![PvLine {
        score: Score::Cp(1000),
        depth: 14,
        pv: vec![best_qd6.clone()],
    }]);
    crush_rev.positions[1] = Some(vec![PvLine {
        score: Score::Cp(-560),
        depth: 14,
        pv: vec![],
    }]);
    crush_rev.recompute(&crush_game, &book);
    let cm = crush_rev.moves[0].as_ref().unwrap();
    assert_ne!(cm.class, MoveClass::Blunder, "Crushing move (win_after >= 88%) must NEVER be Blunder");
    assert_eq!(cm.class, MoveClass::Inaccuracy);

    // Also verify crushing guard holds under strict config & when missing a forced mate while still >= 88%.
    crush_rev.recompute_with_config(&crush_game, &book, &ClassificationConfig::strict());
    assert_ne!(
        crush_rev.moves[0].as_ref().unwrap().class,
        MoveClass::Blunder,
        "Crushing guard must prevent Blunder even under strict config"
    );

    crush_rev.positions[0] = Some(vec![PvLine {
        score: Score::Mate(4),
        depth: 14,
        pv: vec![best_qd6],
    }]);
    crush_rev.positions[1] = Some(vec![PvLine {
        score: Score::Cp(-600),
        depth: 14,
        pv: vec![],
    }]);
    crush_rev.recompute(&crush_game, &book);
    let cm_mate = crush_rev.moves[0].as_ref().unwrap();
    assert_ne!(cm_mate.class, MoveClass::Blunder);
    assert_eq!(cm_mate.class, MoveClass::Mistake);
}

#[test]
fn real_queen_and_exchange_sacrifices_are_brilliant_while_equal_trade_is_not() {
    let book = OpeningBook::default();

    // 1. Opera Game Queen Sacrifice: 16. Qb8+! Nxb8 17. Rd8#
    let opera_fen = "4kb1r/p2n1ppp/4q3/4p1B1/4P3/1Q6/PPP2PPP/2KR4 w k - 1 16";
    let mut opera = GameRecord::from_fen(opera_fen).unwrap();
    let qb8 = San::from_ascii(b"Qb8+").unwrap().to_move(&opera.positions[0]).unwrap();
    let alt_qxe6 = San::from_ascii(b"Qxe6+").unwrap().to_move(&opera.positions[0]).unwrap();
    opera.push_move(qb8.clone());
    let nxb8 = San::from_ascii(b"Nxb8").unwrap().to_move(&opera.positions[1]).unwrap();
    opera.push_move(nxb8.clone());
    let rd8 = San::from_ascii(b"Rd8#").unwrap().to_move(&opera.positions[2]).unwrap();
    opera.push_move(rd8.clone());

    let mut opera_rev = GameReview::empty(opera.len());
    opera_rev.positions[0] = Some(vec![
        PvLine {
            score: Score::Mate(2),
            depth: 16,
            pv: vec![qb8, nxb8.clone(), rd8.clone()],
        },
        PvLine {
            score: Score::Cp(150),
            depth: 16,
            pv: vec![alt_qxe6],
        },
    ]);
    opera_rev.positions[1] = Some(vec![PvLine {
        score: Score::Mate(-1),
        depth: 16,
        pv: vec![nxb8, rd8.clone()],
    }]);
    opera_rev.positions[2] = Some(vec![PvLine {
        score: Score::Mate(1),
        depth: 16,
        pv: vec![rd8],
    }]);
    opera_rev.positions[3] = Some(vec![PvLine {
        score: Score::Mate(0),
        depth: 0,
        pv: vec![],
    }]);
    opera_rev.recompute(&opera, &book);

    let m_qb8 = opera_rev.moves[0].as_ref().unwrap();
    assert_eq!(
        m_qb8.class,
        MoveClass::Brilliant,
        "Opera Game Qb8+ must classify as Brilliant, got {:?} ({})",
        m_qb8.class,
        m_qb8.reason
    );
    assert!(
        m_qb8.reason.contains("Queen sacrifice"),
        "Unexpected Qb8+ reason: {}",
        m_qb8.reason
    );

    // 2. Exchange sacrifice: Rxc3! (Rook takes Knight defended by pawn on b4)
    let ex_fen = "6k1/5ppp/8/8/1p6/2n5/5PPP/2R3K1 w - - 0 1";
    let mut ex_game = GameRecord::from_fen(ex_fen).unwrap();
    let rxc3 = San::from_ascii(b"Rxc3").unwrap().to_move(&ex_game.positions[0]).unwrap();
    let alt_kf1 = San::from_ascii(b"Kf1").unwrap().to_move(&ex_game.positions[0]).unwrap();
    ex_game.push_move(rxc3.clone());
    let bxc3 = San::from_ascii(b"bxc3").unwrap().to_move(&ex_game.positions[1]).unwrap();
    ex_game.push_move(bxc3.clone());

    let mut ex_rev = GameReview::empty(ex_game.len());
    ex_rev.positions[0] = Some(vec![
        PvLine {
            score: Score::Cp(200),
            depth: 16,
            pv: vec![rxc3],
        },
        PvLine {
            score: Score::Cp(40),
            depth: 16,
            pv: vec![alt_kf1.clone()],
        },
    ]);
    ex_rev.positions[1] = Some(vec![PvLine {
        score: Score::Cp(-200),
        depth: 16,
        pv: vec![bxc3, alt_kf1],
    }]);
    ex_rev.positions[2] = Some(vec![PvLine {
        score: Score::Cp(200),
        depth: 16,
        pv: vec![],
    }]);
    ex_rev.recompute(&ex_game, &book);

    let m_rxc3 = ex_rev.moves[0].as_ref().unwrap();
    assert_eq!(
        m_rxc3.class,
        MoveClass::Brilliant,
        "Exchange sacrifice Rxc3 must classify as Brilliant, got {:?} ({})",
        m_rxc3.class,
        m_rxc3.reason
    );
    assert!(
        m_rxc3.reason.contains("Rook sacrifice"),
        "Unexpected Rxc3 reason: {}",
        m_rxc3.reason
    );

    // 3. Ordinary equal trade Nxd5 Nxd5 exd5 must NOT be Brilliant even with high sharpness.
    let trade_fen = "4k3/8/5n2/3n4/4P3/2N5/8/4K3 w - - 0 1";
    let mut trade = GameRecord::from_fen(trade_fen).unwrap();
    let w_nxd5 = San::from_ascii(b"Nxd5").unwrap().to_move(&trade.positions[0]).unwrap();
    let alt_kd2 = San::from_ascii(b"Kd2").unwrap().to_move(&trade.positions[0]).unwrap();
    trade.push_move(w_nxd5.clone());
    let b_nxd5 = San::from_ascii(b"Nxd5").unwrap().to_move(&trade.positions[1]).unwrap();
    trade.push_move(b_nxd5.clone());
    let w_exd5 = San::from_ascii(b"exd5").unwrap().to_move(&trade.positions[2]).unwrap();
    trade.push_move(w_exd5.clone());

    let mut trade_rev = GameReview::empty(trade.len());
    trade_rev.positions[0] = Some(vec![
        PvLine {
            score: Score::Cp(180),
            depth: 16,
            pv: vec![w_nxd5, b_nxd5.clone(), w_exd5.clone()],
        },
        PvLine {
            score: Score::Cp(-20),
            depth: 16,
            pv: vec![alt_kd2],
        },
    ]);
    trade_rev.positions[1] = Some(vec![PvLine {
        score: Score::Cp(-180),
        depth: 16,
        pv: vec![b_nxd5, w_exd5.clone()],
    }]);
    trade_rev.positions[2] = Some(vec![PvLine {
        score: Score::Cp(180),
        depth: 16,
        pv: vec![w_exd5],
    }]);
    trade_rev.positions[3] = Some(vec![PvLine {
        score: Score::Cp(-180),
        depth: 16,
        pv: vec![],
    }]);
    trade_rev.recompute(&trade, &book);

    let m_nxd5 = trade_rev.moves[0].as_ref().unwrap();
    assert_ne!(
        m_nxd5.class,
        MoveClass::Brilliant,
        "Ordinary equal trade Nxd5 Nxd5 exd5 must NOT classify as Brilliant"
    );
}

#[test]
fn delivering_checkmate_even_alternate_mate_in_one_is_never_missed_mate() {
    use rukh::training::{extract_puzzles_from_review, PuzzleCategory};

    let book = OpeningBook::default();
    // Both Qg7# and Qg8# deliver immediate checkmate (Score::Mate(0)).
    let fen = "7k/5Q1p/7K/8/8/8/8/6R1 w - - 0 1";
    let mut game = GameRecord::from_fen(fen).unwrap();
    let pv_qg7 = San::from_ascii(b"Qg7#").unwrap().to_move(&game.positions[0]).unwrap();
    let alt_qg8 = San::from_ascii(b"Qg8#").unwrap().to_move(&game.positions[0]).unwrap();
    let non_mate_kh5 = San::from_ascii(b"Kh5").unwrap().to_move(&game.positions[0]).unwrap();
    game.push_move(alt_qg8);
    assert!(game.positions[1].is_checkmate(), "Qg8# must be checkmate");

    let mut rev = GameReview::empty(game.len());
    // Engine's top PV prefers Qg7#, while player delivered alternate checkmate Qg8#.
    rev.positions[0] = Some(vec![
        PvLine {
            score: Score::Mate(1),
            depth: 14,
            pv: vec![pv_qg7],
        },
        PvLine {
            score: Score::Cp(400),
            depth: 14,
            pv: vec![non_mate_kh5],
        },
    ]);
    rev.positions[1] = Some(vec![PvLine {
        score: Score::Mate(0),
        depth: 0,
        pv: vec![],
    }]);
    rev.recompute(&game, &book);

    let ev = rev.moves[0].as_ref().unwrap();
    assert_ne!(ev.class, MoveClass::Mistake, "Alternate mate-in-1 must NEVER be Mistake");
    assert!(!ev.class.is_bad(), "Delivering checkmate must never be bad, got {:?}", ev.class);
    assert!(
        !ev.reason.to_lowercase().contains("missed forced mate"),
        "Delivering checkmate must never say missed forced mate: {}",
        ev.reason
    );
    assert!(
        matches!(ev.class, MoveClass::Best | MoveClass::Great | MoveClass::Brilliant),
        "Expected Best/Great/Brilliant for checkmate, got {:?} ({})",
        ev.class,
        ev.reason
    );
    assert_eq!(ev.win_loss, 0.0);
    assert_eq!(ev.accuracy, 100.0);

    let puzzles = extract_puzzles_from_review(&game, &rev, None, 10);
    assert!(
        !puzzles.iter().any(|p| p.category == PuzzleCategory::MissedMate),
        "Delivering checkmate must never emit a MissedMate puzzle"
    );
}

#[test]
fn kings_gambit_petrov_all_four_plies_are_book() {
    let book = OpeningBook::load_local(&PathBuf::from("assets/openings"));
    let pgn = "[Event \"KingsGambit\"]\n1. e4 e5 2. f4 Nf6 *";
    let parsed = parse_pgn(pgn);
    let game = GameRecord::from_pgn(&parsed[0], GameSource::Pgn).unwrap();
    let mut rev = GameReview::empty(game.len());

    let nf3 = San::from_ascii(b"Nf3")
        .unwrap()
        .to_move(&game.positions[2])
        .unwrap();
    let exf4 = San::from_ascii(b"exf4")
        .unwrap()
        .to_move(&game.positions[3])
        .unwrap();

    // 1. e4 (+25 cp) -> 1... e5 (-25 cp) -> 2. f4 (loses ~7.7%, <= book_max_loss 10.0)
    // -> 2... Nf6 (loses ~7.3%, <= book_max_loss 10.0)
    rev.positions[0] = Some(vec![PvLine {
        score: Score::Cp(25),
        depth: 15,
        pv: vec![game.moves[0].clone()],
    }]);
    rev.positions[1] = Some(vec![PvLine {
        score: Score::Cp(-25),
        depth: 15,
        pv: vec![game.moves[1].clone()],
    }]);
    rev.positions[2] = Some(vec![PvLine {
        score: Score::Cp(25),
        depth: 15,
        pv: vec![nf3],
    }]);
    // After 2. f4: Black to move at +59 cp -> White win_after ≈ 44.60%, loss ≈ 7.70%
    rev.positions[3] = Some(vec![PvLine {
        score: Score::Cp(59),
        depth: 15,
        pv: vec![exf4],
    }]);
    // After 2... Nf6: White to move at +21 cp -> Black win_after ≈ 48.07%, loss ≈ 7.33%
    rev.positions[4] = Some(vec![PvLine {
        score: Score::Cp(21),
        depth: 15,
        pv: vec![],
    }]);

    rev.recompute(&game, &book);

    for ply in 0..4 {
        let ev = rev.moves[ply].as_ref().unwrap();
        assert_eq!(
            ev.class,
            MoveClass::Book,
            "Expected ply {ply} in 1. e4 e5 2. f4 Nf6 to be Book, got {:?} (loss {:.2}%, {})",
            ev.class,
            ev.win_loss,
            ev.reason
        );
    }
    let f4_loss = rev.moves[2].as_ref().unwrap().win_loss;
    let nf6_loss = rev.moves[3].as_ref().unwrap().win_loss;
    assert!((7.0..=8.5).contains(&f4_loss), "Expected ~7.7% loss on 2. f4, got {f4_loss:.2}%");
    assert!((6.5..=8.0).contains(&nf6_loss), "Expected ~7.3% loss on 2... Nf6, got {nf6_loss:.2}%");
    assert_eq!(rev.white.book, 2);
    assert_eq!(rev.black.book, 2);
}

#[test]
fn already_lost_and_still_winning_positions_are_never_blunders() {
    use rukh::review::{classify_move_with_config, ClassificationConfig, MoveContext};

    let base_ctx = |win_before: f64, win_after: f64| MoveContext {
        ply: 20,
        legal_count: 10,
        win_before,
        win_after,
        loss: (win_before - win_after).max(0.0),
        sharpness: 5.0,
        is_best_move: false,
        is_book: false,
        is_simple_recapture: false,
        is_check_after: false,
        is_stalemate_after: false,
        leads_to_stalemate: false,
        material_diff_before: 0,
        stalemate_sac_already_awarded: false,
        has_multipv: true,
        has_sacrifice: false,
        sacrifice_role: None,
        sacrifice_motif: None,
        quiet_brilliant: None,
        is_piece_sac: false,
        is_indirect_sac: false,
        is_low_delta_exchange_sac: false,
        repeated_sac: false,
        sac_has_payoff: false,
        forces_mate: false,
        fastest_short_mate: false,
        discovers_undefended_queen: false,
        undefended_pin_blunder: false,
        allows_mate: false,
        missed_mate: false,
        opp_favored_after: win_after < 40.0,
        prev_loss: 0.0,
        prev_was_bad: false,
        best_move_wins_material_or_tactic: false,
        saves_forced_mate: false,
        player_elo: 1200,
    };

    let configs = [
        ClassificationConfig::default(),
        ClassificationConfig::strict(),
        ClassificationConfig::relaxed(),
        ClassificationConfig::lichess(),
    ];

    for cfg in &configs {
        // Already-lost positions (win_before <= 20%)
        for (wb, wa, sac) in [
            (20.0, 0.0, false),
            (18.0, 1.0, true),
            (12.0, 0.0, false),
            (8.0, 0.0, true),
        ] {
            let mut ctx = base_ctx(wb, wa);
            ctx.is_piece_sac = sac;
            let (cls, _) = classify_move_with_config(&ctx, "Kd2", cfg);
            assert_ne!(
                cls,
                MoveClass::Blunder,
                "Already-lost ({wb}% -> {wa}%, sac={sac}) must never be Blunder"
            );
            assert!(
                matches!(cls, MoveClass::Mistake | MoveClass::Inaccuracy),
                "Expected Mistake or Inaccuracy for already-lost ({wb}% -> {wa}%), got {cls:?}"
            );
        }

        // Still-winning positions (72% <= win_after < 86%)
        for (wb, wa, sac) in [
            (99.0, 72.0, false),
            (98.0, 74.0, true),
            (90.0, 80.0, false),
            (95.0, 85.9, false),
        ] {
            let mut ctx = base_ctx(wb, wa);
            ctx.is_piece_sac = sac;
            let (cls, _) = classify_move_with_config(&ctx, "Qd6", cfg);
            assert_ne!(
                cls,
                MoveClass::Blunder,
                "Still-winning ({wb}% -> {wa}%, sac={sac}) must never be Blunder"
            );
            assert!(
                matches!(cls, MoveClass::Mistake | MoveClass::Inaccuracy),
                "Expected Mistake or Inaccuracy for still-winning ({wb}% -> {wa}%), got {cls:?}"
            );
        }
    }
}

#[test]
fn escaping_check_with_pawn_captures_in_pv_is_never_brilliant_or_king_sacrifice() {
    let book = OpeningBook::default();
    // White king on e1 is in check from Black queen on e5; Kd1 escapes check while Black grabs
    // undefended pawns in the PV (Qxd5+ Kc2 Qxf5+ Kd2).
    let fen = "7k/8/8/3PqP2/8/8/8/4K3 w - - 0 1";
    let mut game = GameRecord::from_fen(fen).unwrap();
    let kd1 = San::from_ascii(b"Kd1").unwrap().to_move(&game.positions[0]).unwrap();
    let kf1 = San::from_ascii(b"Kf1").unwrap().to_move(&game.positions[0]).unwrap();
    game.push_move(kd1.clone());

    let qxd5 = San::from_ascii(b"Qxd5+").unwrap().to_move(&game.positions[1]).unwrap();
    let mut p2 = game.positions[1].clone();
    p2.play_unchecked(&qxd5);
    let kc2 = San::from_ascii(b"Kc2").unwrap().to_move(&p2).unwrap();
    let mut p3 = p2.clone();
    p3.play_unchecked(&kc2);
    let qxf5 = San::from_ascii(b"Qxf5+").unwrap().to_move(&p3).unwrap();
    let mut p4 = p3.clone();
    p4.play_unchecked(&qxf5);
    let kd2 = San::from_ascii(b"Kd2").unwrap().to_move(&p4).unwrap();
    let pv = vec![qxd5, kc2, qxf5, kd2];

    assert!(
        detect_sacrifice(&game.positions[0], &game.positions[1], &kd1, &pv).is_none(),
        "Check escape losing pawns in PV must not be detected as a sacrifice"
    );

    let mut rev = GameReview::empty(game.len());
    // High sharpness (+120 cp vs -250 cp) and winning/even eval after to ensure only sacrifice
    // detection prevents Brilliant / "King sacrifice".
    rev.positions[0] = Some(vec![
        PvLine {
            score: Score::Cp(120),
            depth: 16,
            pv: vec![kd1],
        },
        PvLine {
            score: Score::Cp(-250),
            depth: 16,
            pv: vec![kf1],
        },
    ]);
    rev.positions[1] = Some(vec![PvLine {
        score: Score::Cp(-120),
        depth: 16,
        pv,
    }]);
    rev.recompute(&game, &book);

    let ev = rev.moves[0].as_ref().unwrap();
    assert_ne!(
        ev.class,
        MoveClass::Brilliant,
        "Escaping check must NEVER be Brilliant, got {:?} ({})",
        ev.class,
        ev.reason
    );
    assert!(
        !ev.reason.contains("King sacrifice"),
        "Escaping check must NEVER cite 'King sacrifice', got: {}",
        ev.reason
    );
}

#[test]
fn standard_labels_and_clean_nags() {
    assert_eq!(MoveClass::Brilliant.label(), "Brilliant");
    assert_eq!(MoveClass::Great.label(), "Great");
    assert_eq!(MoveClass::Best.label(), "Best");
    assert_eq!(MoveClass::Excellent.label(), "Excellent");
    assert_eq!(MoveClass::Good.label(), "Good");
    assert_eq!(MoveClass::Book.label(), "Book");
    assert_eq!(MoveClass::Forced.label(), "Forced");
    assert_eq!(MoveClass::Inaccuracy.label(), "Inaccuracy");
    assert_eq!(MoveClass::Mistake.label(), "Mistake");
    assert_eq!(MoveClass::Miss.label(), "Miss");
    assert_eq!(MoveClass::Blunder.label(), "Blunder");

    let all_classes = [
        MoveClass::Brilliant,
        MoveClass::Great,
        MoveClass::Best,
        MoveClass::Excellent,
        MoveClass::Good,
        MoveClass::Book,
        MoveClass::Forced,
        MoveClass::Inaccuracy,
        MoveClass::Mistake,
        MoveClass::Miss,
        MoveClass::Blunder,
    ];
    for c in all_classes {
        let nag = c.nag();
        assert_ne!(nag, "+", "NAG for {c:?} must never be '+'");
        assert!(!nag.contains('+'), "NAG for {c:?} must never contain '+': {nag:?}");
        assert_eq!(MoveClass::from_label(c.label()), c);
    }
    assert_eq!(MoveClass::Brilliant.nag(), "!!");
    assert_eq!(MoveClass::Great.nag(), "!");
    assert_eq!(MoveClass::Inaccuracy.nag(), "?!");
    assert_eq!(MoveClass::Mistake.nag(), "?");
    assert_eq!(MoveClass::Blunder.nag(), "??");
    assert_eq!(MoveClass::Best.nag(), "");
    assert_eq!(MoveClass::Book.nag(), "");
    assert_eq!(MoveClass::from_label("Theory"), MoveClass::Book);
    assert_eq!(MoveClass::from_label("Fatal"), MoveClass::Blunder);
    assert_eq!(MoveClass::from_label("Slip"), MoveClass::Inaccuracy);
    assert_eq!(MoveClass::from_label("Sacrifice"), MoveClass::Brilliant);
}

#[test]
fn declined_classic_sacrifices_classify_as_brilliant_in_game_review() {
    use rukh::showcase::SHOWCASE_GAMES;

    let book = OpeningBook::default();
    for (needle, ply) in [
        ("Levitsky", 43usize), // 22... Rxh3!!
        ("Kasparov", 48usize), // 25. Re7+!!
        ("Steinitz", 42usize), // 22. Rxe7+!!
    ] {
        let sg = SHOWCASE_GAMES
            .iter()
            .find(|g| g.title.contains(needle))
            .expect("showcase game exists");
        let parsed = parse_pgn(sg.pgn).into_iter().next().expect("valid pgn");
        let game = GameRecord::from_pgn(&parsed, GameSource::Pgn).expect("valid game");

        let mut rev = GameReview::empty(game.len());
        let pv_end = (ply + 5).min(game.moves.len());
        let pv_after: Vec<_> = game.moves[ply + 1..pv_end].to_vec();
        let alt = game.positions[ply]
            .legal_moves()
            .into_iter()
            .find(|m| *m != game.moves[ply])
            .expect("alternate legal move");
        rev.positions[ply] = Some(vec![
            PvLine {
                score: Score::Cp(350),
                depth: 18,
                pv: vec![game.moves[ply].clone()],
            },
            PvLine {
                score: Score::Cp(20),
                depth: 18,
                pv: vec![alt],
            },
        ]);
        rev.positions[ply + 1] = Some(vec![PvLine {
            score: Score::Cp(-350),
            depth: 18,
            pv: pv_after,
        }]);
        rev.recompute(&game, &book);

        let ev = rev.moves[ply].as_ref().expect("move eval present");
        assert_eq!(
            ev.class,
            MoveClass::Brilliant,
            "{needle} ply {ply} declined sacrifice must classify as Brilliant, got {:?} ({})",
            ev.class,
            ev.reason
        );
    }
}

#[test]
fn stalemating_winning_or_mating_position_is_blunder() {
    use rukh::review::{classify_move_with_config, ClassificationConfig, MoveContext};

    let ctx = MoveContext {
        ply: 50,
        legal_count: 10,
        win_before: 99.0,
        win_after: 50.0,
        loss: 49.0,
        sharpness: 49.0,
        is_best_move: false,
        is_book: false,
        is_simple_recapture: false,
        is_check_after: false,
        is_stalemate_after: true,
        leads_to_stalemate: true,
        material_diff_before: 0,
        stalemate_sac_already_awarded: false,
        has_multipv: true,
        has_sacrifice: false,
        sacrifice_role: None,
        sacrifice_motif: None,
        quiet_brilliant: None,
        is_piece_sac: false,
        is_indirect_sac: false,
        is_low_delta_exchange_sac: false,
        repeated_sac: false,
        sac_has_payoff: false,
        forces_mate: false,
        fastest_short_mate: false,
        discovers_undefended_queen: false,
        undefended_pin_blunder: false,
        allows_mate: false,
        missed_mate: false,
        opp_favored_after: false,
        prev_loss: 0.0,
        prev_was_bad: false,
        best_move_wins_material_or_tactic: false,
        saves_forced_mate: false,
        player_elo: 1400,
    };
    let (cls, reason) = classify_move_with_config(&ctx, "Qg7#", &ClassificationConfig::default());
    assert_eq!(cls, MoveClass::Blunder);
    assert!(reason.to_lowercase().contains("stalemate"), "unexpected reason: {reason}");
}

#[test]
fn great_move_rewards_only_winning_move_and_rejects_trivial_mopup() {
    use rukh::review::{classify_move_with_config, ClassificationConfig, MoveContext};

    let base = MoveContext {
        ply: 24,
        legal_count: 18,
        win_before: 75.0,
        win_after: 75.0,
        loss: 0.0,
        sharpness: 25.0,
        is_best_move: true,
        is_book: false,
        is_simple_recapture: false,
        is_check_after: false,
        is_stalemate_after: false,
        leads_to_stalemate: false,
        material_diff_before: 0,
        stalemate_sac_already_awarded: false,
        has_multipv: true,
        has_sacrifice: false,
        sacrifice_role: None,
        sacrifice_motif: None,
        quiet_brilliant: None,
        is_piece_sac: false,
        is_indirect_sac: false,
        is_low_delta_exchange_sac: false,
        repeated_sac: false,
        sac_has_payoff: false,
        forces_mate: false,
        fastest_short_mate: false,
        discovers_undefended_queen: false,
        undefended_pin_blunder: false,
        allows_mate: false,
        missed_mate: false,
        opp_favored_after: false,
        prev_loss: 0.0,
        prev_was_bad: false,
        best_move_wins_material_or_tactic: false,
        saves_forced_mate: false,
        player_elo: 1500,
    };
    assert_eq!(
        classify_move_with_config(&base, "Nd5", &ClassificationConfig::default()).0,
        MoveClass::Great
    );

    // Trivial mop-up: best is Mate(3) (100%) and #2 is +8 (95% > 82%). Must NOT be Great.
    let mut mopup = base;
    mopup.win_before = 100.0;
    mopup.win_after = 100.0;
    mopup.sharpness = 5.0;
    mopup.forces_mate = true;
    assert_eq!(
        classify_move_with_config(&mopup, "Qa8+", &ClassificationConfig::default()).0,
        MoveClass::Best
    );
}

#[test]
fn low_elo_hanging_piece_blunder_is_not_hidden_by_elo_curve() {
    let book = OpeningBook::default();
    let fen = "r1bq1rk1/ppp2ppp/2np1n2/2b1p3/2B1P3/2NP1N2/PPP2PPP/R1BQ1RK1 w - - 0 7";
    let mut game = GameRecord::from_fen(fen).unwrap();
    game.headers = vec![("WhiteElo".into(), "800".into()), ("BlackElo".into(), "800".into())];
    let best_bg5 = San::from_ascii(b"Bg5").unwrap().to_move(&game.positions[0]).unwrap();
    let played_kh1 = San::from_ascii(b"Kh1").unwrap().to_move(&game.positions[0]).unwrap();
    game.push_move(played_kh1);

    let mut rev = GameReview::empty(game.len());
    // Dropping from +50 cp to -250 cp (universal Lichess win% loss ~32% >= 24%) must be Blunder even at 800 Elo.
    rev.positions[0] = Some(vec![PvLine {
        score: Score::Cp(50),
        depth: 14,
        pv: vec![best_bg5],
    }]);
    rev.positions[1] = Some(vec![PvLine {
        score: Score::Cp(250),
        depth: 14,
        pv: vec![],
    }]);
    rev.recompute(&game, &book);

    let ev = rev.moves[0].as_ref().unwrap();
    assert_eq!(
        ev.class,
        MoveClass::Blunder,
        "800-Elo +50 -> -250 outcome collapse (loss={:.1}%) must be Blunder",
        ev.win_loss
    );
}

#[test]
fn alternate_equal_mate_is_best_move_with_full_accuracy() {
    let book = OpeningBook::default();
    // Both Qg7+ and Qf6+ lead to forced mate in 2 (here mocked via engine Mate scores).
    let fen = "7k/5Q1p/7K/8/8/8/8/6R1 w - - 0 1";
    let mut game = GameRecord::from_fen(fen).unwrap();
    let pv_mv = San::from_ascii(b"Qg7#").unwrap().to_move(&game.positions[0]).unwrap();
    let alt_mate = San::from_ascii(b"Rg7").unwrap().to_move(&game.positions[0]).unwrap();
    game.push_move(alt_mate);

    let mut rev = GameReview::empty(game.len());
    // Top PV is Mate(2); played move gives opponent Mate(-1), i.e., equal Mate(2).
    rev.positions[0] = Some(vec![PvLine {
        score: Score::Mate(2),
        depth: 14,
        pv: vec![pv_mv],
    }]);
    rev.positions[1] = Some(vec![PvLine {
        score: Score::Mate(-1),
        depth: 14,
        pv: vec![],
    }]);
    rev.recompute(&game, &book);

    let ev = rev.moves[0].as_ref().unwrap();
    assert_eq!(ev.class, MoveClass::Best, "Alternate equal mate must be Best, got {:?}", ev.class);
    assert_eq!(ev.win_loss, 0.0);
    assert_eq!(ev.accuracy, 100.0);
}

#[test]
fn opera_game_all_three_sacrifices_classify_as_brilliant() {
    use rukh::showcase::SHOWCASE_GAMES;

    let book = OpeningBook::default();
    let sg = SHOWCASE_GAMES
        .iter()
        .find(|g| g.title.contains("Opera Game"))
        .expect("Opera Game showcase entry");
    let parsed = parse_pgn(sg.pgn).into_iter().next().expect("valid pgn");
    let game = GameRecord::from_pgn(&parsed, GameSource::Pgn).expect("valid game");

    let mut rev = GameReview::empty(game.len());
    for (ply, sharpness, score_cp) in [
        (18usize, 25.1_f64, 420_i32), // 10. Nxb5
        (24usize, 5.2_f64, 650_i32),  // 13. Rxd7
        (30usize, 18.3_f64, 900_i32), // 16. Qb8+
    ] {
        let pv_end = (ply + 5).min(game.moves.len());
        let pv_after: Vec<_> = game.moves[ply + 1..pv_end].to_vec();
        let alt = game.positions[ply]
            .legal_moves()
            .into_iter()
            .find(|m| *m != game.moves[ply])
            .expect("alternate legal move");
        let alt_cp = if sharpness > 15.0 { 50 } else { 420 };
        rev.positions[ply] = Some(vec![
            PvLine {
                score: Score::Cp(score_cp),
                depth: 18,
                pv: vec![game.moves[ply].clone()],
            },
            PvLine {
                score: Score::Cp(alt_cp),
                depth: 18,
                pv: vec![alt],
            },
        ]);
        rev.positions[ply + 1] = Some(vec![PvLine {
            score: Score::Cp(-score_cp),
            depth: 18,
            pv: pv_after,
        }]);
    }
    rev.recompute(&game, &book);

    for ply in [18usize, 24, 30] {
        let ev = rev.moves[ply].as_ref().expect("move eval");
        assert_eq!(
            ev.class,
            MoveClass::Brilliant,
            "Opera Game ply {ply} must classify as Brilliant, got {:?} ({})",
            ev.class,
            ev.reason
        );
    }
}

#[test]
fn consecutive_declined_hanging_piece_awards_brilliant_only_once() {
    let book = OpeningBook::default();
    // Fishing Pole: 7... h5! leaves Ng4 hanging; White declines with 8. Re1; Black plays 8... Qe7 (still leaving Ng4 hanging).
    let fen = "r1bqk2r/ppp2ppp/2np4/4p3/2B1P1n1/2NP1N1P/PPP2PP1/R1BQ1RK1 b kq - 0 7";
    let mut game = GameRecord::from_fen(fen).unwrap();
    let h5 = San::from_ascii(b"h5").unwrap().to_move(&game.positions[0]).unwrap();
    game.push_move(h5.clone());
    let re1 = San::from_ascii(b"Re1").unwrap().to_move(&game.positions[1]).unwrap();
    game.push_move(re1.clone());
    let qe7 = San::from_ascii(b"Qe7").unwrap().to_move(&game.positions[2]).unwrap();
    game.push_move(qe7.clone());
    let alt_b0 = San::from_ascii(b"Nf6").unwrap().to_move(&game.positions[0]).unwrap();
    let alt_b2 = San::from_ascii(b"Nf6").unwrap().to_move(&game.positions[2]).unwrap();
    let hxg4_1 = San::from_ascii(b"hxg4").unwrap().to_move(&game.positions[1]).unwrap();
    let mut p1_after = game.positions[1].clone();
    p1_after.play_unchecked(&hxg4_1);
    let hxg4_1_reply = San::from_ascii(b"hxg4").unwrap().to_move(&p1_after).unwrap();
    let hxg4_3 = San::from_ascii(b"hxg4").unwrap().to_move(&game.positions[3]).unwrap();
    let mut p3_after = game.positions[3].clone();
    p3_after.play_unchecked(&hxg4_3);
    let hxg4_3_reply = San::from_ascii(b"hxg4").unwrap().to_move(&p3_after).unwrap();

    let mut rev = GameReview::empty(game.len());
    rev.positions[0] = Some(vec![
        PvLine { score: Score::Cp(150), depth: 16, pv: vec![h5] },
        PvLine { score: Score::Cp(0), depth: 16, pv: vec![alt_b0] },
    ]);
    rev.positions[1] = Some(vec![PvLine {
        score: Score::Cp(-150),
        depth: 16,
        pv: vec![hxg4_1, hxg4_1_reply],
    }]);
    rev.positions[2] = Some(vec![
        PvLine { score: Score::Cp(150), depth: 16, pv: vec![qe7] },
        PvLine { score: Score::Cp(0), depth: 16, pv: vec![alt_b2] },
    ]);
    rev.positions[3] = Some(vec![PvLine {
        score: Score::Cp(-150),
        depth: 16,
        pv: vec![hxg4_3, hxg4_3_reply],
    }]);
    rev.recompute(&game, &book);

    assert_eq!(rev.moves[0].as_ref().unwrap().class, MoveClass::Brilliant);
    assert_ne!(
        rev.moves[2].as_ref().unwrap().class,
        MoveClass::Brilliant,
        "Second move leaving the same declined Ng4 hanging must NOT be Brilliant again"
    );
}

#[test]
fn crazy_rook_declined_checks_award_brilliant_only_once_while_double_rook_sac_awards_both() {
    use rukh::showcase::SHOWCASE_GAMES;

    let book = OpeningBook::default();
    // Steinitz: 22. Rxe7+ Kf8 23. Rf7+ Kg8 — second check by the same declined rook must NOT be Brilliant again.
    let st_sg = SHOWCASE_GAMES.iter().find(|g| g.title.contains("Steinitz")).unwrap();
    let st_game = GameRecord::from_pgn(&parse_pgn(st_sg.pgn)[0], GameSource::Pgn).unwrap();
    let mut st_rev = GameReview::empty(st_game.len());
    for ply in [42usize, 44usize] {
        let pv_end = (ply + 5).min(st_game.moves.len());
        let alt = st_game.positions[ply]
            .legal_moves()
            .into_iter()
            .find(|m| *m != st_game.moves[ply])
            .unwrap();
        st_rev.positions[ply] = Some(vec![
            PvLine { score: Score::Cp(350), depth: 18, pv: vec![st_game.moves[ply].clone()] },
            PvLine { score: Score::Cp(20), depth: 18, pv: vec![alt] },
        ]);
        st_rev.positions[ply + 1] = Some(vec![PvLine {
            score: Score::Cp(-350),
            depth: 18,
            pv: st_game.moves[ply + 1..pv_end].to_vec(),
        }]);
    }
    st_rev.recompute(&st_game, &book);
    assert_eq!(st_rev.moves[42].as_ref().unwrap().class, MoveClass::Brilliant);
    assert_ne!(
        st_rev.moves[44].as_ref().unwrap().class,
        MoveClass::Brilliant,
        "Repeated crazy-rook check 23. Rf7+ must NOT earn a second Brilliant"
    );

    // Kasparov: 24. Rxd4 cxd4 (accepted!) 25. Re7+ — BOTH distinct sacrifices MUST be Brilliant.
    let kp_sg = SHOWCASE_GAMES.iter().find(|g| g.title.contains("Kasparov")).unwrap();
    let kp_game = GameRecord::from_pgn(&parse_pgn(kp_sg.pgn)[0], GameSource::Pgn).unwrap();
    let mut kp_rev = GameReview::empty(kp_game.len());
    for ply in [46usize, 48usize] {
        let pv_end = (ply + 5).min(kp_game.moves.len());
        let alt = kp_game.positions[ply]
            .legal_moves()
            .into_iter()
            .find(|m| *m != kp_game.moves[ply])
            .unwrap();
        kp_rev.positions[ply] = Some(vec![
            PvLine { score: Score::Cp(350), depth: 18, pv: vec![kp_game.moves[ply].clone()] },
            PvLine { score: Score::Cp(20), depth: 18, pv: vec![alt] },
        ]);
        kp_rev.positions[ply + 1] = Some(vec![PvLine {
            score: Score::Cp(-350),
            depth: 18,
            pv: kp_game.moves[ply + 1..pv_end].to_vec(),
        }]);
    }
    kp_rev.recompute(&kp_game, &book);
    assert_eq!(kp_rev.moves[46].as_ref().unwrap().class, MoveClass::Brilliant);
    assert_eq!(kp_rev.moves[48].as_ref().unwrap().class, MoveClass::Brilliant);
}

#[test]
fn suboptimal_second_move_does_not_steal_best_move_sharpness() {
    let book = OpeningBook::default();
    // Best move is quiet O-O (+200 cp); #2 is Greek Gift Bxh7+ (+185 cp); #3 is +175 cp.
    // Bxh7+ must NOT steal O-O's sharpness against #2/+185.
    let fen = "r1bq1rk1/pppn1ppp/4pn2/3p4/1b1P4/2NBPN2/PP3PPP/R1BQK2R w KQ - 2 7";
    let mut game = GameRecord::from_fen(fen).unwrap();
    let bxh7 = San::from_ascii(b"Bxh7+").unwrap().to_move(&game.positions[0]).unwrap();
    let oo = San::from_ascii(b"O-O").unwrap().to_move(&game.positions[0]).unwrap();
    let a3 = San::from_ascii(b"a3").unwrap().to_move(&game.positions[0]).unwrap();
    game.push_move(bxh7.clone());

    let mut rev = GameReview::empty(game.len());
    rev.positions[0] = Some(vec![
        PvLine { score: Score::Cp(200), depth: 16, pv: vec![oo] },
        PvLine { score: Score::Cp(185), depth: 16, pv: vec![bxh7] },
        PvLine { score: Score::Cp(175), depth: 16, pv: vec![a3] },
    ]);
    rev.positions[1] = Some(vec![PvLine { score: Score::Cp(-185), depth: 16, pv: vec![] }]);
    rev.recompute(&game, &book);

    assert_ne!(
        rev.moves[0].as_ref().unwrap().class,
        MoveClass::Brilliant,
        "Suboptimal #2 sacrifice must NOT steal #1's sharpness"
    );
}

#[test]
fn indirect_sacrifice_on_recapture_ply_is_not_blocked_by_simple_recapture() {
    let book = OpeningBook::default();
    // Build valid position where Black plays ...Nxd5 capturing a pawn, then White plays exd5 leaving White Rook on e1 hanging.
    let fen = "4r1k1/5ppp/5n2/3P4/4P3/8/8/4R1K1 b - - 0 1";
    let mut game = GameRecord::from_fen(fen).unwrap();
    let nxd5 = San::from_ascii(b"Nxd5").unwrap().to_move(&game.positions[0]).unwrap();
    game.push_move(nxd5);
    let exd5 = San::from_ascii(b"exd5").unwrap().to_move(&game.positions[1]).unwrap();
    let alt_kf2 = San::from_ascii(b"Kf2").unwrap().to_move(&game.positions[1]).unwrap();
    game.push_move(exd5.clone());
    let rxe1 = San::from_ascii(b"Rxe1+").unwrap().to_move(&game.positions[2]).unwrap();

    let mut rev = GameReview::empty(game.len());
    rev.positions[1] = Some(vec![
        PvLine { score: Score::Cp(250), depth: 16, pv: vec![exd5] },
        PvLine { score: Score::Cp(0), depth: 16, pv: vec![alt_kf2] },
    ]);
    rev.positions[2] = Some(vec![PvLine {
        score: Score::Cp(-250),
        depth: 16,
        pv: vec![rxe1],
    }]);
    rev.recompute(&game, &book);

    let ev = rev.moves[1].as_ref().unwrap();
    assert_eq!(
        ev.class,
        MoveClass::Brilliant,
        "Indirect Rook sacrifice on pawn recapture exd5 must NOT be blocked by is_simple_recapture, got {:?} ({})",
        ev.class,
        ev.reason
    );
}

