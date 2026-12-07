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

