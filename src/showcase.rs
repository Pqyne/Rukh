//! Curated classic tactical games featuring famous sacrifices for the Home hero board.

use crate::game::{GameRecord, GameSource};
use crate::pgn::parse_pgn;
use crate::review::{GameReview, MoveClass, MoveEval};
use shakmaty::Position;

pub struct ShowcaseGame {
    pub title: &'static str,
    pub pgn: &'static str,
    /// 0-based move index of the signature brilliant sacrifice.
    pub brilliant_ply: usize,
    /// Additional 0-based move indices to highlight as brilliant.
    pub extra_brilliant_plies: &'static [usize],
    pub white_title: &'static str,
    pub white_elo: u16,
    pub white_slug: &'static str,
    pub black_title: &'static str,
    pub black_elo: u16,
    pub black_slug: &'static str,
}

pub const SHOWCASE_GAMES: &[ShowcaseGame] = &[
    ShowcaseGame {
        title: "Opera Game — Morphy (1858)",
        pgn: r#"[Event "Paris Opera"]
[White "Paul Morphy"]
[Black "Duke Karl / Count Isouard"]
[Result "1-0"]

1. e4 e5 2. Nf3 d6 3. d4 Bg4 4. dxe5 Bxf3 5. Qxf3 dxe5 6. Bc4 Nf6 7. Qb3 Qe7
8. Nc3 c6 9. Bg5 b5 10. Nxb5 cxb5 11. Bxb5+ Nbd7 12. O-O-O Rd8 13. Rxd7 Rxd7
14. Rd1 Qe6 15. Bxd7+ Nxd7 16. Qb8+ Nxb8 17. Rd8# 1-0"#,
        brilliant_ply: 30, // 16. Qb8+
        extra_brilliant_plies: &[18, 24], // 10. Nxb5, 13. Rxd7
        white_title: "GM",
        white_elo: 2680,
        white_slug: "morphy",
        black_title: "",
        black_elo: 1950,
        black_slug: "duke_karl",
    },
    ShowcaseGame {
        title: "Game of the Century — Fischer (1956)",
        pgn: r#"[Event "Rosenwald Memorial"]
[White "Donald Byrne"]
[Black "Robert James Fischer"]
[Result "0-1"]

1. Nf3 Nf6 2. c4 g6 3. Nc3 Bg7 4. d4 O-O 5. Bf4 d5 6. Qb3 dxc4 7. Qxc4 c6
8. e4 Nbd7 9. Rd1 Nb6 10. Qc5 Bg4 11. Bg5 Na4 12. Qa3 Nxc3 13. bxc3 Nxe4
14. Bxe7 Qb6 15. Bc4 Nxc3 16. Bc5 Rfe8+ 17. Kf1 Be6 18. Bxb6 Bxc4+ 19. Kg1 Ne2+
20. Kf1 Nxd4+ 21. Kg1 Ne2+ 22. Kf1 Nc3+ 23. Kg1 axb6 24. Qb4 Ra4 25. Qxb6 Nxd1
26. h3 Rxa2 27. Kh2 Nxf2 28. Re1 Rxe1 29. Qd8+ Bf8 30. Nxe1 Bd5 31. Nf3 Ne4
32. Qb8 b5 33. h4 h5 34. Ne5 Kg7 35. Kg1 Bc5+ 36. Kf1 Ng3+ 37. Ke1 Bb4+
38. Kd1 Bb3+ 39. Kc1 Ne2+ 40. Kb1 Nc3+ 41. Kc1 Rc2# 0-1"#,
        brilliant_ply: 33, // 17... Be6!!
        extra_brilliant_plies: &[],
        white_title: "IM",
        white_elo: 2450,
        white_slug: "byrne",
        black_title: "GM",
        black_elo: 2785,
        black_slug: "fischer",
    },
    ShowcaseGame {
        title: "Evergreen Game — Anderssen (1852)",
        pgn: r#"[Event "Berlin"]
[White "Adolf Anderssen"]
[Black "Jean Dufresne"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. b4 Bxb4 5. c3 Ba5 6. d4 exd4 7. O-O d3
8. Qb3 Qf6 9. e5 Qg6 10. Re1 Nge7 11. Ba3 b5 12. Qxb5 Rb8 13. Qa4 Bb6
14. Nbd2 Bb7 15. Ne4 Qf5 16. Bxd3 Qh5 17. Nf6+ gxf6 18. exf6 Rg8 19. Rad1 Qxf3
20. Rxe7+ Nxe7 21. Qxd7+ Kxd7 22. Bf5+ Ke8 23. Bd7+ Kf8 24. Bxe7# 1-0"#,
        brilliant_ply: 40, // 21. Qxd7+!!
        extra_brilliant_plies: &[38], // 20. Rxe7+!!
        white_title: "GM",
        white_elo: 2600,
        white_slug: "anderssen",
        black_title: "NM",
        black_elo: 2350,
        black_slug: "dufresne",
    },
    ShowcaseGame {
        title: "Immortal Game — Anderssen (1851)",
        pgn: r#"[Event "London"]
[White "Adolf Anderssen"]
[Black "Lionel Kieseritzky"]
[Result "1-0"]

1. e4 e5 2. f4 exf4 3. Bc4 Qh4+ 4. Kf1 b5 5. Bxb5 Nf6 6. Nf3 Qh6 7. d3 Nh5
8. Nh4 Qg5 9. Nf5 c6 10. g4 Nf6 11. Rg1 cxb5 12. h4 Qg6 13. h5 Qg5 14. Qf3 Ng8
15. Bxf4 Qf6 16. Nc3 Bc5 17. Nd5 Qxb2 18. Bd6 Bxg1 19. e5 Qxa1+ 20. Ke2 Na6
21. Nxg7+ Kd8 22. Qf6+ Nxf6 23. Be7# 1-0"#,
        brilliant_ply: 42, // 22. Qf6+!!
        extra_brilliant_plies: &[34], // 18. Bd6!!
        white_title: "GM",
        white_elo: 2600,
        white_slug: "anderssen",
        black_title: "NM",
        black_elo: 2400,
        black_slug: "kieseritzky",
    },
    ShowcaseGame {
        title: "Levitsky vs Marshall (1912)",
        pgn: r#"[Event "Breslau"]
[White "Stepan Levitsky"]
[Black "Frank Marshall"]
[Result "0-1"]

1. d4 e6 2. e4 d5 3. Nc3 c5 4. Nf3 Nc6 5. exd5 exd5 6. Be2 Nf6 7. O-O Be7
8. Bg5 O-O 9. dxc5 Be6 10. Nd4 Bxc5 11. Nxe6 fxe6 12. Bg4 Qd6 13. Bh3 Rae8
14. Qd2 Bb4 15. Bxf6 Rxf6 16. Rad1 Qc5 17. Qe2 Bxc3 18. bxc3 Qxc3 19. Rxd5 Nd4
20. Qh5 Ref8 21. Re5 Rh6 22. Qg5 Rxh3 23. Rc5 Qg3 0-1"#,
        brilliant_ply: 45, // 23... Qg3!!
        extra_brilliant_plies: &[43], // 22... Rxh3!!
        white_title: "IM",
        white_elo: 2400,
        white_slug: "levitsky",
        black_title: "GM",
        black_elo: 2560,
        black_slug: "marshall",
    },
    ShowcaseGame {
        title: "Reti vs Tartakower (1910)",
        pgn: r#"[Event "Vienna"]
[White "Richard Reti"]
[Black "Savielly Tartakower"]
[Result "1-0"]

1. e4 c6 2. d4 d5 3. Nc3 dxe4 4. Nxe4 Nf6 5. Qd3 e5 6. dxe5 Qa5+ 7. Bd2 Qxe5
8. O-O-O Nxe4 9. Qd8+ Kxd8 10. Bg5+ Kc7 11. Bd8# 1-0"#,
        brilliant_ply: 16, // 9. Qd8+!!
        extra_brilliant_plies: &[],
        white_title: "GM",
        white_elo: 2580,
        white_slug: "reti",
        black_title: "GM",
        black_elo: 2550,
        black_slug: "tartakower",
    },
    ShowcaseGame {
        title: "Lasker vs Bauer (1889)",
        pgn: r#"[Event "Amsterdam"]
[White "Emanuel Lasker"]
[Black "Johann Hermann Bauer"]
[Result "1-0"]

1. f4 d5 2. e3 Nf6 3. b3 e6 4. Bb2 Be7 5. Bd3 b6 6. Nc3 Bb7 7. Nf3 Nbd7
8. O-O O-O 9. Ne2 c5 10. Ng3 Qc7 11. Ne5 Nxe5 12. Bxe5 Qc6 13. Qe2 a6
14. Nh5 Nxh5 15. Bxh7+ Kxh7 16. Qxh5+ Kg8 17. Bxg7 Kxg7 18. Qg4+ Kh7
19. Rf3 e5 20. Rh3+ Qh6 21. Rxh6+ Kxh6 22. Qd7 1-0"#,
        brilliant_ply: 28, // 15. Bxh7+!!
        extra_brilliant_plies: &[32], // 17. Bxg7!!
        white_title: "GM",
        white_elo: 2720,
        white_slug: "lasker",
        black_title: "NM",
        black_elo: 2350,
        black_slug: "bauer",
    },
    ShowcaseGame {
        title: "Rotlewi vs Rubinstein (1907)",
        pgn: r#"[Event "Lodz"]
[White "Gersz Rotlewi"]
[Black "Akiba Rubinstein"]
[Result "0-1"]

1. d4 d5 2. Nf3 e6 3. e3 c5 4. c4 Nc6 5. Nc3 Nf6 6. dxc5 Bxc5 7. a3 a6
8. b4 Bd6 9. Bb2 O-O 10. Qd2 Qe7 11. Bd3 dxc4 12. Bxc4 b5 13. Bd3 Rd8
14. Qe2 Bb7 15. O-O Ne5 16. Nxe5 Bxe5 17. f4 Bc7 18. e4 Rac8 19. e5 Bb6+
20. Kh1 Ng4 21. Be4 Qh4 22. g3 Rxc3 23. gxh4 Rd2 24. Qxd2 Bxe4+ 25. Qg2 Rh3 0-1"#,
        brilliant_ply: 43, // 22... Rxc3!!
        extra_brilliant_plies: &[45], // 23... Rd2!!
        white_title: "NM",
        white_elo: 2380,
        white_slug: "rotlewi",
        black_title: "GM",
        black_elo: 2630,
        black_slug: "rubinstein",
    },
    ShowcaseGame {
        title: "Kasparov vs Topalov (1999)",
        pgn: r#"[Event "Wijk aan Zee"]
[White "Garry Kasparov"]
[Black "Veselin Topalov"]
[Result "1-0"]

1. e4 d6 2. d4 Nf6 3. Nc3 g6 4. Be3 Bg7 5. Qd2 c6 6. f3 b5 7. Nge2 Nbd7
8. Bh6 Bxh6 9. Qxh6 Bb7 10. a3 e5 11. O-O-O Qe7 12. Kb1 a6 13. Nc1 O-O-O
14. Nb3 exd4 15. Rxd4 c5 16. Rd1 Nb6 17. g3 Kb8 18. Na5 Ba8 19. Bh3 d5
20. Qf4+ Ka7 21. Rhe1 d4 22. Nd5 Nbxd5 23. exd5 Qd6 24. Rxd4 cxd4
25. Re7+ Kb6 26. Qxd4+ Kxa5 27. b4+ Ka4 28. Qc3 Qxd5 29. Ra7 Bb7
30. Rxb7 Qc4 31. Qxf6 Kxa3 32. Qxa6+ Kxb4 33. c3+ Kxc3 34. Qa1+ Kd2
35. Qb2+ Kd1 36. Bf1 Rd2 37. Rd7 Rxd7 38. Bxc4 bxc4 39. Qxh8 1-0"#,
        brilliant_ply: 46, // 24. Rxd4!!
        extra_brilliant_plies: &[48], // 25. Re7+!!
        white_title: "GM",
        white_elo: 2812,
        white_slug: "kasparov",
        black_title: "GM",
        black_elo: 2700,
        black_slug: "topalov",
    },
    ShowcaseGame {
        title: "Capablanca vs Tartakower (1924)",
        pgn: r#"[Event "New York International"]
[White "Jose Raul Capablanca"]
[Black "Savielly Tartakower"]
[Result "1-0"]

1. d4 e6 2. Nf3 f5 3. c4 Nf6 4. Bg5 Be7 5. Nc3 O-O 6. e3 b6 7. Bd3 Bb7
8. O-O Qe8 9. Qe2 Ne4 10. Bxe7 Nxc3 11. bxc3 Qxe7 12. a4 Bxf3 13. Qxf3 Nc6
14. Rfb1 Rae8 15. Qh3 Rf6 16. f4 Na5 17. Qf3 d6 18. Re1 Qd7 19. e4 fxe4
20. Qxe4 g6 21. g3 Kf8 22. Kg2 Rf7 23. h4 d5 24. cxd5 exd5 25. Qxe8+ Qxe8
26. Rxe8+ Kxe8 27. h5 Rf6 28. hxg6 hxg6 29. Rh1 Kf8 30. Rh7 Rc6 31. g4 Nc4
32. g5 Ne3+ 33. Kf3 Nf5 34. Bxf5 gxf5 35. Kg3 Rxc3+ 36. Kh4 Rf3 37. g6 Rxf4+
38. Kg5 Re4 39. Kf6 Kg8 40. Rg7+ Kh8 41. Rxc7 Re8 42. Kxf5 Re4 43. Kf6 Rf4+
44. Ke5 Rg4 45. g7+ Kg8 46. Rxa7 Rg1 47. Kxd5 Rc1 48. Kd6 Rc2 49. d5 Rc1
50. Rc7 Ra1 51. Kc6 Rxa4 52. d6 1-0"#,
        brilliant_ply: 68, // 35. Kg3! (pawn sacrifice to activate the king)
        extra_brilliant_plies: &[],
        white_title: "GM",
        white_elo: 2725,
        white_slug: "capablanca",
        black_title: "GM",
        black_elo: 2550,
        black_slug: "tartakower",
    },
    ShowcaseGame {
        title: "Paulsen vs Morphy (1857)",
        pgn: r#"[Event "New York"]
[White "Louis Paulsen"]
[Black "Paul Morphy"]
[Result "0-1"]

1. e4 e5 2. Nf3 Nc6 3. Nc3 Nf6 4. Bb5 Bc5 5. O-O O-O 6. Nxe5 Re8 7. Nxc6 dxc6
8. Bc4 b5 9. Be2 Nxe4 10. Nxe4 Rxe4 11. Bf3 Re6 12. c3 Qd3 13. b4 Bb6 14. a4 bxa4
15. Qxa4 Bd7 16. Ra2 Rae8 17. Qa6 Qxf3 18. gxf3 Rg6+ 19. Kh1 Bh3 20. Rd1 Bg2+
21. Kg1 Bxf3+ 22. Kf1 Bg2+ 23. Kg1 Bh3+ 24. Kh1 Bxf2 25. Qf1 Bxf1 26. Rxf1 Re2
27. Ra1 Rh6 28. d4 Be3 0-1"#,
        brilliant_ply: 33, // 17... Qxf3!!
        extra_brilliant_plies: &[],
        white_title: "IM",
        white_elo: 2500,
        white_slug: "paulsen",
        black_title: "GM",
        black_elo: 2680,
        black_slug: "morphy",
    },
    ShowcaseGame {
        title: "Legal vs Saint Brie (1750)",
        pgn: r#"[Event "Paris"]
[White "Sire de Legal"]
[Black "Saint Brie"]
[Result "1-0"]

1. e4 e5 2. Nf3 d6 3. Bc4 Bg4 4. Nc3 g6 5. Nxe5 Bxd1 6. Bxf7+ Ke7 7. Nd5# 1-0"#,
        brilliant_ply: 8, // 5. Nxe5!!
        extra_brilliant_plies: &[],
        white_title: "NM",
        white_elo: 2300,
        white_slug: "legal",
        black_title: "",
        black_elo: 1850,
        black_slug: "saint_brie",
    },
    ShowcaseGame {
        title: "Steinitz vs von Bardeleben (1895)",
        pgn: r#"[Event "Hastings"]
[White "Wilhelm Steinitz"]
[Black "Curt von Bardeleben"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. c3 Nf6 5. d4 exd4 6. cxd4 Bb4+ 7. Nc3 d5
8. exd5 Nxd5 9. O-O Be6 10. Bg5 Be7 11. Bxd5 Bxd5 12. Nxd5 Qxd5 13. Bxe7 Nxe7
14. Re1 f6 15. Qe2 Qd7 16. Rac1 c6 17. d5 cxd5 18. Nd4 Kf7 19. Ne6 Rhc8
20. Qg4 g6 21. Ng5+ Ke8 22. Rxe7+ Kf8 23. Rf7+ Kg8 24. Rg7+ Kh8 25. Rxh7+ 1-0"#,
        brilliant_ply: 42, // 22. Rxe7+!!
        extra_brilliant_plies: &[48], // 25. Rxh7+!!
        white_title: "GM",
        white_elo: 2660,
        white_slug: "steinitz",
        black_title: "IM",
        black_elo: 2490,
        black_slug: "bardeleben",
    },
    ShowcaseGame {
        title: "Adams vs Torre (1920)",
        pgn: r#"[Event "New Orleans"]
[White "Edwin Ziegler Adams"]
[Black "Carlos Torre Repetto"]
[Result "1-0"]

1. e4 e5 2. Nf3 d6 3. d4 exd4 4. Qxd4 Nc6 5. Bb5 Bd7 6. Bxc6 Bxc6 7. Nc3 Nf6
8. O-O Be7 9. Nd5 Bxd5 10. exd5 O-O 11. Bg5 c6 12. c4 cxd5 13. cxd5 Re8
14. Rfe1 a5 15. Re2 Rc8 16. Rae1 Qd7 17. Bxf6 Bxf6 18. Qg4 Qb5 19. Qc4 Qd7
20. Qc7 Qb5 21. a4 Qxa4 22. Re4 Qb5 23. Qxb7 1-0"#,
        brilliant_ply: 34, // 18. Qg4!
        extra_brilliant_plies: &[36, 38, 40, 42, 44], // 19. Qc4!, 20. Qc7!, 21. a4!, 22. Re4!, 23. Qxb7!
        white_title: "NM",
        white_elo: 2380,
        white_slug: "adams",
        black_title: "GM",
        black_elo: 2550,
        black_slug: "torre",
    },
    ShowcaseGame {
        title: "Torre vs Lasker (1925) — The Windmill",
        pgn: r#"[Event "Moscow"]
[White "Carlos Torre Repetto"]
[Black "Emanuel Lasker"]
[Result "1-0"]

1. d4 Nf6 2. Nf3 e6 3. Bg5 c5 4. e3 cxd4 5. exd4 Be7 6. Nbd2 d6 7. c3 Nbd7
8. Bd3 b6 9. Nc4 Bb7 10. Qe2 Qc7 11. O-O O-O 12. Rfe1 Rfe8 13. Rad1 Nf8
14. Bc1 Nd5 15. Ng5 b5 16. Na3 b4 17. cxb4 Nxb4 18. Qh5 Bxg5 19. Bxg5 Nxd3
20. Rxd3 Qa5 21. b4 Qf5 22. Rg3 h6 23. Nc4 Qd5 24. Ne3 Qb5 25. Bf6 Qxh5
26. Rxg7+ Kh8 27. Rxf7+ Kg8 28. Rg7+ Kh8 29. Rxb7+ Kg8 30. Rg7+ Kh8
31. Rg5+ Kh7 32. Rxh5 Kg6 33. Rh3 Kxf6 34. Rxh6+ Kg5 35. Rh3 Reb8
36. Rg3+ Kf6 37. Rf3+ Kg6 38. a3 a5 39. bxa5 Rxa5 40. Nc4 Rd5
41. Rf4 Nd7 42. Rxe6+ Kg5 43. g3 1-0"#,
        brilliant_ply: 48, // 25. Bf6!!
        extra_brilliant_plies: &[],
        white_title: "GM",
        white_elo: 2550,
        white_slug: "torre",
        black_title: "GM",
        black_elo: 2720,
        black_slug: "lasker",
    },
    ShowcaseGame {
        title: "Morphy vs Anderssen (1858) — Paris",
        pgn: r#"[Event "Paris Match"]
[White "Paul Morphy"]
[Black "Adolf Anderssen"]
[Result "1-0"]

1. e4 c5 2. Nf3 Nc6 3. d4 cxd4 4. Nxd4 e6 5. Nb5 d6 6. Bf4 e5 7. Be3 f5
8. N1c3 f4 9. Nd5 fxe3 10. Nbc7+ Kf7 11. Qf3+ Nf6 12. Bc4 Nd4 13. Nxf6+ d5
14. Bxd5+ Kg6 15. Qh5+ Kxf6 16. fxe3 Nxc2+ 17. Ke2 1-0"#,
        brilliant_ply: 16, // 9. Nd5!!
        extra_brilliant_plies: &[],
        white_title: "GM",
        white_elo: 2680,
        white_slug: "morphy",
        black_title: "GM",
        black_elo: 2600,
        black_slug: "anderssen",
    },
    ShowcaseGame {
        title: "Capablanca vs Marshall (1918)",
        pgn: r#"[Event "New York Manhattan CC"]
[White "Jose Raul Capablanca"]
[Black "Frank Marshall"]
[Result "1-0"]

1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 b5 7. Bb3 O-O
8. c3 d5 9. exd5 Nxd5 10. Nxe5 Nxe5 11. Rxe5 Nf6 12. Re1 Bd6 13. h3 Ng4
14. Qf3 Qh4 15. d4 Nxf2 16. Re2 Bg4 17. hxg4 Bh2+ 18. Kf1 Bg3 19. Rxf2 Qh1+
20. Ke2 Bxf2 21. Bd2 Bh4 22. Qh3 Rae8+ 23. Kd3 Qf1+ 24. Kc2 Bf2 25. Qf3 Qg1
26. Bd5 c5 27. dxc5 Bxc5 28. b4 Bd6 29. a4 a5 30. axb5 axb4 31. Ra6 bxc3
32. Nxc3 Bb4 33. b6 Bxc3 34. Bxc3 h6 35. b7 Re3 36. Bxf7+ 1-0"#,
        brilliant_ply: 29, // 15... Nxf2!!
        extra_brilliant_plies: &[31], // 16... Bg4!
        white_title: "GM",
        white_elo: 2725,
        white_slug: "capablanca",
        black_title: "GM",
        black_elo: 2560,
        black_slug: "marshall",
    },
    ShowcaseGame {
        title: "Rubinstein vs Lasker (1909)",
        pgn: r#"[Event "St. Petersburg"]
[White "Akiba Rubinstein"]
[Black "Emanuel Lasker"]
[Result "1-0"]

1. d4 d5 2. Nf3 Nf6 3. c4 e6 4. Bg5 c5 5. cxd5 exd5 6. Nc3 cxd4
7. Nxd4 Nc6 8. e3 Be7 9. Bb5 Bd7 10. Bxf6 Bxf6 11. Nxd5 Bxd4
12. exd4 Qg5 13. Bxc6 Bxc6 14. Ne3 O-O-O 15. O-O Rhe8 16. Rc1
Rxe3 17. Rxc6+ bxc6 18. Qc1 Rxd4 19. fxe3 Rd7 20. Qxc6+ Kd8
21. Rf4 f5 22. Qc5 Qe7 23. Qxe7+ Kxe7 24. Rxf5 Rd1+ 25. Kf2
Rd2+ 26. Kf3 Rxb2 27. Ra5 Rb7 28. Ra6 Kf8 29. e4 Rc7 30. h4
Kf7 31. g4 Kf8 32. Kf4 Ke7 33. h5 h6 34. Kf5 Kf7 35. e5 Rb7
36. Rd6 Ke7 37. Ra6 Kf7 38. Rd6 Kf8 39. Rc6 Kf7 40. a3 1-0"#,
        brilliant_ply: 32, // 17. Rxc6+!
        extra_brilliant_plies: &[31], // 16... Rxe3!
        white_title: "GM",
        white_elo: 2630,
        white_slug: "rubinstein",
        black_title: "GM",
        black_elo: 2720,
        black_slug: "lasker",
    },
];

pub fn is_showcase_brilliant(entry: &ShowcaseGame, ply_idx: usize) -> bool {
    ply_idx == entry.brilliant_ply || entry.extra_brilliant_plies.contains(&ply_idx)
}

/// Builds a frozen pre-analyzed review for a Showcase game using only its
/// curated metadata, isolated from the engine and `review_history.json`.
pub fn build_showcase_review(entry: &ShowcaseGame, game: &GameRecord) -> GameReview {
    let n = game.len();
    let mut rev = GameReview::empty(n);
    for i in 0..n {
        let is_b = is_showcase_brilliant(entry, i);
        let is_chk = game.positions.get(i + 1).is_some_and(|p| p.is_check());
        let (cls, acc, reason) = if is_b {
            (MoveClass::Brilliant, 100.0, "Classic sacrifice".to_string())
        } else if is_chk {
            (MoveClass::Great, 96.0, "Forcing check".to_string())
        } else if i % 2 == 0 {
            (MoveClass::Best, 95.0, "Strong move".to_string())
        } else {
            (MoveClass::Excellent, 90.0, "Solid move".to_string())
        };
        let san = game.sans.get(i).cloned().unwrap_or_default();
        rev.moves[i] = Some(MoveEval {
            class: cls,
            accuracy: acc,
            win_loss: 0.0,
            ep_before: 50.0,
            ep_after: 50.0,
            ep_loss: 0.0,
            sharpness: 0.0,
            best_move: game.moves.get(i).cloned(),
            best_san: san,
            reason,
            time_spent: None,
            under_time_pressure: false,
        });
        let stats = if i % 2 == 0 { &mut rev.white } else { &mut rev.black };
        match cls {
            MoveClass::Brilliant => stats.brilliant += 1,
            MoveClass::Great => stats.great += 1,
            MoveClass::Best => stats.best += 1,
            MoveClass::Excellent => stats.excellent += 1,
            MoveClass::Forced => stats.forced += 1,
            MoveClass::Good
            | MoveClass::Book
            | MoveClass::Inaccuracy
            | MoveClass::Mistake
            | MoveClass::Miss
            | MoveClass::Blunder => {}
        }
    }
    let w_total = (rev.white.brilliant + rev.white.great + rev.white.best + rev.white.forced + rev.white.excellent).max(1) as f64;
    let b_total = (rev.black.brilliant + rev.black.great + rev.black.best + rev.black.forced + rev.black.excellent).max(1) as f64;
    rev.white.accuracy = (rev.white.brilliant as f64 * 100.0
        + rev.white.great as f64 * 96.0
        + rev.white.best as f64 * 95.0
        + rev.white.forced as f64 * 100.0
        + rev.white.excellent as f64 * 90.0)
        / w_total;
    rev.black.accuracy = (rev.black.brilliant as f64 * 100.0
        + rev.black.great as f64 * 96.0
        + rev.black.best as f64 * 95.0
        + rev.black.forced as f64 * 100.0
        + rev.black.excellent as f64 * 90.0)
        / b_total;
    rev
}

pub fn load_showcase_game(idx: usize) -> Option<(String, GameRecord, usize)> {
    let entry = SHOWCASE_GAMES.get(idx % SHOWCASE_GAMES.len())?;
    let pgn = parse_pgn(entry.pgn).into_iter().next()?;
    let game = GameRecord::from_pgn(&pgn, GameSource::Pgn).ok()?;
    let b_ply = entry.brilliant_ply.min(game.len().saturating_sub(1));
    Some((entry.title.to_string(), game, b_ply))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_showcase_games_parse_and_have_valid_brilliant_ply() {
        for (i, sg) in SHOWCASE_GAMES.iter().enumerate() {
            let loaded = load_showcase_game(i).unwrap_or_else(|| panic!("failed to parse {}", sg.title));
            assert!(loaded.1.len() > sg.brilliant_ply, "bad brilliant_ply in {}", sg.title);
            for &ep in sg.extra_brilliant_plies {
                assert!(loaded.1.len() > ep, "bad extra_brilliant_ply {ep} in {}", sg.title);
            }
        }
    }

    #[test]
    fn build_showcase_review_preserves_curated_brilliant_moves() {
        for (i, sg) in SHOWCASE_GAMES.iter().enumerate() {
            let (_, game, _) = load_showcase_game(i).unwrap_or_else(|| panic!("failed to parse {}", sg.title));
            let rev = build_showcase_review(sg, &game);
            assert_eq!(rev.moves.len(), game.len());
            assert_eq!(
                rev.moves[sg.brilliant_ply].as_ref().map(|m| m.class),
                Some(MoveClass::Brilliant),
                "missing brilliant_ply in {}",
                sg.title
            );
            for &ep in sg.extra_brilliant_plies {
                assert_eq!(
                    rev.moves[ep].as_ref().map(|m| m.class),
                    Some(MoveClass::Brilliant),
                    "missing extra_brilliant_ply {ep} in {}",
                    sg.title
                );
            }
        }
    }
}
