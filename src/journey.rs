//! Chronological Rating & Performance Journey Timeline built from ReviewHistory.

use crate::history::ReviewHistory;

#[derive(Clone, Debug)]
pub struct JourneyPoint {
    pub index: usize,
    pub date: String,
    pub opponent: String,
    pub result_label: &'static str,
    pub accuracy: f64,
    pub est_rating: u32,
    pub brilliants: usize,
    pub opening: String,
    pub pgn: String,
}

#[derive(Clone, Debug, Default)]
pub struct JourneyMilestones {
    pub total_games: usize,
    pub total_brilliants: usize,
    pub highest_accuracy: f64,
    pub highest_accuracy_label: String,
    pub peak_rating: u32,
    pub peak_rating_label: String,
    pub longest_win_streak: usize,
    pub most_brilliants_in_game: usize,
}

#[derive(Clone, Debug, Default)]
pub struct JourneyTimeline {
    pub points: Vec<JourneyPoint>,
    pub milestones: JourneyMilestones,
}

pub fn build_journey(history: &ReviewHistory, player_filter: &str) -> JourneyTimeline {
    let filter_lower = player_filter.trim().to_lowercase();
    let mut tl = JourneyTimeline::default();
    let mut cur_streak = 0usize;

    let mut sorted: Vec<_> = history.entries.iter().collect();
    sorted.sort_by(|a, b| a.date.cmp(&b.date));
    for e in sorted {
        let is_white = filter_lower.is_empty() || e.white.trim().to_lowercase() == filter_lower;
        let is_black = !filter_lower.is_empty() && e.black.trim().to_lowercase() == filter_lower;
        if !filter_lower.is_empty() && !is_white && !is_black {
            continue;
        }
        let st = if is_black { &e.black_stats } else { &e.white_stats };
        let opp = if is_black { e.white.clone() } else { e.black.clone() };
        let res_lbl = if e.result == "1/2-1/2" {
            cur_streak = 0;
            "Draw"
        } else if (!is_black && e.result == "1-0") || (is_black && e.result == "0-1") {
            cur_streak += 1;
            if cur_streak > tl.milestones.longest_win_streak {
                tl.milestones.longest_win_streak = cur_streak;
            }
            "Win"
        } else if (!is_black && e.result == "0-1") || (is_black && e.result == "1-0") {
            cur_streak = 0;
            "Loss"
        } else {
            "?"
        };

        tl.milestones.total_games += 1;
        tl.milestones.total_brilliants += st.brilliant;
        if st.accuracy > tl.milestones.highest_accuracy {
            tl.milestones.highest_accuracy = st.accuracy;
            tl.milestones.highest_accuracy_label = format!("{} ({})", opp, e.date);
        }
        if st.est_rating > tl.milestones.peak_rating {
            tl.milestones.peak_rating = st.est_rating;
            tl.milestones.peak_rating_label = format!("{} ({})", opp, e.date);
        }
        if st.brilliant > tl.milestones.most_brilliants_in_game {
            tl.milestones.most_brilliants_in_game = st.brilliant;
        }

        let idx = tl.points.len();
        tl.points.push(JourneyPoint {
            index: idx,
            date: e.date.clone(),
            opponent: opp,
            result_label: res_lbl,
            accuracy: st.accuracy,
            est_rating: st.est_rating,
            brilliants: st.brilliant,
            opening: e.opening.clone(),
            pgn: e.pgn.clone(),
        });
    }
    tl
}
