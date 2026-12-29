//! Full nested variation tree supporting branching, promoting, deleting,
//! and annotated PGN export with sub-variations.

use crate::engine::hash_position;
use crate::game::{GameRecord, GameSource};
use crate::pgn::escape;
use shakmaty::san::SanPlus;
use shakmaty::{Chess, Color, Move, Position};

#[derive(Clone, Debug)]
pub struct MoveNode {
    pub id: usize,
    pub parent: Option<usize>,
    pub mv: Option<Move>,
    pub san: String,
    pub pos: Chess,
    pub hash: u64,
    pub ply: usize,
    pub clock: Option<f32>,
    pub comment: String,
    /// First child is the mainline continuation; subsequent children are variations.
    pub children: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct MoveTree {
    pub nodes: Vec<MoveNode>,
    pub current: usize,
    pub headers: Vec<(String, String)>,
    pub source: GameSource,
}

impl Default for MoveTree {
    fn default() -> Self {
        Self::from_game(&GameRecord::default())
    }
}

impl MoveTree {
    pub fn from_game(game: &GameRecord) -> Self {
        let start = game.positions.first().cloned().unwrap_or_default();
        let root = MoveNode {
            id: 0,
            parent: None,
            mv: None,
            san: String::new(),
            hash: hash_position(&start),
            pos: start,
            ply: 0,
            clock: None,
            comment: String::new(),
            children: Vec::new(),
        };
        let mut tree = MoveTree {
            nodes: vec![root],
            current: 0,
            headers: game.headers.clone(),
            source: game.source.clone(),
        };
        let mut parent_id = 0usize;
        for (i, mv) in game.moves.iter().enumerate() {
            let id = tree.insert_child(parent_id, mv.clone());
            if let Some(clk) = game.clocks.get(i).copied().flatten() {
                tree.nodes[id].clock = Some(clk);
            }
            parent_id = id;
        }
        tree.current = 0;
        tree
    }

    fn insert_child(&mut self, parent_id: usize, mv: Move) -> usize {
        if let Some(&existing) = self.nodes[parent_id]
            .children
            .iter()
            .find(|&&cid| self.nodes[cid].mv.as_ref() == Some(&mv))
        {
            return existing;
        }
        if !self.nodes[parent_id].pos.is_legal(&mv) {
            return parent_id;
        }
        let mut pos = self.nodes[parent_id].pos.clone();
        let san = SanPlus::from_move_and_play_unchecked(&mut pos, &mv).to_string();
        let hash = hash_position(&pos);
        let ply = self.nodes[parent_id].ply + 1;
        let id = self.nodes.len();
        self.nodes.push(MoveNode {
            id,
            parent: Some(parent_id),
            mv: Some(mv),
            san,
            pos,
            hash,
            ply,
            clock: None,
            comment: String::new(),
            children: Vec::new(),
        });
        self.nodes[parent_id].children.push(id);
        id
    }

    pub fn play_move(&mut self, mv: Move) -> usize {
        let next = self.insert_child(self.current, mv);
        self.current = next;
        next
    }

    pub fn current_node(&self) -> &MoveNode {
        &self.nodes[self.current]
    }

    pub fn go_parent(&mut self) -> bool {
        if let Some(p) = self.nodes[self.current].parent {
            self.current = p;
            true
        } else {
            false
        }
    }

    pub fn go_main_child(&mut self) -> bool {
        if let Some(&c) = self.nodes[self.current].children.first() {
            self.current = c;
            true
        } else {
            false
        }
    }

    pub fn goto_node(&mut self, id: usize) {
        if id < self.nodes.len() {
            self.current = id;
        }
    }

    pub fn goto_mainline_ply(&mut self, ply: usize) {
        let mut cur = 0usize;
        for _ in 0..ply {
            let Some(&next) = self.nodes[cur].children.first() else { break };
            cur = next;
        }
        self.current = cur;
    }

    pub fn mainline_ids(&self) -> Vec<usize> {
        let mut out = vec![0usize];
        let mut cur = 0usize;
        while let Some(&next) = self.nodes[cur].children.first() {
            out.push(next);
            cur = next;
        }
        out
    }

    pub fn is_on_mainline(&self, id: usize) -> bool {
        let mut cur = id;
        while let Some(p) = self.nodes[cur].parent {
            if self.nodes[p].children.first() != Some(&cur) {
                return false;
            }
            cur = p;
        }
        true
    }

    pub fn path_to(&self, id: usize) -> Vec<usize> {
        let mut path = Vec::new();
        let mut cur = id;
        loop {
            path.push(cur);
            if let Some(p) = self.nodes[cur].parent {
                cur = p;
            } else {
                break;
            }
        }
        path.reverse();
        path
    }

    pub fn has_any_variation(&self) -> bool {
        let mut stack = vec![0usize];
        while let Some(id) = stack.pop() {
            let children = &self.nodes[id].children;
            if children.len() > 1 {
                return true;
            }
            for &c in children {
                stack.push(c);
            }
        }
        false
    }

    /// Promotes `id` (and every branch leading to it) to be the first child (mainline).
    pub fn promote_variation(&mut self, id: usize) {
        let mut cur = id;
        while let Some(p) = self.nodes[cur].parent {
            let ch = &mut self.nodes[p].children;
            if let Some(pos) = ch.iter().position(|&c| c == cur) {
                if pos > 0 {
                    let v = ch.remove(pos);
                    ch.insert(0, v);
                }
            }
            cur = p;
        }
    }

