//! Static Exchange Evaluation (SEE) and sacrifice detection for move classification.

use crate::engine::eval::{material, role_index, PIECE_VALUE};
use shakmaty::{Bitboard, Board, CastlingMode, Chess, Color, EnPassantMode, FromSetup, Move, Position, Rank, Role, Square};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SacrificeMotif {
    Deflection,
    Decoy,
    DecoyFork,
    Interference,
    Clearance,
    TrappedPiece,
    QuietMate,
    PawnSacrifice,
    StalemateSacrifice,
    Underpromotion,
    PoisonedPiece,
}

impl SacrificeMotif {
    pub fn label(self) -> &'static str {
        match self {
            SacrificeMotif::Deflection => "Deflection",
            SacrificeMotif::Decoy => "Decoy",
            SacrificeMotif::DecoyFork => "Decoy fork",
            SacrificeMotif::Interference => "Interference",
            SacrificeMotif::Clearance => "Clearance",
            SacrificeMotif::TrappedPiece => "Trapped piece",
            SacrificeMotif::QuietMate => "Quiet mating attack",
            SacrificeMotif::PawnSacrifice => "Pawn sacrifice",
            SacrificeMotif::StalemateSacrifice => "Stalemate sacrifice",
            SacrificeMotif::Underpromotion => "Underpromotion",
            SacrificeMotif::PoisonedPiece => "Poisoned piece",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SacrificeInfo {
    pub role: Role,
    pub value_lost: i32,
    pub is_exchange_sac: bool,
    pub motif: Option<SacrificeMotif>,
    pub sac_square: Option<Square>,
    pub is_indirect: bool,
}

#[inline]
fn is_exchange_sacrifice(role: Role, value_lost: i32) -> bool {
    role == Role::Rook && (150..=250).contains(&value_lost)
}

const ORDER: [Role; 6] = [
    Role::Pawn,
    Role::Knight,
    Role::Bishop,
    Role::Rook,
    Role::Queen,
    Role::King,
];

fn is_pinned_to_anchor(
    board: &Board,
    sq: Square,
    target_sq: Square,
    color: Color,
    anchor_sq: Square,
    occ: Bitboard,
) -> bool {
    if sq == anchor_sq {
        return false;
    }
    let occ_without = occ & !Bitboard::from_square(sq);
    // If moving `sq` to `target_sq` still keeps it on the line between anchor and slider, it's not pinned.
    let sliders = board.attacks_to(anchor_sq, color.other(), occ_without) & occ_without;
    let enemy_bq = (board.bishops() | board.queens()) & board.by_color(color.other());
    let enemy_rq = (board.rooks() | board.queens()) & board.by_color(color.other());
    let ray_check = sliders & (enemy_bq | enemy_rq);
    if ray_check.is_empty() {
        return false;
    }
    // Check if the attacker actually passes through `sq` to hit `anchor_sq` (and doesn't get blocked by `target_sq`).
    // Exclude `target_sq` itself so a pinned piece is allowed to capture its own pinner.
    let occ_after_move = occ_without | Bitboard::from_square(target_sq);
    let sliders_after = board.attacks_to(anchor_sq, color.other(), occ_after_move) & occ_after_move;
    let orig_sliders = board.attacks_to(anchor_sq, color.other(), occ) & occ;
    let new_pinners = (sliders_after & (enemy_bq | enemy_rq))
        & !(orig_sliders & (enemy_bq | enemy_rq))
        & !Bitboard::from_square(target_sq);
    !new_pinners.is_empty()
}

fn is_pinned_to_king(board: &Board, sq: Square, target_sq: Square, color: Color, occ: Bitboard) -> bool {
    let Some(king_sq) = board.king_of(color) else {
        return false;
    };
    is_pinned_to_anchor(board, sq, target_sq, color, king_sq, occ)
}

fn is_pinned_to_king_or_queen(
    board: &Board,
    sq: Square,
    target_sq: Square,
    color: Color,
    occ: Bitboard,
) -> bool {
    if is_pinned_to_king(board, sq, target_sq, color, occ) {
        return true;
    }
    for q_sq in board.queens() & board.by_color(color) {
        if is_pinned_to_anchor(board, sq, target_sq, color, q_sq, occ) {
            return true;
        }
    }
    false
}

fn least_valuable_attacker_legal(
    board: &Board,
    attackers: Bitboard,
    color: Color,
    target_sq: Square,
    occ: Bitboard,
) -> Option<(Square, Role)> {
    least_valuable_attacker_inner(board, attackers, color, target_sq, occ, false)
}

fn least_valuable_attacker_inner(
    board: &Board,
    attackers: Bitboard,
    color: Color,
    target_sq: Square,
    occ: Bitboard,
    skip_queen_pins: bool,
) -> Option<(Square, Role)> {
    let side = board.by_color(color) & attackers;
    if side.is_empty() {
        return None;
    }
    for role in ORDER {
        let bb = side & board.by_role(role);
        for sq in bb {
            let pinned = if skip_queen_pins {
                is_pinned_to_king_or_queen(board, sq, target_sq, color, occ)
            } else {
                is_pinned_to_king(board, sq, target_sq, color, occ)
            };
            if !pinned {
                return Some((sq, role));
            }
        }
    }
    None
}

/// Static Exchange Evaluation on `sq` from the perspective of the piece currently
/// standing on `sq` (negative means the piece owner loses material if the opponent captures).
pub fn see_square(board: &Board, sq: Square) -> i32 {
    see_square_inner(board, sq, false)
}

/// Variant of [`see_square`] that skips attackers pinned to their own King or Queen,
/// used for sacrifice detection so pins like `Rad1` pinning `d4` to `Qd8` do not make
/// an equal-trade piece (`Nc3`) look like a hanging sacrifice.
fn see_square_no_kq_pins(board: &Board, sq: Square) -> i32 {
    see_square_inner(board, sq, true)
}

fn see_square_inner(board: &Board, sq: Square, skip_queen_pins: bool) -> i32 {
    let Some(target) = board.piece_at(sq) else {
        return 0;
    };
    let defender = target.color;
    let attacker = defender.other();
    let mut occ = board.occupied();

    let mut gain = [0i32; 32];
    let mut d = 0usize;
    let mut side = attacker;
    let mut current_val = PIECE_VALUE[role_index(target.role)];

    loop {
        let attackers = board.attacks_to(sq, side, occ) & occ;
        let skip = skip_queen_pins && d == 0;
        let Some((from_sq, role)) =
            least_valuable_attacker_inner(board, attackers, side, sq, occ, skip)
        else {
            break;
        };
        if role == Role::King {
            let occ_next = occ & !Bitboard::from_square(from_sq);
            if (board.attacks_to(sq, side.other(), occ_next) & occ_next).any() {
                break;
            }
        }
        occ.toggle(from_sq);

        let promo_bonus = if role == Role::Pawn && matches!(sq.rank(), Rank::First | Rank::Eighth) {
            PIECE_VALUE[role_index(Role::Queen)] - PIECE_VALUE[role_index(Role::Pawn)]
        } else {
            0
        };
        if d == 0 {
            gain[0] = current_val + promo_bonus;
        } else {
            gain[d] = current_val + promo_bonus - gain[d - 1];
        }
        current_val = PIECE_VALUE[role_index(role)] + promo_bonus;
        d += 1;
        side = side.other();
        if d >= 31 {
            break;
        }
    }

    if d == 0 {
        return 0;
    }
    for i in (1..d).rev() {
        gain[i - 1] = -((-gain[i - 1]).max(gain[i]));
    }
    // `gain[0]` is how much the initial attacker gains; negate for the owner.
    -gain[0].max(0)
}

/// Simulate `after_pv` up to `max_plies` legal plies (extending up to 2 plies on a
/// capture or check at the truncation boundary) and return
/// `(net_material_drop, highest_opp_captured_role, captured_sq)` measured against
/// `base_diff` (mover's material minus opponent's material BEFORE `played`).
/// Opponent pawn promotions during the PV are neutralized so they never masquerade
/// as mover sacrifices.
fn pv_material_drop(
    pos_after: &Chess,
    mover: Color,
    base_diff: i32,
    after_pv: &[Move],
    max_plies: usize,
) -> Option<(i32, Option<Role>, Option<Square>)> {
    pv_material_drop_inner(pos_after, mover, base_diff, after_pv, max_plies, false)
}

/// Variant used by Step 3 (longer-horizon PV attribution): stops before any later
/// independent direct sacrifice initiated by `mover` (`m1`, `m3`, ...) so an earlier
/// quiet/checking move can never steal credit for a subsequent sacrifice.
fn pv_material_drop_causal(
    pos_after: &Chess,
    mover: Color,
    base_diff: i32,
    after_pv: &[Move],
    max_plies: usize,
) -> Option<(i32, Option<Role>, Option<Square>)> {
    pv_material_drop_inner(pos_after, mover, base_diff, after_pv, max_plies, true)
}

fn pv_material_drop_inner(
    pos_after: &Chess,
    mover: Color,
    base_diff: i32,
    after_pv: &[Move],
    max_plies: usize,
    stop_on_mover_sacrifice: bool,
) -> Option<(i32, Option<Role>, Option<Square>)> {
    if after_pv.is_empty() || max_plies == 0 {
        return None;
    }
    let mut sim = pos_after.clone();
    let mut cap_role: Option<Role> = None;
    let mut cap_sq: Option<Square> = None;
    let mut simulated = 0usize;
    let mut last_was_capture = false;
    let mut extended = false;
    let mut opp_promos: [(Square, i32); 8] = [(Square::A1, 0); 8];
    let mut opp_promo_len = 0usize;

    for (idx, m) in after_pv.iter().enumerate() {
        if idx >= max_plies {
            if !extended && (last_was_capture || sim.is_check()) {
                extended = true;
            }
            if !extended || idx >= max_plies.saturating_add(2) {
                break;
            }
        }
        if !sim.is_legal(m) {
            break;
        }
        let is_opp = idx % 2 == 0;
        if stop_on_mover_sacrifice && !is_opp {
            // If `mover` initiates a fresh direct sacrifice on a later ply that the opponent
            // actually captures on the next ply, stop before it so its material drop is
            // attributed to that move rather than to `played`.
            let opp_captures_moved = after_pv
                .get(idx + 1)
                .is_some_and(|opp_m| opp_m.capture().is_some() && opp_m.to() == m.to());
            if opp_captures_moved && m.promotion().is_none() && m.role() != Role::King {
                let mut next_sim = sim.clone();
                next_sim.play_unchecked(m);
                let m_cap = m
                    .capture()
                    .map(|r| PIECE_VALUE[role_index(r)])
                    .unwrap_or(0);
                let m_see = see_square(next_sim.board(), m.to());
                if m_cap.saturating_add(m_see) <= -150 {
                    break;
                }
            }
        }
        let is_cap = m.capture().is_some();
        if is_opp {
            if let Some(r) = m.capture() {
                let rv = PIECE_VALUE[role_index(r)];
                if cap_role.is_none_or(|prev| rv > PIECE_VALUE[role_index(prev)]) {
                    cap_role = Some(r);
                    cap_sq = Some(m.to());
                }
            }
            if let Some(from) = m.from() {
                for entry in &mut opp_promos[..opp_promo_len] {
                    if entry.0 == from {
                        entry.0 = m.to();
                        break;
                    }
                }
            }
            if let Some(pr) = m.promotion() {
                if opp_promo_len < opp_promos.len() {
                    let bonus = PIECE_VALUE[role_index(pr)] - PIECE_VALUE[role_index(Role::Pawn)];
                    opp_promos[opp_promo_len] = (m.to(), bonus);
                    opp_promo_len += 1;
                }
            }
        } else {
            let m_to = m.to();
            let mut k = 0usize;
            while k < opp_promo_len {
                if opp_promos[k].0 == m_to {
                    opp_promo_len -= 1;
                    opp_promos[k] = opp_promos[opp_promo_len];
                } else {
                    k += 1;
                }
            }
        }
        sim.play_unchecked(m);
        simulated += 1;
        last_was_capture = is_cap;
    }

    if simulated == 0 {
        return None;
    }

    let promo_bonus_sum: i32 = opp_promos[..opp_promo_len].iter().map(|&(_, b)| b).sum();
    let diff = material(sim.board(), mover) - (material(sim.board(), mover.other()) - promo_bonus_sum);
    // If PV ends after an opponent move (odd ply count), it is `mover`'s turn in `sim`:
    // credit the best immediate legal static recapture available to `mover`.
    let adjusted_diff = if simulated % 2 == 1 {
        let mut seen = Bitboard::EMPTY;
        let mut best_recap = 0i32;
        for m in sim.legal_moves() {
            if m.capture().is_none() {
                continue;
            }
            let target = m.to();
            if seen.contains(target) {
                continue;
            }
            seen.add(target);
            let gain = -see_square(sim.board(), target);
            if gain > best_recap {
                best_recap = gain;
            }
        }
        diff + best_recap
    } else {
        diff
    };

    Some((base_diff - adjusted_diff, cap_role, cap_sq))
}

fn piece_has_safe_escape_in(pos_before: &Chess, sq: Square, legal_before: &[Move]) -> bool {
    for m in legal_before {
        if m.from() == Some(sq) && m.promotion().is_none() {
            let mut next = pos_before.clone();
            next.play_unchecked(m);
            let cap = m
                .capture()
                .map(|r| PIECE_VALUE[role_index(r)])
                .unwrap_or(0);
            let see = see_square(next.board(), m.to());
            if cap + see >= -50 {
                return true;
            }
        }
    }
    false
}

/// Counts safe escape moves for an enemy piece standing on `sq` in `pos` (where it is
/// that piece owner's turn to move). A move is considered safe if `cap + see >= -150`.
fn count_safe_escapes_in(pos: &Chess, sq: Square, legal: &[Move]) -> usize {
    let mut safe = 0usize;
    for m in legal {
        if m.from() == Some(sq) && m.promotion().is_none() {
            let mut next = pos.clone();
            next.play_unchecked(m);
            let cap = m
                .capture()
                .map(|r| PIECE_VALUE[role_index(r)])
                .unwrap_or(0);
            let see = see_square(next.board(), m.to());
            if cap + see >= -150 {
                safe += 1;
            }
        }
    }
    safe
}

/// Checks if a piece `role` at `sq` on `board` had any geometrically legal, unpinned, safe
/// destination (used when it isn't the piece owner's turn on `board_before`).
fn had_safe_escape_geometric(board: &Board, sq: Square, color: Color) -> bool {
    let Some(piece) = board.piece_at(sq) else {
        return false;
    };
    if piece.color != color {
        return false;
    }
    let occ = board.occupied();
    let attacks = board.attacks_from(sq) & !board.by_color(color);
    for dst in attacks {
        if is_pinned_to_king(board, sq, dst, color, occ) {
            continue;
        }
        let cap = board
            .piece_at(dst)
            .map(|p| PIECE_VALUE[role_index(p.role)])
            .unwrap_or(0);
        // Simulate moving piece to `dst` in isolation to evaluate static exchange on `dst`.
        let mut b = board.clone();
        b.discard_piece_at(sq);
        b.set_piece_at(dst, piece);
        let see = see_square(&b, dst);
        if cap + see >= -150 {
            return true;
        }
    }
    false
}

/// Returns true if moving to `to` interferes with an enemy sliding piece's ray, cutting off
/// defense to another enemy non-pawn piece (now attacked by `mover`) or a mating zone square.
fn detect_interference(
    pos_before: &Chess,
    board_after: &Board,
    to: Square,
    mover: Color,
) -> bool {
    if pos_before.is_check() {
        return false;
    }
    let opp = mover.other();
    let board_before = pos_before.board();
    let occ_after = board_after.occupied();
    let opp_sliders = (board_before.bishops() | board_before.rooks() | board_before.queens())
        & board_before.by_color(opp);
    let opp_king = board_after.king_of(opp);
    let king_zone = opp_king
        .map(|k| board_after.attacks_from(k))
        .unwrap_or(Bitboard::EMPTY);

    for s_sq in opp_sliders {
        if s_sq == to {
            continue;
        }
        let Some(p_before) = board_before.piece_at(s_sq) else {
            continue;
        };
        if board_after.piece_at(s_sq) != Some(p_before) {
            continue;
        }
        let before_reach = board_before.attacks_from(s_sq);
        if !before_reach.contains(to) {
            continue;
        }
        let after_reach = board_after.attacks_from(s_sq);
        let cut = before_reach & !after_reach;
        let cut_pieces = cut & board_after.by_color(opp) & !board_after.pawns() & !board_after.kings();
        for t_sq in cut_pieces {
            let attacked_by_mover =
                (board_after.attacks_to(t_sq, mover, occ_after) & board_after.by_color(mover)).any();
            let undefended =
                (board_after.attacks_to(t_sq, opp, occ_after) & board_after.by_color(opp)).is_empty();
            if attacked_by_mover || undefended {
                return true;
            }
        }
        let cut_king_zone = cut & king_zone;
        for kz in cut_king_zone {
            if (board_after.attacks_to(kz, mover, occ_after) & board_after.by_color(mover)).any() {
                return true;
            }
        }
    }
    false
}

/// Returns true if moving away from `from_sq` clears a line for a friendly sliding piece
/// to shoot through `from_sq` at the enemy king, queen/rook, or (for non-pawn pieces) enemy king zone.
fn detect_clearance(
    board_before: &Board,
    board_after: &Board,
    from_sq: Square,
    to: Square,
    mover: Color,
    played_role: Role,
) -> bool {
    let opp = mover.other();
    let friendly_sliders = (board_after.bishops() | board_after.rooks() | board_after.queens())
        & board_after.by_color(mover);
    let opp_targets = (board_after.queens() | board_after.rooks() | board_after.kings())
        & board_after.by_color(opp);
    let opp_king = board_after.king_of(opp);
    let king_zone = opp_king
        .map(|k| board_after.attacks_from(k))
        .unwrap_or(Bitboard::EMPTY);

    for s_sq in friendly_sliders {
        if s_sq == from_sq || s_sq == to {
            continue;
        }
        let Some(p_before) = board_before.piece_at(s_sq) else {
            continue;
        };
        if board_after.piece_at(s_sq) != Some(p_before) {
            continue;
        }
        let before_reach = board_before.attacks_from(s_sq);
        let after_reach = board_after.attacks_from(s_sq);
        if !after_reach.contains(from_sq) {
            continue;
        }
        let newly_opened = after_reach & !before_reach;
        let hits_target = (newly_opened & opp_targets).any();
        let hits_king_zone = played_role != Role::Pawn && (newly_opened & king_zone).any();
        if hits_target || hits_king_zone {
            return true;
        }
    }
    false
}

/// Checks the PV immediately after `played` for Deflection (luring an enemy defender off
/// guarding a target exploited on `m1`) or Decoy (luring enemy King/Queen/major onto `to`
/// where `m1` forks, pins, checks, or mates it).
fn detect_deflection_or_decoy(
    pos_after: &Chess,
    played: &Move,
    mover: Color,
    after_pv: &[Move],
) -> Option<SacrificeMotif> {
    let m0 = after_pv.first()?;
    let m1 = after_pv.get(1)?;
    if !pos_after.is_legal(m0) {
        return None;
    }
    let opp = mover.other();
    let board_after = pos_after.board();
    let def_from = m0.from()?;
    let def_to = m0.to();
    let opp_piece = board_after.piece_at(def_from)?;
    if opp_piece.color != opp {
        return None;
    }

    let mut pos_m0 = pos_after.clone();
    pos_m0.play_unchecked(m0);
    if !pos_m0.is_legal(m1) {
        return None;
    }
    let board_m0 = pos_m0.board();
    let guarded_before = board_after.attacks_from(def_from);
    let guarded_after = board_m0.attacks_from(def_to);
    let lost_guards = guarded_before & !guarded_after;

    let mut pos_m1 = pos_m0.clone();
    pos_m1.play_unchecked(m1);
    let m1_to = m1.to();

    // Decoy Fork: `m0` lures an enemy King, Queen, or Rook onto `played.to()` (`def_to`),
    // and `m1` immediately forks `def_to` and another valuable/vulnerable enemy piece using
    // a Pawn, Knight, or Bishop (or any piece forking King + Queen/Rook/minor).
    if def_to == played.to()
        && matches!(opp_piece.role, Role::King | Role::Queen | Role::Rook)
    {
        if let Some(forker) = pos_m1.board().piece_at(m1_to) {
            if forker.color == mover
                && matches!(forker.role, Role::Pawn | Role::Knight | Role::Bishop)
            {
                let board_m1 = pos_m1.board();
                let occ_m1 = board_m1.occupied();
                let m1_attacks = board_m1.attacks_from(m1_to);
                let hits_lured = m1_attacks.contains(def_to);
                if hits_lured {
                    let forker_val = PIECE_VALUE[role_index(forker.role)];
                    let opp_non_pawn = board_m1.by_color(opp)
                        & !board_m1.pawns()
                        & !Bitboard::from_square(def_to);
                    let forks_valuable_other = (m1_attacks & opp_non_pawn).into_iter().any(|tsq| {
                        let Some(tp) = board_m1.piece_at(tsq) else {
                            return false;
                        };
                        match tp.role {
                            Role::King | Role::Queen | Role::Rook => true,
                            Role::Bishop | Role::Knight => {
                                let tv = PIECE_VALUE[role_index(tp.role)];
                                let undefended =
                                    (board_m1.attacks_to(tsq, opp, occ_m1) & board_m1.by_color(opp))
                                        .is_empty();
                                tv > forker_val + 100 || undefended || see_square(board_m1, tsq) <= -150
                            }
                            Role::Pawn => false,
                        }
                    });
                    let forker_not_hanging = pos_m1.is_check()
                        || see_square(board_m1, m1_to) > -forker_val;
                    if forks_valuable_other && forker_not_hanging {
                        return Some(SacrificeMotif::DecoyFork);
                    }
                }
            }
        }
    }

    // Deflection: `m0` abandoned guarding `m1_to` (or an attacked enemy piece / mating square
    // around the enemy king) and `m1` immediately exploits it.
    let opp_king_zone = board_m0
        .king_of(opp)
        .map(|k| board_m0.attacks_from(k) | Bitboard::from_square(k))
        .unwrap_or(Bitboard::EMPTY);
    if def_to == played.to() || m0.capture().is_some() {
        let deflected_target_piece = (lost_guards
            & (board_m0.by_color(opp) & !board_m0.pawns())
            & Bitboard::from_square(m1_to))
        .any();
        let deflected_king_defense =
            pos_m1.is_check() && (lost_guards & opp_king_zone).any() && opp_piece.role != Role::King;
        let deflected_square_exploited =
            lost_guards.contains(m1_to) && (m1.capture().is_some() || pos_m1.is_check());
        if deflected_target_piece || deflected_king_defense || deflected_square_exploited {
            return Some(SacrificeMotif::Deflection);
        }
    }

    // Decoy / Attraction: `m0` lured the enemy piece (especially King/Queen/Rook) onto `def_to`
    // and `m1` delivers check/mate against the lured King or forks/attacks the lured piece.
    if def_to == played.to() {
        if opp_piece.role == Role::King && (pos_m1.is_check() || pos_m1.is_checkmate()) {
            return Some(SacrificeMotif::Decoy);
        }
        if matches!(opp_piece.role, Role::Queen | Role::Rook | Role::Bishop | Role::Knight) {
            let m1_attacks = pos_m1.board().attacks_from(m1_to);
            let hits_lured = m1_attacks.contains(def_to);
            let high_targets = (pos_m1.board().kings()
                | pos_m1.board().queens()
                | pos_m1.board().rooks())
                & pos_m1.board().by_color(opp)
                & !Bitboard::from_square(def_to);
            let forks_other = (m1_attacks & high_targets).any() || pos_m1.is_check();
            if hits_lured && forks_other {
                return Some(SacrificeMotif::Decoy);
            }
        }
    }

    None
}

fn classify_motif(
    pos_before: &Chess,
    pos_after: &Chess,
    played: &Move,
    after_pv: &[Move],
    role: Role,
) -> Option<SacrificeMotif> {
    let mover = pos_before.turn();
    if let Some(m) = detect_deflection_or_decoy(pos_after, played, mover, after_pv) {
        return Some(m);
    }
    if detect_interference(pos_before, pos_after.board(), played.to(), mover) {
        return Some(SacrificeMotif::Interference);
    }
    if let Some(from_sq) = played.from() {
        if detect_clearance(
            pos_before.board(),
            pos_after.board(),
            from_sq,
            played.to(),
            mover,
            played.role(),
        ) {
            return Some(SacrificeMotif::Clearance);
        }
    }
    if role == Role::Pawn {
        return Some(SacrificeMotif::PawnSacrifice);
    }
    None
}

/// Detects quiet (non-material-sacrificing) Brilliant ideas:
/// - `Underpromotion`: knight/rook/bishop underpromotion when uniquely sharp.
/// - `QuietMate`: a quiet non-capture, non-check move that is uniquely forcing checkmate.
/// - `PoisonedPiece`: Queen/Rook move onto a square attacked by a cheaper pinned enemy piece.
/// - `TrappedPiece`: traps an attacked enemy Queen or Rook so it drops to 0 safe escape squares.
pub fn detect_quiet_brilliant(
    pos_before: &Chess,
    pos_after: &Chess,
    played: &Move,
    forces_mate: bool,
    sharpness: f64,
) -> Option<SacrificeMotif> {
    let legal_after = pos_after.legal_moves();
    detect_quiet_brilliant_with_moves(
        pos_before,
        pos_after,
        played,
        forces_mate,
        sharpness,
        &legal_after,
    )
}

pub fn detect_quiet_brilliant_with_moves(
    pos_before: &Chess,
    pos_after: &Chess,
    played: &Move,
    forces_mate: bool,
    sharpness: f64,
    legal_after: &[Move],
) -> Option<SacrificeMotif> {
    // 1. Tactical underpromotion (e.g. Saavedra c8=R! or knight fork e8=N+!).
    if matches!(played.promotion(), Some(Role::Knight | Role::Rook | Role::Bishop))
        && sharpness >= 12.0
    {
        return Some(SacrificeMotif::Underpromotion);
    }

    if played.capture().is_some()
        || played.promotion().is_some()
        || played.role() == Role::King
        || pos_before.is_check()
        || pos_after.is_check()
    {
        return None;
    }

    // 2. Quiet forced mate (non-capture, non-check, uniquely mating move).
    if forces_mate && sharpness >= 18.0 {
        return Some(SacrificeMotif::QuietMate);
    }

    // 3. Attacks on pieces pinned to the enemy King or Queen are never counted as Brilliant.
    let mover = pos_before.turn();
    let opp = mover.other();
    let board_after = pos_after.board();
    let occ_after = board_after.occupied();

    // 4. Quietly trapping an enemy Queen or Rook (0 safe escapes after; >= 1 safe escape before;
    //    must actually be attacked with negative SEE — never an unattacked corner rook or a
    //    piece pinned to King/Queen).
    if sharpness >= 10.0 {
        let board_before = pos_before.board();
        let targets = (board_after.queens() | board_after.rooks()) & board_after.by_color(opp);
        for esq in targets {
            if is_pinned_to_king_or_queen(board_after, esq, esq, opp, occ_after) {
                continue;
            }
            let attacked_after =
                (board_after.attacks_to(esq, mover, occ_after) & board_after.by_color(mover)).any();
            let see_after = see_square(board_after, esq);
            if see_after > -200 && !(attacked_after && see_after < 0) {
                continue;
            }
            let trapped_now = count_safe_escapes_in(pos_after, esq, legal_after) == 0;
            let was_free = had_safe_escape_geometric(board_before, esq, opp);
            if trapped_now && was_free {
                return Some(SacrificeMotif::TrappedPiece);
            }
        }
    }

    None
}

/// Returns true if `played` delivers stalemate directly, offers a poisoned piece on
/// its landing square whose capture immediately causes stalemate, or reaches stalemate within
/// the first 8 legal plies of `after_pv`.
pub fn sacrifice_leads_to_stalemate(
    pos_after: &Chess,
    played: &Move,
    after_pv: &[Move],
) -> bool {
    let legal_after = pos_after.legal_moves();
    sacrifice_leads_to_stalemate_with_moves(pos_after, played, after_pv, &legal_after)
}

pub fn sacrifice_leads_to_stalemate_with_moves(
    pos_after: &Chess,
    played: &Move,
    after_pv: &[Move],
    legal_after: &[Move],
) -> bool {
    if pos_after.is_stalemate() {
        return true;
    }
    let landing = match played {
        Move::Castle { king, rook } => {
            let file = if rook.file() > king.file() {
                shakmaty::File::F
            } else {
                shakmaty::File::D
            };
            Square::from_coords(file, king.rank())
        }
        _ => played.to(),
    };
    for m in legal_after {
        if m.to() == landing {
            let mut next = pos_after.clone();
            next.play_unchecked(m);
            if next.is_stalemate() {
                return true;
            }
        }
    }
    let mut sim = pos_after.clone();
    for m in after_pv.iter().take(8) {
        if !sim.is_legal(m) {
            break;
        }
        sim.play_unchecked(m);
        if sim.is_stalemate() {
            return true;
        }
    }
    false
}

/// Returns true if the opponent (if given the move in `pos_before`) had an immediate mate in 1.
pub fn opp_had_mate_in_one(pos_before: &Chess) -> bool {
    let mut setup = pos_before.clone().into_setup(EnPassantMode::Legal);
    setup.turn = pos_before.turn().other();
    setup.ep_square = None;
    let Ok(flipped) = Chess::from_setup(setup, CastlingMode::Standard) else {
        return false;
    };
    for m in flipped.legal_moves() {
        let mut next = flipped.clone();
        next.play_unchecked(&m);
        if next.is_checkmate() {
            return true;
        }
    }
    false
}

/// Returns true if `played` saved another friendly piece of equal or greater value than `sq_val`
/// from a hanging state (`see_before <= -150` improving by `> 150`).
fn saved_equal_or_bigger_piece(
    board_before: &Board,
    board_after: &Board,
    mover: Color,
    exclude_sq: Square,
    to: Square,
    sq_val: i32,
) -> bool {
    let ours_after = board_after.by_color(mover) & !board_after.kings() & !board_after.pawns();
    for other_sq in ours_after {
        if other_sq == exclude_sq || other_sq == to {
            continue;
        }
        let Some(p_after) = board_after.piece_at(other_sq) else {
            continue;
        };
        if board_before.piece_at(other_sq) != Some(p_after) {
            continue;
        }
        if PIECE_VALUE[role_index(p_after.role)] < sq_val {
            continue;
        }
        let see_b = see_square(board_before, other_sq);
        if see_b <= -150 && see_square(board_after, other_sq) > see_b + 150 {
            return true;
        }
    }
    false
}

/// Returns true when the piece at `to` (moved by `mover`) pins an enemy Queen to the
/// enemy King, is undefended by `mover`, and that pinned Queen can legally capture it.
pub fn is_undefended_pin_capturable_by_queen(
    board_after: &Board,
    to: Square,
    mover: Color,
    legal_after: &[Move],
) -> bool {
    let Some(piece) = board_after.piece_at(to) else {
        return false;
    };
    if piece.color != mover || !matches!(piece.role, Role::Rook | Role::Bishop | Role::Queen) {
        return false;
    }
    let opp = mover.other();
    let Some(enemy_king_sq) = board_after.king_of(opp) else {
        return false;
    };
    let occ = board_after.occupied();
    let defended = (board_after.attacks_to(to, mover, occ) & board_after.by_color(mover)).any();
    if defended {
        return false;
    }
    let to_bb = Bitboard::from_square(to);
    for m in legal_after {
        if m.to() != to || m.role() != Role::Queen {
            continue;
        }
        let Some(q_sq) = m.from() else {
            continue;
        };
        if q_sq == enemy_king_sq {
            continue;
        }
        let occ_without_q = occ & !Bitboard::from_square(q_sq);
        let hits_before = board_after.attacks_to(enemy_king_sq, mover, occ) & to_bb;
        let hits_without_q = board_after.attacks_to(enemy_king_sq, mover, occ_without_q) & to_bb;
        if hits_before.is_empty() && hits_without_q.any() {
            return true;
        }
    }
    false
}

/// Detect whether `played` truly sacrifices material net of what it just captured
/// (e.g. taking a rook with a knight is a net gain, NOT a sacrifice; equal trades
/// that recapture on the next ply are NOT sacrifices; promotions are not flagged
/// as direct destination sacrifices).
pub fn detect_sacrifice(
    pos_before: &Chess,
    pos_after: &Chess,
    played: &Move,
    after_pv: &[Move],
) -> Option<SacrificeInfo> {
    let legal_before = pos_before.legal_moves();
    let legal_after = pos_after.legal_moves();
    detect_sacrifice_with_moves(
        pos_before,
        pos_after,
        played,
        after_pv,
        &legal_before,
        &legal_after,
    )
}

pub fn detect_sacrifice_with_moves(
    pos_before: &Chess,
    pos_after: &Chess,
    played: &Move,
    after_pv: &[Move],
    legal_before: &[Move],
    legal_after: &[Move],
) -> Option<SacrificeInfo> {
    let mover = pos_before.turn();
    let opp = mover.other();
    let board_before = pos_before.board();
    let board_after = pos_after.board();
    let captured_val = played
        .capture()
        .map(|r| PIECE_VALUE[role_index(r)])
        .unwrap_or(0);
    let base_diff = material(board_before, mover) - material(board_before, opp);

    let mut best: Option<SacrificeInfo> = None;
    let mut rejected_desperado = false;
    let mut rejected_forced_defense = false;
    let mut rejected_undefended_pin = false;
    let mut consider = |cand: SacrificeInfo| {
        if best
            .as_ref()
            .map(|b| cand.value_lost > b.value_lost)
            .unwrap_or(true)
        {
            best = Some(cand);
        }
    };

    // 1. Direct net sacrifice on the destination square of the moved piece.
    //    Guard against promotions and king moves being falsely flagged as direct sacrifices.
    let to = played.to();
    if played.promotion().is_none() && played.role() != Role::King {
        if let Some(piece) = board_after.piece_at(to) {
            if piece.color == mover
                && piece.role != Role::King
                && legal_after.iter().any(|m| m.to() == to)
            {
                let see = see_square(board_after, to); // <= 0
                let net = captured_val + see;
                let moved_val = PIECE_VALUE[role_index(piece.role)];
                let exchange_sac_for_pawn =
                    piece.role == Role::Rook && captured_val >= 300 && net <= -60 && see <= -400;
                let direct_motif = if net <= -100 {
                    classify_motif(pos_before, pos_after, played, after_pv, piece.role)
                } else {
                    None
                };
                // Allow genuine tactical pawn sacrifices (check, clearance, interference, deflection, decoy).
                let tactical_pawn_sac = piece.role == Role::Pawn
                    && captured_val == 0
                    && net <= -100
                    && (pos_after.is_check()
                        || matches!(
                            direct_motif,
                            Some(
                                SacrificeMotif::Clearance
                                    | SacrificeMotif::Interference
                                    | SacrificeMotif::Deflection
                                    | SacrificeMotif::Decoy
                                    | SacrificeMotif::DecoyFork
                            )
                        ));
                if net <= -150
                    || (net <= -100 && see <= -220)
                    || exchange_sac_for_pawn
                    || tactical_pawn_sac
                {
                    let see_from_before = played
                        .from()
                        .map(|fsq| see_square(board_before, fsq))
                        .unwrap_or(0);
                    let has_tactical_direct_motif = matches!(
                        direct_motif,
                        Some(
                            SacrificeMotif::Deflection
                                | SacrificeMotif::Decoy
                                | SacrificeMotif::DecoyFork
                                | SacrificeMotif::Interference
                                | SacrificeMotif::Clearance
                        )
                    );
                    // Reject when opponent accepts on `to` and a 2-ply refutation wins back
                    // virtually ALL material (even on checks, unless it is a genuine tactical
                    // motif by a piece that wasn't already hanging).
                    let opp_accepts_on_to = after_pv.first().is_some_and(|m| m.to() == to);
                    let negated_by_pv = if opp_accepts_on_to {
                        pv_material_drop(pos_after, mover, base_diff, after_pv, 2)
                            .map(|(drop, _, _)| {
                                drop < 50 && !(has_tactical_direct_motif && see_from_before > -150)
                            })
                            .unwrap_or(false)
                    } else {
                        false
                    };
                    // Reject when `played` itself opens/creates an immediate attack on a
                    // bigger/undefended/losing enemy piece and either no PV confirms the sacrifice
                    // (with another piece besides `to` sustaining the threat), or the opponent
                    // declines by moving that exact newly threatened piece.
                    let occ_before = board_before.occupied();
                    let occ_after = board_after.occupied();
                    let is_newly_threatened = |esq: Square| {
                        if let Some(ep) = board_after.piece_at(esq) {
                            let eval_v = PIECE_VALUE[role_index(ep.role)];
                            if eval_v >= moved_val {
                                let attacked_after =
                                    (board_after.attacks_to(esq, mover, occ_after)
                                        & board_after.by_color(mover))
                                    .any();
                                let attacked_before =
                                    (board_before.attacks_to(esq, mover, occ_before)
                                        & board_before.by_color(mover))
                                    .any();
                                let is_undefended = (board_after
                                    .attacks_to(esq, opp, occ_after)
                                    & board_after.by_color(opp))
                                .is_empty();
                                let see_esq = see_square(board_after, esq);
                                return attacked_after
                                    && !attacked_before
                                    && (is_undefended
                                        || eval_v > moved_val + 150
                                        || see_esq <= -(moved_val - 100));
                            }
                        }
                        false
                    };
                    let threatens_bigger_piece = if after_pv.is_empty() {
                        (board_after.by_color(opp)
                            & !board_after.kings()
                            & !board_after.pawns())
                        .into_iter()
                        .any(|esq| {
                            is_newly_threatened(esq)
                                && (board_after.attacks_to(esq, mover, occ_after)
                                    & board_after.by_color(mover)
                                    & !Bitboard::from_square(to))
                                .any()
                        })
                    } else if !opp_accepts_on_to {
                        after_pv[0]
                            .from()
                            .filter(|&esq| {
                                board_after
                                    .piece_at(esq)
                                    .is_some_and(|ep| {
                                        ep.color == opp
                                            && ep.role != Role::King
                                            && ep.role != Role::Pawn
                                    })
                            })
                            .is_some_and(is_newly_threatened)
                    } else {
                        false
                    };
                    // Desperado guard: a trapped piece with no safe escape reducing its loss
                    // (including with check unless it executes a deflection/decoy fork),
                    // capturing while deep and trapped, or kamikazing without a motif.
                    let is_desperado = piece.role != Role::Pawn
                        && played.from().is_some_and(|from_sq| {
                            let has_escape =
                                piece_has_safe_escape_in(pos_before, from_sq, legal_before);
                            let doomed_mitigation = see_from_before <= -150
                                && !has_escape
                                && captured_val > 0
                                && net > see_from_before;
                            let doomed_check_desperado = doomed_mitigation
                                && (!pos_after.is_check()
                                    || !matches!(
                                        direct_motif,
                                        Some(SacrificeMotif::Deflection | SacrificeMotif::DecoyFork)
                                    ));
                            let trapped_deep_capture = !has_escape
                                && captured_val > 0
                                && !pos_after.is_check()
                                && mover.relative_rank(from_sq.rank()) >= Rank::Sixth
                                && direct_motif.is_none();
                            let doomed_kamikaze = see_from_before <= -200
                                && !has_escape
                                && captured_val == 0
                                && !pos_after.is_check()
                                && direct_motif.is_none();
                            doomed_check_desperado || trapped_deep_capture || doomed_kamikaze
                        });
                    if is_desperado {
                        rejected_desperado = true;
                    }
                    let undefended_pin_eaten_by_queen =
                        is_undefended_pin_capturable_by_queen(board_after, to, mover, legal_after);
                    if undefended_pin_eaten_by_queen {
                        rejected_undefended_pin = true;
                    }
                    if !negated_by_pv
                        && !threatens_bigger_piece
                        && !is_desperado
                        && !undefended_pin_eaten_by_queen
                    {
                        // Do not count attacking/offering a piece when the only recapturers on `to`
                        // are pinned to the enemy King or Queen (relative/absolute pin).
                        let occ_after_pin = board_after.occupied();
                        let legal_to_attackers = legal_after
                            .iter()
                            .filter(|m| m.to() == to)
                            .filter_map(|m| m.from())
                            .collect::<Vec<_>>();
                        let all_attackers_pinned_to_kq = !legal_to_attackers.is_empty()
                            && legal_to_attackers.iter().all(|&att_sq| {
                                is_pinned_to_king_or_queen(board_after, att_sq, to, opp, occ_after_pin)
                            });
                        if !all_attackers_pinned_to_kq {
                            let value_lost = -net;
                            let motif = direct_motif.or_else(|| {
                                classify_motif(pos_before, pos_after, played, after_pv, piece.role)
                            });
                            consider(SacrificeInfo {
                                role: piece.role,
                                value_lost,
                                is_exchange_sac: is_exchange_sacrifice(piece.role, value_lost)
                                    || exchange_sac_for_pawn,
                                motif,
                                sac_square: Some(to),
                                is_indirect: false,
                            });
                        }
                    }
                }
            }
        }
    }

    // 2. Indirect / ignored-attack sacrifice: another major/minor piece of ours
    //    is left en prise (`see_after <= -250`) and net material stays dropped `>= 150`.
    let moved_val_for_escape = PIECE_VALUE[role_index(played.role())];
    let moved_escaped_threat = if let Some(from_sq) = played.from() {
        let see_from_before = see_square(board_before, from_sq);
        let see_to_after = see_square(board_after, to);
        see_from_before <= -150 && see_to_after > see_from_before + 100
    } else {
        false
    };

    let ours = board_after.by_color(mover);
    let theirs = board_after.by_color(opp);
    let occ_after = board_after.occupied();
    let mut opp_mate1_cache: Option<bool> = None;

    for sq in ours & !board_after.kings() & !board_after.pawns() {
        if sq == to {
            continue;
        }
        if !legal_after.iter().any(|m| m.to() == sq) {
            continue;
        }
        let see_after = see_square_no_kq_pins(board_after, sq);
        if see_after > -250 {
            continue;
        }
        let net = captured_val + see_after;
        if net > -150 {
            continue;
        }
        let Some(p) = board_after.piece_at(sq) else {
            continue;
        };
        if p.role == Role::King {
            continue;
        }
        let sq_val = PIECE_VALUE[role_index(p.role)];
        let see_before = board_before
            .piece_at(sq)
            .filter(|bp| bp.color == mover)
            .map(|_| see_square(board_before, sq))
            .unwrap_or(0);
        // Escaping an attack on a smaller piece (e.g. Torre's `25. Bf6!!` uncovering `Qh5`)
        // must not hide a real indirect sacrifice of a much bigger piece.
        let escaped_equal_or_bigger = moved_escaped_threat && sq_val <= moved_val_for_escape + 200;
        let newly_hung = !escaped_equal_or_bigger && see_after < see_before - 100;
        let ignored_attack = !pos_before.is_check()
            && !escaped_equal_or_bigger
            && (see_before > -200 || piece_has_safe_escape_in(pos_before, sq, legal_before));
        if !newly_hung && !ignored_attack {
            continue;
        }
        // Reject when the move was forced to defend an equal/bigger hanging piece or stop mate in 1.
        if saved_equal_or_bigger_piece(board_before, board_after, mover, sq, to, sq_val) {
            rejected_forced_defense = true;
            continue;
        }
        if !pos_before.is_check() {
            let had_mate1 = *opp_mate1_cache.get_or_insert_with(|| opp_had_mate_in_one(pos_before));
            if had_mate1 {
                rejected_forced_defense = true;
                continue;
            }
        }

        // Verify net material stays dropped >= 150 after recaptures or counter-threats.
        let effective_loss = if after_pv.first().map(|m| m.to() == sq).unwrap_or(false) {
            match pv_material_drop(pos_after, mover, base_diff, after_pv, 2) {
                Some((drop, _, _)) if drop >= 150 => drop,
                Some(_) => continue,
                None => -net,
            }
        } else {
            // Opponent declined (or no PV provided): reject mutual counter-attacks where an
            // enemy piece not attacking `sq` is hanging to another of our pieces for equal value.
            let attacker_sq = least_valuable_attacker_legal(
                board_after,
                board_after.attacks_to(sq, opp, occ_after) & occ_after,
                opp,
                sq,
                occ_after,
            )
            .map(|(s, _)| s);
            let mut best_opp_hang = 0i32; // <= 0
            for opp_sq in theirs & !board_after.kings() & !board_after.pawns() {
                if Some(opp_sq) == attacker_sq {
                    continue;
                }
                let our_other_attackers =
                    board_after.attacks_to(opp_sq, mover, occ_after) & !Bitboard::from_square(sq);
                if our_other_attackers.is_empty() {
                    continue;
                }
                let opp_see = see_square(board_after, opp_sq);
                if opp_see < best_opp_hang {
                    best_opp_hang = opp_see;
                }
            }
            let eff_net = net - best_opp_hang;
            if eff_net > -150 {
                continue;
            }
            -eff_net
        };

        let motif = classify_motif(pos_before, pos_after, played, after_pv, p.role);
        consider(SacrificeInfo {
            role: p.role,
            value_lost: effective_loss,
            is_exchange_sac: is_exchange_sacrifice(p.role, effective_loss),
            motif,
            sac_square: Some(sq),
            is_indirect: true,
        });
    }

    if best.is_some() {
        return best;
    }

    // 3. Longer-horizon PV net material drop check compared to BEFORE our move.
    //    Skip completely when already in check (forced check escapes losing pawns over the next
    //    plies are NOT voluntary sacrifices; direct blocking interpositions on `to` are handled
    //    by Step 1). Checks up to 6 plies and also catches quiet-reply sacrifices when `played`
    //    itself creates tension/attack or leaves the moved piece under negative SEE.
    if !pos_before.is_check() {
        if let Some(m0) = after_pv.first() {
            if pos_after.is_legal(m0) {
                let mut after_m0 = pos_after.clone();
                after_m0.play_unchecked(m0);
                let unavoidable_fork_or_check_loss =
                    m0.capture().is_some() && m0.to() != to && moved_escaped_threat;
                let trapped_piece_captured = m0.capture().is_some()
                    && m0.to() != to
                    && board_before
                        .piece_at(m0.to())
                        .is_some_and(|p| p.color == mover && p.role != Role::Pawn && p.role != Role::King)
                    && see_square(board_before, m0.to()) <= -200
                    && !piece_has_safe_escape_in(pos_before, m0.to(), legal_before);
                let immediate_forcing = m0.capture().is_some() || after_m0.is_check();
                let quiet_reply_forcing_later = if !immediate_forcing {
                    let played_creates_tension = pos_after.is_check()
                        || (played.role() != Role::King && see_square(board_after, to) < 0)
                        || played.from().is_some_and(|fsq| {
                            detect_clearance(
                                board_before,
                                board_after,
                                fsq,
                                to,
                                mover,
                                played.role(),
                            )
                        })
                        || detect_interference(pos_before, board_after, to, mover);
                    if played_creates_tension {
                        let mut sim = after_m0.clone();
                        let mut saw_forcing = false;
                        for m in after_pv.iter().skip(1).take(3) {
                            if !sim.is_legal(m) {
                                break;
                            }
                            let is_cap = m.capture().is_some();
                            sim.play_unchecked(m);
                            if is_cap || sim.is_check() {
                                saw_forcing = true;
                                break;
                            }
                        }
                        saw_forcing
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !rejected_desperado
                    && !rejected_forced_defense
                    && !rejected_undefended_pin
                    && !unavoidable_fork_or_check_loss
                    && !trapped_piece_captured
                    && (immediate_forcing || quiet_reply_forcing_later)
                {
                    if let Some((drop, cap_role, cap_sq)) =
                        pv_material_drop_causal(pos_after, mover, base_diff, after_pv, 6)
                    {
                        let causally_owned = cap_sq.is_some_and(|sq| {
                            (m0.capture().is_some() && m0.to() == sq)
                                || (board_after
                                    .piece_at(sq)
                                    .is_some_and(|p| p.color == mover)
                                    && legal_after.iter().any(|lm| lm.to() == sq))
                        });
                        if !causally_owned {
                            return None;
                        }
                        let min_drop = if quiet_reply_forcing_later {
                            250
                        } else if played.role() == Role::Pawn {
                            200
                        } else {
                            150
                        };
                        if drop >= min_drop {
                            let role = match cap_role {
                                Some(r) if r != Role::Pawn && r != Role::King => r,
                                Some(Role::Pawn) if drop >= 200 => Role::Pawn,
                                _ => return None,
                            };
                            let motif = classify_motif(pos_before, pos_after, played, after_pv, role);
                            return Some(SacrificeInfo {
                                role,
                                value_lost: drop,
                                is_exchange_sac: is_exchange_sacrifice(role, drop),
                                motif,
                                sac_square: cap_sq,
                                is_indirect: true,
                            });
                        }
                    }
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::fen::Fen;
    use shakmaty::san::San;
    use shakmaty::CastlingMode;

    fn parse_pos(fen: &str) -> Chess {
        Fen::from_ascii(fen.as_bytes())
            .unwrap()
            .into_position(CastlingMode::Standard)
            .unwrap()
    }

    fn play_san(pos: &Chess, san: &str) -> (Move, Chess) {
        let mv = San::from_ascii(san.as_bytes())
            .unwrap_or_else(|e| panic!("bad san '{san}': {e:?}"))
            .to_move(pos)
            .unwrap_or_else(|e| panic!("illegal san '{san}': {e:?}"));
        let mut next = pos.clone();
        next.play_unchecked(&mv);
        (mv, next)
    }

    fn parse_pv(start: &Chess, sans: &[&str]) -> Vec<Move> {
        let mut p = start.clone();
        let mut out = Vec::new();
        for s in sans {
            let (m, next) = play_san(&p, s);
            out.push(m);
            p = next;
        }
        out
    }

    #[test]
    fn greek_gift_detected_with_pv() {
        let pos = parse_pos("r1bq1rk1/pppn1ppp/4pn2/3p4/1b1P4/2NBPN2/PP3PPP/R1BQK2R w KQ - 2 7");
        let (mv, after) = play_san(&pos, "Bxh7+");
        let pv = parse_pv(&after, &["Kxh7", "Ng5+", "Kg8", "Qh5"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv).expect("Greek Gift must be detected");
        assert_eq!(sac.role, Role::Bishop);
        assert!(!sac.is_exchange_sac);
        assert!(sac.value_lost >= 200);
    }

    #[test]
    fn queen_sacrifice_detected() {
        // Morphy's Opera Game: 16. Qb8+! Nxb8 17. Rd8#
        let pos = parse_pos("4kb1r/p2n1ppp/4q3/4p1B1/4P3/1Q6/PPP2PPP/2KR4 w k - 1 16");
        let (mv, after) = play_san(&pos, "Qb8+");
        let pv = parse_pv(&after, &["Nxb8", "Rd8#"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv).expect("Queen sac Qb8+ must be detected");
        assert_eq!(sac.role, Role::Queen);
        assert!(!sac.is_exchange_sac);
        assert!(sac.value_lost >= 900);
    }

    #[test]
    fn exchange_sacrifice_detected() {
        // White Rook on c1 takes Black Knight on c3 defended by Black pawn on b4 -> exchange sac!
        let pos = parse_pos("6k1/5ppp/8/8/1p6/2n5/5PPP/2R3K1 w - - 0 1");
        let (mv, after) = play_san(&pos, "Rxc3");
        let pv = parse_pv(&after, &["bxc3", "Kf1"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv).expect("Exchange sac must be detected");
        assert_eq!(sac.role, Role::Rook);
        assert!(sac.is_exchange_sac, "Rxc3 for a knight should set is_exchange_sac");
        assert_eq!(sac.value_lost, 180);
    }

    #[test]
    fn equal_trade_nxd5_nxd5_exd5_is_not_sacrifice() {
        // White Nxd5 taking a Black knight/pawn? Knight on c3 takes Black pawn/knight on d5,
        // Black recaptures Nxd5, White recaptures exd5.
        let pos = parse_pos("4k3/8/5n2/3n4/4P3/2N5/8/4K3 w - - 0 1");
        let (mv, after) = play_san(&pos, "Nxd5");
        let pv = parse_pv(&after, &["Nxd5", "exd5"]);
        assert!(
            detect_sacrifice(&pos, &after, &mv, &pv).is_none(),
            "Equal trade Nxd5 Nxd5 exd5 must NOT be flagged as a sacrifice"
        );
    }

    #[test]
    fn equal_trade_in_pv_bxc3_bxc3_is_not_sacrifice() {
        // White plays Nf3; opponent trades Bxc3 and White recaptures bxc3.
        let pos = parse_pos("r1bqk2r/pppp1ppp/2n2n2/4p3/1b2P3/2N5/PPPP1PPP/R1BQKBNR w KQkq - 4 4");
        let (mv, after) = play_san(&pos, "Nf3");
        let pv = parse_pv(&after, &["Bxc3", "bxc3"]);
        assert!(
            detect_sacrifice(&pos, &after, &mv, &pv).is_none(),
            "Nf3 followed by Bxc3 bxc3 must NOT be flagged as a sacrifice"
        );
    }

    #[test]
    fn winning_exchange_knight_takes_rook_is_not_sacrifice() {
        let pos = parse_pos("4k3/8/3p4/4r3/8/5N2/8/4K3 w - - 0 1");
        let (mv, after) = play_san(&pos, "Nxe5");
        let pv = parse_pv(&after, &["dxe5", "Kd2"]);
        assert!(
            detect_sacrifice(&pos, &after, &mv, &pv).is_none(),
            "Winning the exchange (Nxe5 dxe5) must NOT be a sacrifice"
        );
    }

    #[test]
    fn pawn_promotion_on_defended_square_is_not_direct_sacrifice() {
        // Pawn promotes e8=Q on a square covered by Black's rook on a8 (loses only a pawn net).
        let pos = parse_pos("r5k1/4Pppp/8/8/8/8/5PPP/6K1 w - - 0 1");
        let (mv, after) = play_san(&pos, "e8=Q+");
        let pv = parse_pv(&after, &["Rxe8", "Kf1"]);
        assert!(
            detect_sacrifice(&pos, &after, &mv, &pv).is_none(),
            "Pawn promotion e8=Q+ Rxe8 loses only a pawn and must NOT be a piece sacrifice"
        );
    }

    #[test]
    fn ignored_attack_fishing_pole_detected() {
        // Fishing pole: White just played h3 attacking Black's knight on g4; Black plays ...h5!
        let pos = parse_pos("r1bqk2r/ppp2ppp/2np4/4p3/2B1P1n1/2NP1N1P/PPP2PP1/R1BQ1RK1 b kq - 0 7");
        let (mv, after) = play_san(&pos, "h5");
        let pv = parse_pv(&after, &["hxg4", "hxg4"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv)
            .expect("Fishing Pole ...h5! leaving Ng4 en prise should be detected");
        assert_eq!(sac.role, Role::Knight);
        assert!(sac.value_lost >= 150);
    }

    #[test]
    fn fork_escape_saving_queen_is_not_sacrifice() {
        // Black knight on c2 forks White queen on e3 and rook on a1; saving Qe3-f3 is NOT a rook sacrifice.
        let pos = parse_pos("6k1/8/8/8/8/4Q3/2n5/R5K1 w - - 0 1");
        let (mv, after) = play_san(&pos, "Qf3");
        let pv = parse_pv(&after, &["Nxa1", "Qc3"]);
        assert!(
            detect_sacrifice(&pos, &after, &mv, &pv).is_none(),
            "Escaping a queen/rook fork (Qf3) should NOT be flagged as a voluntary Rook sacrifice"
        );
    }

    #[test]
    fn king_escaping_check_losing_pawns_is_never_king_sacrifice() {
        // White king on e1 is in check from Black queen on e5; escaping Kd1 lets Black win
        // both undefended pawns over 4 plies (Qxd5+ Kc2 Qxf5+ Kd2), which must NOT be flagged
        // as a King sacrifice.
        let pos = parse_pos("7k/8/8/3PqP2/8/8/8/4K3 w - - 0 1");
        let (mv, after) = play_san(&pos, "Kd1");
        let pv = parse_pv(&after, &["Qxd5+", "Kc2", "Qxf5+", "Kd2"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv);
        assert!(
            sac.is_none(),
            "Escaping check and losing pawns must never be flagged as a sacrifice, got {sac:?}"
        );
    }

    #[test]
    fn pinned_piece_can_capture_its_own_pinner_in_see() {
        // White King on e1, White Rook on e2 pinned by Black Rook on e8.
        // Black Rook on e8 can be legally captured by the pinned White Rook on e2.
        let pos = parse_pos("4r2k/8/8/8/8/8/4R3/4K3 w - - 0 1");
        let see = see_square(pos.board(), Square::E8);
        assert_eq!(see, -500, "Defended? No — pinned Re2 can capture Re8, got {see}");
    }

    #[test]
    fn king_cannot_capture_defended_piece_in_see() {
        // Black Queen on f7 defended by Black Rook on f8; White King on e7 cannot take on f7.
        let pos = parse_pos("5rk1/4Kq2/8/8/8/8/8/8 w - - 0 1");
        let see = see_square(pos.board(), Square::F7);
        assert_eq!(see, 0, "White King cannot legally capture Queen defended by Rook, got {see}");
    }

    #[test]
    fn declined_sacrifices_detected_with_pv() {
        use crate::game::{GameRecord, GameSource};
        use crate::pgn::parse_pgn;
        use crate::showcase::SHOWCASE_GAMES;

        for (needle, ply, reply_san) in [
            ("Levitsky", 43usize, "Rc5"),
            ("Kasparov", 48usize, "Kb6"),
            ("Steinitz", 42usize, "Kf8"),
        ] {
            let sg = SHOWCASE_GAMES
                .iter()
                .find(|g| g.title.contains(needle))
                .expect("showcase game exists");
            let parsed = parse_pgn(sg.pgn).into_iter().next().expect("valid pgn");
            let game = GameRecord::from_pgn(&parsed, GameSource::Pgn).expect("valid game");
            let pos_before = &game.positions[ply];
            let pos_after = &game.positions[ply + 1];
            let played = &game.moves[ply];
            let pv_end = (ply + 5).min(game.moves.len());
            let pv: Vec<Move> = game.moves[ply + 1..pv_end].to_vec();
            let first_reply = San::from_move(pos_after, &pv[0]).to_string();
            if needle != "Steinitz" {
                assert_eq!(first_reply, reply_san);
            }
            let sac = detect_sacrifice(pos_before, pos_after, played, &pv);
            assert!(
                sac.is_some(),
                "Declined sacrifice {needle} ply {ply} (reply {first_reply}) must be detected with PV"
            );
        }
    }

    #[test]
    fn desperado_trapped_piece_capture_is_not_sacrifice() {
        // White Bishop on h7 is completely trapped by Black pawn on g6 (defended by f7) and King h8/Rook f8.
        // Taking the pawn on g6 loses the bishop (net -230), with no safe escape square.
        let pos = parse_pos("5r1k/5p1B/6p1/8/8/8/8/4K3 w - - 0 1");
        let (mv, after) = play_san(&pos, "Bxg6");
        let pv = parse_pv(&after, &["fxg6", "Ke2"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv);
        assert!(
            sac.is_none(),
            "Trapped desperado Bxg6 must NOT be flagged as a voluntary sacrifice, got {sac:?}"
        );
    }

    #[test]
    fn trapped_piece_ignored_is_not_indirect_sacrifice() {
        // White Bishop on h7 is completely trapped by g6 (defended by f7) and King h8/Rook f8;
        // White plays Ke2 ignoring the doomed bishop (no safe escape square exists).
        let pos = parse_pos("5r1k/5p1B/6p1/8/8/8/8/4K3 w - - 0 1");
        let (mv, after) = play_san(&pos, "Ke2");
        let pv = parse_pv(&after, &["Kxh7", "Kf3"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv);
        assert!(
            sac.is_none(),
            "Ignoring an already-trapped piece must NOT be flagged as an indirect sacrifice, got {sac:?}"
        );
    }

    #[test]
    fn counter_threat_against_queen_declined_is_not_sacrifice() {
        // White moves Bishop to g5 (attacked by f6 pawn) attacking Black Queen on d8 (undefended);
        // Black declines by retreating Qd7. Must NOT be flagged as a Bishop sacrifice.
        let pos = parse_pos("3qk3/8/7p/8/8/8/8/2B1K3 w - - 0 1");
        let (mv, after) = play_san(&pos, "Bg5");
        let pv = parse_pv(&after, &["Qd7", "Be3"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv);
        assert!(
            sac.is_none(),
            "Counter-threat Bg5 attacking undefended Queen must NOT be flagged as a sacrifice, got {sac:?}"
        );
    }

    #[test]
    fn deflection_and_decoy_motifs_detected() {
        // Deflection: Opera Game 16. Qb8+ Nxb8 17. Rd8# — lures Knight off d7 defending d8.
        let pos = parse_pos("1n2k2r/3npppp/1Q6/6B1/8/8/8/3RK3 w - - 0 1");
        let (mv, after) = play_san(&pos, "Qxb8+");
        let pv = parse_pv(&after, &["Nxb8", "Rd8#"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv).expect("Qxb8+ must be detected");
        assert!(
            matches!(sac.motif, Some(SacrificeMotif::Deflection | SacrificeMotif::Decoy)),
            "Expected Deflection/Decoy motif for Qb8+, got {:?}",
            sac.motif
        );

        // Decoy: 1. Qg8+ Kxg8 2. Ne7+ (check on lured king on g8)
        let pos2 = parse_pos("5r1k/7p/8/5N2/8/8/8/4K1Q1 w - - 0 1");
        let (mv2, after2) = play_san(&pos2, "Qg8+");
        let pv2 = parse_pv(&after2, &["Kxg8", "Ne7+"]);
        let sac2 = detect_sacrifice(&pos2, &after2, &mv2, &pv2).expect("Qg8+ must be detected");
        assert_eq!(sac2.motif, Some(SacrificeMotif::Decoy));
    }

    #[test]
    fn interference_motif_detected() {
        // Black Rook on f8 defends Black Rook on d8 along the 8th rank; White plays Re8
        // cutting the line between f8 and d8 while d1 attacks d8.
        let pos = parse_pos("3r1rk1/6pp/8/8/8/8/8/2KRR3 w - - 0 1");
        let (mv, after) = play_san(&pos, "Re8");
        assert!(
            detect_interference(&pos, after.board(), mv.to(), Color::White),
            "Re8 must be recognized as Interference"
        );
        let pv = parse_pv(&after, &["Rfxe8", "Kb1"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv).expect("Re8 interference must be detected");
        assert!(
            matches!(sac.motif, Some(SacrificeMotif::Interference | SacrificeMotif::Deflection)),
            "Expected Interference/Deflection motif for Re8, got {:?}",
            sac.motif
        );
    }

    #[test]
    fn clearance_motif_and_tactical_pawn_sac_detected() {
        // White pawn on d5 blocks White Bishop on c4 targeting Black Rook on g8;
        // 1. d6 opens the a2-g8 diagonal (clearance + undefended pawn sac attacked by e7).
        let pos = parse_pos("6rk/4p3/8/3P4/2B5/8/8/4K3 w - - 0 1");
        let (mv, after) = play_san(&pos, "d6");
        assert!(
            detect_clearance(
                pos.board(),
                after.board(),
                mv.from().unwrap(),
                mv.to(),
                Color::White,
                mv.role(),
            ),
            "d6 must be recognized as Clearance"
        );
        let pv = parse_pv(&after, &["exd6", "Kf2"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv).expect("d6 clearance pawn sac must be detected");
        assert_eq!(sac.role, Role::Pawn);
        assert_eq!(sac.motif, Some(SacrificeMotif::Clearance));
    }

    #[test]
    fn quiet_mate_and_trapped_piece_detected() {
        // Quiet forced mate (non-capture, non-check, sharpness >= 18).
        let pos = parse_pos("6k1/5ppp/8/8/8/8/6Q1/6K1 w - - 0 1");
        let (mv, after) = play_san(&pos, "Qg6");
        assert_eq!(
            detect_quiet_brilliant(&pos, &after, &mv, true, 25.0),
            Some(SacrificeMotif::QuietMate)
        );
        // Low sharpness must NOT trigger QuietMate.
        assert_eq!(detect_quiet_brilliant(&pos, &after, &mv, true, 5.0), None);
        // Ordinary pawn push with no mate/trap must NOT trigger.
        let pos2 = parse_pos("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
        let (mv2, after2) = play_san(&pos2, "e4");
        assert_eq!(detect_quiet_brilliant(&pos2, &after2, &mv2, false, 20.0), None);
    }

    #[test]
    fn defended_piece_is_still_not_a_sacrifice() {
        // Knight moves to d5 defended by pawn/bishop — must NOT be flagged as sacrifice.
        let pos = parse_pos("rnbqkbnr/ppp1pppp/8/3p4/4P3/2N5/PPPP1PPP/R1BQKBNR w KQkq - 0 2");
        let (mv, after) = play_san(&pos, "Nxd5");
        let pv = parse_pv(&after, &["Qxd5", "exd5"]);
        assert!(detect_sacrifice(&pos, &after, &mv, &pv).is_none());
    }

    #[test]
    fn stalemate_sacrifice_poisoned_piece_detected() {
        // White K on h1, White R on g1, Black K on h3, Black R on a7.
        // 1. Rg7 Rxg7 leaves White King trapped on h1 with 0 legal moves (stalemate!).
        let pos_r = parse_pos("8/r7/8/8/8/7k/8/6RK w - - 0 1");
        let (mv_r, after_r) = play_san(&pos_r, "Rg7");
        let pv_r = parse_pv(&after_r, &["Rxg7"]);
        assert!(
            sacrifice_leads_to_stalemate(&after_r, &mv_r, &pv_r),
            "1. Rg7 Rxg7! stalemate trap must be detected"
        );
        // Non-stalemate move must return false.
        let pos_n = parse_pos("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
        let (mv_n, after_n) = play_san(&pos_n, "e4");
        assert!(!sacrifice_leads_to_stalemate(&after_n, &mv_n, &[]));
    }

    #[test]
    fn decoy_fork_with_knight_bishop_and_pawn_detected() {
        // 1) Knight fork after King takes Rook: 1. Rxf7+ Kxf7 2. Ne5+ forking King (f7) & Queen (d7).
        let pos_n = parse_pos("4k3/3q1p2/8/8/6N1/8/8/4KR2 w - - 0 1");
        let (mv_n, after_n) = play_san(&pos_n, "Rxf7");
        let pv_n = parse_pv(&after_n, &["Kxf7", "Ne5+"]);
        let sac_n = detect_sacrifice(&pos_n, &after_n, &mv_n, &pv_n).expect("Rxf7 decoy knight fork must be detected");
        assert_eq!(sac_n.motif, Some(SacrificeMotif::DecoyFork));

        // 2) Bishop fork after Queen takes Rook: 1. Rxc6 Qxc6 2. Bd5+ forking Queen (c6) & King (g8).
        let pos_b = parse_pos("6k1/8/q1n5/8/8/8/6B1/2R1K3 w - - 0 1");
        let (mv_b, after_b) = play_san(&pos_b, "Rxc6");
        let pv_b = parse_pv(&after_b, &["Qxc6", "Bd5+"]);
        let sac_b = detect_sacrifice(&pos_b, &after_b, &mv_b, &pv_b).expect("Rxc6 decoy bishop fork must be detected");
        assert_eq!(sac_b.motif, Some(SacrificeMotif::DecoyFork));

        // 3) Pawn fork after Queen takes Rook: 1. Rxc6 Qxc6 2. d5 forking Queen (c6) & Rook (e6).
        let pos_pf = parse_pos("4k3/8/q1n1r3/8/3PP3/8/8/2R3K1 w - - 0 1");
        let (mv_pf, after_pf) = play_san(&pos_pf, "Rxc6");
        let pv_pf = parse_pv(&after_pf, &["Qxc6", "d5"]);
        let sac_pf = detect_sacrifice(&pos_pf, &after_pf, &mv_pf, &pv_pf)
            .expect("Rxc6 decoy pawn fork must be detected");
        assert_eq!(sac_pf.motif, Some(SacrificeMotif::DecoyFork));
    }

    #[test]
    fn fork_escape_abandoning_knight_defense_is_not_sacrifice() {
        // White pawn on c5 forks Black Bishop on d6 and Black Knight on b6 while
        // White Rook on e1 attacks Black Knight on e5 (defended by Bd6).
        // Black plays Bxc5 saving the bishop from the fork and abandoning e5 — NOT a voluntary sacrifice.
        let pos = parse_pos("r3k2r/pp3ppp/1n1b4/2P1n3/8/8/PP3PPP/RNB1R1K1 b kq - 0 1");
        let (mv, after) = play_san(&pos, "Bxc5");
        let pv = parse_pv(&after, &["Rxe5+", "Be7"]);
        assert!(
            detect_sacrifice(&pos, &after, &mv, &pv).is_none(),
            "Forced fork escape Bxc5 abandoning e5 defense must NOT be flagged as sacrifice"
        );
    }

    #[test]
    fn two_pawn_loss_in_pv_with_queen_move_is_never_queen_sacrifice() {
        let pos = parse_pos("6k1/8/8/7Q/8/P1P5/2r5/6K1 w - - 0 1");
        let (mv, after) = play_san(&pos, "Qh4");
        let pv = parse_pv(&after, &["Rxc3", "Kf1", "Rxa3", "Ke2"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv);
        assert!(
            sac.as_ref().is_none_or(|s| s.role != Role::Queen),
            "Two-pawn PV drop after Qh4 must NEVER be labeled Queen sacrifice, got {sac:?}"
        );
    }

    #[test]
    fn opponent_pawn_promotion_in_pv_is_not_mover_sacrifice() {
        let pos = parse_pos("6k1/8/8/8/8/7B/p7/4K3 w - - 0 1");
        let (mv, after) = play_san(&pos, "Kf1");
        let pv = parse_pv(&after, &["a1=Q+", "Kg2"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv);
        assert!(
            sac.is_none(),
            "Opponent pawn promotion ...a1=Q+ must NOT be flagged as mover sacrifice, got {sac:?}"
        );
    }

    #[test]
    fn trapped_desperado_capture_with_check_is_not_sacrifice() {
        let pos = parse_pos("4k2r/5p2/4p1B1/5p2/8/8/8/4K3 w - - 0 1");
        let (mv, after) = play_san(&pos, "Bxf7+");
        let pv = parse_pv(&after, &["Kxf7", "Ke2"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv);
        assert!(
            sac.is_none(),
            "Trapped desperado Bxf7+ with check must NOT be flagged as sacrifice, got {sac:?}"
        );
    }

    #[test]
    fn trapped_rook_attacked_by_minor_desperado_is_not_sacrifice() {
        let pos = parse_pos("7k/p1n5/Rb6/pP6/8/8/8/6K1 w - - 0 1");
        let (mv, after) = play_san(&pos, "Rxb6");
        let pv = parse_pv(&after, &["axb6", "Kf2"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv);
        assert!(
            sac.is_none(),
            "Trapped Rook attacked by Knight (see=-180) taking Bishop must NOT be sacrifice, got {sac:?}"
        );
    }

    #[test]
    fn mate_in_one_defense_abandoning_rook_is_not_sacrifice() {
        let pos = parse_pos("4r1k1/2n2ppp/8/1R6/8/8/5PPP/6K1 w - - 0 1");
        let (mv, after) = play_san(&pos, "h3");
        let pv = parse_pv(&after, &["Nxb5", "Kh2"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv);
        assert!(
            sac.is_none(),
            "Stopping back-rank mate-in-1 with h3 while abandoning Rb5 must NOT be sacrifice, got {sac:?}"
        );
    }

    #[test]
    fn blocking_attack_on_queen_abandoning_knight_is_not_sacrifice() {
        let pos = parse_pos("3r2k1/8/8/6p1/7N/8/8/2BQ2K1 w - - 0 1");
        let (mv, after) = play_san(&pos, "Bd2");
        let pv = parse_pv(&after, &["gxh4", "Kh1"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv);
        assert!(
            sac.is_none(),
            "Blocking Rd8 attack on Qd1 while abandoning Nh4 must NOT be sacrifice, got {sac:?}"
        );
    }

    #[test]
    fn unattacked_corner_rook_is_not_trapped_piece_quiet_brilliant() {
        let pos = parse_pos("4b1rk/6p1/7p/8/8/8/5R2/7K w - - 0 1");
        let (mv, after) = play_san(&pos, "Rf1");
        assert_eq!(
            detect_quiet_brilliant(&pos, &after, &mv, false, 20.0),
            None,
            "Unattacked corner Rook must NOT be labeled TrappedPiece"
        );
    }

    #[test]
    fn pinned_enemy_queen_before_move_is_not_newly_trapped() {
        let pos = parse_pos("7k/8/7P/4q1P1/8/4PP2/3P4/BK6 w - - 0 1");
        let (mv, after) = play_san(&pos, "f4");
        assert_eq!(
            detect_quiet_brilliant(&pos, &after, &mv, false, 20.0),
            None,
            "Already-pinned enemy Queen must NOT be flagged as newly trapped"
        );
    }

    #[test]
    fn underpromotion_saavedra_rook_detected_as_brilliant_motif() {
        let pos = parse_pos("8/2P5/1K6/8/8/8/8/k2r4 w - - 0 1");
        let (mv, after) = play_san(&pos, "c8=R");
        assert_eq!(
            detect_quiet_brilliant(&pos, &after, &mv, false, 45.0),
            Some(SacrificeMotif::Underpromotion)
        );
        assert_eq!(
            detect_quiet_brilliant(&pos, &after, &mv, false, 8.0),
            None
        );
    }

    #[test]
    fn adams_torre_qg6_pinned_pawn_is_not_brilliant() {
        use crate::game::{GameRecord, GameSource};
        use crate::pgn::parse_pgn;
        use crate::showcase::SHOWCASE_GAMES;

        let sg = SHOWCASE_GAMES
            .iter()
            .find(|g| g.title.contains("Adams"))
            .expect("Adams vs Torre showcase game");
        let parsed = parse_pgn(sg.pgn).into_iter().next().expect("valid pgn");
        let game = GameRecord::from_pgn(&parsed, GameSource::Pgn).expect("valid game");
        let ply = 42; // 22. Qg6 (h7 pawn pinned to Kh8)
        assert_eq!(
            detect_quiet_brilliant(&game.positions[ply], &game.positions[ply + 1], &game.moves[ply], false, 20.0),
            None
        );
    }

    #[test]
    fn attacking_piece_pinned_to_queen_is_not_sacrifice() {
        // White Bishop on g5 pins Black Knight on f6 to Black Queen on d8.
        // Moving/offering a Knight onto e4 attacked ONLY by the pinned f6 Knight (or Queen-pinned piece)
        // must NOT count as a sacrifice.
        let pos = parse_pos("3qk3/8/5n2/6B1/8/8/5N2/4K3 w - - 0 1");
        let (mv, after) = play_san(&pos, "Ne4");
        let pv = parse_pv(&after, &["Nxe4", "Bxd8"]);
        assert!(
            detect_sacrifice(&pos, &after, &mv, &pv).is_none(),
            "Offering piece to attacker pinned to enemy Queen must NOT be a sacrifice"
        );
    }

    #[test]
    fn opera_rxd7_and_lasker_bxg7_detected_without_pv() {
        use crate::game::{GameRecord, GameSource};
        use crate::pgn::parse_pgn;
        use crate::showcase::SHOWCASE_GAMES;

        for (needle, ply) in [("Opera Game", 24usize), ("Lasker", 32usize)] {
            let sg = SHOWCASE_GAMES
                .iter()
                .find(|g| g.title.contains(needle))
                .expect("showcase game");
            let parsed = parse_pgn(sg.pgn).into_iter().next().expect("valid pgn");
            let game = GameRecord::from_pgn(&parsed, GameSource::Pgn).expect("valid game");
            let sac = detect_sacrifice(&game.positions[ply], &game.positions[ply + 1], &game.moves[ply], &[]);
            assert!(
                sac.is_some(),
                "{needle} ply {ply} should be detected even with empty PV"
            );
        }
    }

    #[test]
    fn ordinary_center_pawn_push_opening_diagonal_is_not_clearance_sac() {
        let pos = parse_pos("6k1/5ppp/4p3/8/3P4/2B5/8/4K3 w - - 0 1");
        let (mv, after) = play_san(&pos, "d5");
        assert!(
            !detect_clearance(pos.board(), after.board(), mv.from().unwrap(), mv.to(), Color::White, mv.role()),
            "Pawn push opening a bishop onto an empty king-zone square must NOT be Clearance"
        );
        let pv = parse_pv(&after, &["exd5", "Kf2"]);
        assert!(
            detect_sacrifice(&pos, &after, &mv, &pv).is_none(),
            "Ordinary pawn push d5 opening diagonal to empty king zone must NOT be pawn sacrifice"
        );
    }

    #[test]
    fn immortal_nxg7_with_pv_is_not_sacrifice_and_qf6_still_is() {
        use crate::game::{GameRecord, GameSource};
        use crate::pgn::parse_pgn;
        use crate::showcase::SHOWCASE_GAMES;

        let sg = SHOWCASE_GAMES
            .iter()
            .find(|g| g.title.contains("Immortal"))
            .expect("Immortal showcase game exists");
        let parsed = parse_pgn(sg.pgn).into_iter().next().expect("valid pgn");
        let game = GameRecord::from_pgn(&parsed, GameSource::Pgn).expect("valid game");

        // Ply 40: 21. Nxg7+ Kd8 22. Qf6+ Nxf6 23. Be7#
        // 21. Nxg7+ takes a pawn with check; it must NOT steal 22. Qf6+'s queen sacrifice.
        let ply = 40;
        let pv_end = (ply + 5).min(game.moves.len());
        let pv: Vec<Move> = game.moves[ply + 1..pv_end].to_vec();
        let sac = detect_sacrifice(
            &game.positions[ply],
            &game.positions[ply + 1],
            &game.moves[ply],
            &pv,
        );
        assert!(
            sac.is_none(),
            "21. Nxg7+ must NOT be flagged as a sacrifice due to 22. Qf6+ later in PV: {sac:?}"
        );

        // Ply 42: 22. Qf6+ itself MUST still be detected as a Queen sacrifice.
        let q_ply = 42;
        let q_pv_end = (q_ply + 5).min(game.moves.len());
        let q_pv: Vec<Move> = game.moves[q_ply + 1..q_pv_end].to_vec();
        let q_sac = detect_sacrifice(
            &game.positions[q_ply],
            &game.positions[q_ply + 1],
            &game.moves[q_ply],
            &q_pv,
        )
        .expect("22. Qf6+ must be detected as queen sacrifice");
        assert_eq!(q_sac.role, Role::Queen);
    }

    #[test]
    fn evergreen_rxe7_does_not_steal_qxd7_queen_sacrifice() {
        use crate::game::{GameRecord, GameSource};
        use crate::pgn::parse_pgn;
        use crate::showcase::SHOWCASE_GAMES;

        let sg = SHOWCASE_GAMES
            .iter()
            .find(|g| g.title.contains("Evergreen"))
            .expect("Evergreen showcase game exists");
        let parsed = parse_pgn(sg.pgn).into_iter().next().expect("valid pgn");
        let game = GameRecord::from_pgn(&parsed, GameSource::Pgn).expect("valid game");

        // Ply 38: 20. Rxe7+ Nxe7 21. Qxd7+ Kxd7
        let ply = 38;
        let pv_end = (ply + 5).min(game.moves.len());
        let pv: Vec<Move> = game.moves[ply + 1..pv_end].to_vec();
        let sac = detect_sacrifice(
            &game.positions[ply],
            &game.positions[ply + 1],
            &game.moves[ply],
            &pv,
        );
        assert!(
            sac.as_ref().is_none_or(|s| s.role != Role::Queen),
            "20. Rxe7+ must NOT steal 21. Qxd7+'s queen sacrifice: {sac:?}"
        );
    }

    #[test]
    fn undefended_pin_capturable_by_queen_is_not_sacrifice() {
        // White Rook moves from a1 to e1 pinning Black Queen on e5 to Black King on e8,
        // but Re1 is undefended so Qxe1 wins the rook cleanly.
        let pos = parse_pos("4k3/8/8/4q3/8/8/8/R6K w - - 0 1");
        let (mv, after) = play_san(&pos, "Re1");
        let legal_after = after.legal_moves();
        assert!(is_undefended_pin_capturable_by_queen(
            after.board(),
            mv.to(),
            Color::White,
            &legal_after,
        ));
        let pv = parse_pv(&after, &["Qxe1+"]);
        assert!(
            detect_sacrifice(&pos, &after, &mv, &pv).is_none(),
            "Undefended rook pinning queen to king must NOT be a sacrifice"
        );
    }

    #[test]
    fn rad1_pinning_d4_pawn_to_queen_does_not_flag_nc3_as_sacrifice() {
        // White Rad1 pins Black's d4 pawn to Black's Queen on d8, so Nc3 is NOT
        // hanging to dxc3 (only equal trade Bxc3 bxc3 remains).
        let pos = parse_pos("rnbq1rk1/pp3pp1/4p2p/4P3/1bBp4/2N2N2/PP2QPPP/R4RK1 w - - 0 1");
        let (mv, after) = play_san(&pos, "Rad1");
        let pv_declined = parse_pv(&after, &["Bxc3", "bxc3"]);
        let sac = detect_sacrifice(&pos, &after, &mv, &pv_declined);
        assert!(
            sac.is_none(),
            "Rad1 pinning d4 to Qd8 must NOT be detected as a sacrifice, got {sac:?}"
        );
        let sac_no_pv = detect_sacrifice(&pos, &after, &mv, &[]);
        assert!(
            sac_no_pv.is_none(),
            "Rad1 pinning d4 to Qd8 must NOT be detected as a sacrifice without PV, got {sac_no_pv:?}"
        );
    }
}