    /// Moves `id` one slot up among its parent's children.
    pub fn promote_one_step(&mut self, id: usize) {
        if let Some(p) = self.nodes[id].parent {
            let ch = &mut self.nodes[p].children;
            if let Some(pos) = ch.iter().position(|&c| c == id) {
                if pos > 0 {
                    ch.swap(pos, pos - 1);
                }
            }
        }
    }

    /// Detaches `id` from its parent (never deletes root node 0).
    pub fn delete_variation(&mut self, id: usize) -> Option<usize> {
        let p = self.nodes.get(id)?.parent?;
        self.nodes[p].children.retain(|&c| c != id);
        if self.path_to(self.current).contains(&id) {
            self.current = p;
        }
        Some(p)
    }

    /// Converts the current mainline into a flat `GameRecord`.
    pub fn mainline_to_game(&self) -> GameRecord {
        let ids = self.mainline_ids();
        let mut g = GameRecord::new_free(self.nodes[0].pos.clone());
        g.headers = self.headers.clone();
        g.source = self.source.clone();
        for &id in ids.iter().skip(1) {
            let n = &self.nodes[id];
            if let Some(mv) = n.mv.clone() {
                g.push_move(mv);
                if let Some(last) = g.clocks.last_mut() {
                    *last = n.clock;
                }
            }
        }
        g
    }

    pub fn to_pgn_with_variations(&self) -> String {
        let mut out = String::new();
        let headers = if self.headers.is_empty() {
            vec![
                ("Event".into(), "Rukh Analysis".into()),
                ("White".into(), "?".into()),
                ("Black".into(), "?".into()),
                ("Result".into(), "*".into()),
            ]
        } else {
            self.headers.clone()
        };
        let mut has_fen = false;
        for (k, v) in &headers {
            if k.eq_ignore_ascii_case("FEN") {
                has_fen = true;
            }
            out.push_str(&format!("[{} \"{}\"]\n", k, escape(v)));
        }
        let start_fen = shakmaty::fen::Fen::from_position(self.nodes[0].pos.clone(), shakmaty::EnPassantMode::Legal).to_string();
        if !has_fen && start_fen != shakmaty::fen::Fen::default().to_string() {
            out.push_str("[SetUp \"1\"]\n");
            out.push_str(&format!("[FEN \"{}\"]\n", escape(&start_fen)));
        }
        out.push('\n');
        let mut body = String::new();
        self.fmt_children(0, true, &mut body);
        let result = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("Result"))
            .map(|(_, v)| v.as_str())
            .unwrap_or("*");
        body.push_str(result);
        out.push_str(&body);
        out.push('\n');
        out
    }

    fn fmt_children(&self, parent_id: usize, need_number: bool, out: &mut String) {
        let children = &self.nodes[parent_id].children;
        let Some(&main_id) = children.first() else { return };
        self.fmt_single_move(main_id, need_number, out);
        let has_alts = children.len() > 1;
        for &alt_id in children.iter().skip(1) {
            out.push_str("( ");
            self.fmt_single_move(alt_id, true, out);
            self.fmt_children(alt_id, false, out);
            out.push_str(") ");
        }
        let next_need_num = has_alts || self.nodes[main_id].pos.turn() == Color::White;
        self.fmt_children(main_id, next_need_num, out);
    }

    fn fmt_single_move(&self, id: usize, need_number: bool, out: &mut String) {
        let n = &self.nodes[id];
        let parent_pos = n.parent.map(|p| &self.nodes[p].pos).unwrap_or(&n.pos);
        let full = u32::from(parent_pos.fullmoves());
        let white_moved = parent_pos.turn() == Color::White;
        if white_moved {
            out.push_str(&format!("{full}. "));
        } else if need_number {
            out.push_str(&format!("{full}... "));
        }
        out.push_str(&n.san);
        out.push(' ');
        if !n.comment.trim().is_empty() {
            let safe_comment = n.comment.trim().replace('{', "(").replace('}', ")");
            out.push_str(&format!("{{ {safe_comment} }} "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::san::San;

    #[test]
    fn nested_variations_promote_and_delete() {
        let mut tree = MoveTree::default();
        let e4 = San::from_ascii(b"e4").unwrap().to_move(&tree.current_node().pos).unwrap();
        let e5 = {
            tree.play_move(e4.clone());
            San::from_ascii(b"e5").unwrap().to_move(&tree.current_node().pos).unwrap()
        };
        let e5_id = tree.play_move(e5);
        tree.goto_node(1);
        let c5 = San::from_ascii(b"c5").unwrap().to_move(&tree.current_node().pos).unwrap();
        let c5_id = tree.play_move(c5);
        let nf3 = San::from_ascii(b"Nf3").unwrap().to_move(&tree.current_node().pos).unwrap();
        tree.play_move(nf3);

        assert!(!tree.is_on_mainline(c5_id));
        assert!(tree.is_on_mainline(e5_id));
        assert!(tree.to_pgn_with_variations().contains("( 1... c5 2. Nf3 )"));

        tree.promote_variation(c5_id);
        assert!(tree.is_on_mainline(c5_id));
        assert!(!tree.is_on_mainline(e5_id));

        tree.delete_variation(e5_id);
        assert_eq!(tree.nodes[1].children.len(), 1);
    }
}
