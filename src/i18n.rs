//! Internationalization (English / Arabic) with Arabic Presentation Forms-B
//! shaping and visual BiDi reordering for egui (which renders LTR).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    #[default]
    En,
    Ar,
}

impl Lang {
    pub fn label(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Ar => "العربية",
        }
    }

    pub fn is_ar(self) -> bool {
        self == Lang::Ar
    }
}

/// Arabic shaping forms: [isolated, final, initial, medial].
/// `None` means the form falls back to isolated (or final for right-joining letters).
fn forms(ch: char) -> Option<(char, char, Option<char>, Option<char>)> {
    match ch {
        '\u{0621}' => Some(('\u{FE80}', '\u{FE80}', None, None)), // ء
        '\u{0622}' => Some(('\u{FE81}', '\u{FE82}', None, None)), // آ
        '\u{0623}' => Some(('\u{FE83}', '\u{FE84}', None, None)), // أ
        '\u{0624}' => Some(('\u{FE85}', '\u{FE86}', None, None)), // ؤ
        '\u{0625}' => Some(('\u{FE87}', '\u{FE88}', None, None)), // إ
        '\u{0626}' => Some(('\u{FE89}', '\u{FE8A}', Some('\u{FE8B}'), Some('\u{FE8C}'))), // ئ
        '\u{0627}' => Some(('\u{FE8D}', '\u{FE8E}', None, None)), // ا
        '\u{0628}' => Some(('\u{FE8F}', '\u{FE90}', Some('\u{FE91}'), Some('\u{FE92}'))), // ب
        '\u{0629}' => Some(('\u{FE93}', '\u{FE94}', None, None)), // ة
        '\u{062A}' => Some(('\u{FE95}', '\u{FE96}', Some('\u{FE97}'), Some('\u{FE98}'))), // ت
        '\u{062B}' => Some(('\u{FE99}', '\u{FE9A}', Some('\u{FE9B}'), Some('\u{FE9C}'))), // ث
        '\u{062C}' => Some(('\u{FE9D}', '\u{FE9E}', Some('\u{FE9F}'), Some('\u{FEA0}'))), // ج
        '\u{062D}' => Some(('\u{FEA1}', '\u{FEA2}', Some('\u{FEA3}'), Some('\u{FEA4}'))), // ح
        '\u{062E}' => Some(('\u{FEA5}', '\u{FEA6}', Some('\u{FEA7}'), Some('\u{FEA8}'))), // خ
        '\u{062F}' => Some(('\u{FEA9}', '\u{FEAA}', None, None)), // د
        '\u{0630}' => Some(('\u{FEAB}', '\u{FEAC}', None, None)), // ذ
        '\u{0631}' => Some(('\u{FEAD}', '\u{FEAE}', None, None)), // ر
        '\u{0632}' => Some(('\u{FEAF}', '\u{FEB0}', None, None)), // ز
        '\u{0633}' => Some(('\u{FEB1}', '\u{FEB2}', Some('\u{FEB3}'), Some('\u{FEB4}'))), // س
        '\u{0634}' => Some(('\u{FEB5}', '\u{FEB6}', Some('\u{FEB7}'), Some('\u{FEB8}'))), // ش
        '\u{0635}' => Some(('\u{FEB9}', '\u{FEBA}', Some('\u{FEBB}'), Some('\u{FEBC}'))), // ص
        '\u{0636}' => Some(('\u{FEBD}', '\u{FEBE}', Some('\u{FEBF}'), Some('\u{FEC0}'))), // ض
        '\u{0637}' => Some(('\u{FEC1}', '\u{FEC2}', Some('\u{FEC3}'), Some('\u{FEC4}'))), // ط
        '\u{0638}' => Some(('\u{FEC5}', '\u{FEC6}', Some('\u{FEC7}'), Some('\u{FEC8}'))), // ظ
        '\u{0639}' => Some(('\u{FEC9}', '\u{FECA}', Some('\u{FECB}'), Some('\u{FECC}'))), // ع
        '\u{063A}' => Some(('\u{FECD}', '\u{FECE}', Some('\u{FECF}'), Some('\u{FED0}'))), // غ
        '\u{0640}' => Some(('\u{0640}', '\u{0640}', Some('\u{0640}'), Some('\u{0640}'))), // ـ tatweel
        '\u{0641}' => Some(('\u{FED1}', '\u{FED2}', Some('\u{FED3}'), Some('\u{FED4}'))), // ف
        '\u{0642}' => Some(('\u{FED5}', '\u{FED6}', Some('\u{FED7}'), Some('\u{FED8}'))), // ق
        '\u{0643}' => Some(('\u{FED9}', '\u{FEDA}', Some('\u{FEDB}'), Some('\u{FEDC}'))), // ك
        '\u{0644}' => Some(('\u{FEDD}', '\u{FEDE}', Some('\u{FEDF}'), Some('\u{FEE0}'))), // ل
        '\u{0645}' => Some(('\u{FEE1}', '\u{FEE2}', Some('\u{FEE3}'), Some('\u{FEE4}'))), // م
        '\u{0646}' => Some(('\u{FEE5}', '\u{FEE6}', Some('\u{FEE7}'), Some('\u{FEE8}'))), // ن
        '\u{0647}' => Some(('\u{FEE9}', '\u{FEEA}', Some('\u{FEEB}'), Some('\u{FEEC}'))), // ه
        '\u{0648}' => Some(('\u{FEED}', '\u{FEEE}', None, None)), // و
        '\u{0649}' => Some(('\u{FEEF}', '\u{FEF0}', None, None)), // ى
        '\u{064A}' => Some(('\u{FEF1}', '\u{FEF2}', Some('\u{FEF3}'), Some('\u{FEF4}'))), // ي
        _ => None,
    }
}

fn is_transparent(ch: char) -> bool {
    ('\u{064B}'..='\u{065F}').contains(&ch) || ch == '\u{0670}'
}

fn is_arabic_letter(ch: char) -> bool {
    forms(ch).is_some()
        || ('\u{FE80}'..='\u{FEFC}').contains(&ch)
        || ('\u{0600}'..='\u{06FF}').contains(&ch)
}

fn joins_next(ch: char) -> bool {
    forms(ch).map(|f| f.2.is_some()).unwrap_or(false)
}

fn joins_prev(ch: char) -> bool {
    forms(ch).is_some() && ch != '\u{0621}'
}

fn lam_alef(alef: char, connected_prev: bool) -> Option<char> {
    match alef {
        '\u{0622}' => Some(if connected_prev { '\u{FEF6}' } else { '\u{FEF5}' }), // لآ
        '\u{0623}' => Some(if connected_prev { '\u{FEF8}' } else { '\u{FEF7}' }), // لأ
        '\u{0625}' => Some(if connected_prev { '\u{FEFA}' } else { '\u{FEF9}' }), // لإ
        '\u{0627}' => Some(if connected_prev { '\u{FEFC}' } else { '\u{FEFB}' }), // لا
        _ => None,
    }
}

fn mirror_bracket(ch: char) -> char {
    match ch {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        _ => ch,
    }
}

/// Shapes Arabic text (Presentation Forms-B + Lam-Alef ligatures) and reorders
/// mixed RTL/LTR runs visually for LTR-only text renderers like egui.
pub fn shape_arabic(input: &str) -> String {
    if !input.chars().any(is_arabic_letter) {
        return input.to_string();
    }

    // Handle multi-line text line by line.
    if input.contains('\n') {
        return input
            .split('\n')
            .map(shape_arabic_line)
            .collect::<Vec<_>>()
            .join("\n");
    }
    shape_arabic_line(input)
}

fn shape_arabic_line(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut shaped: Vec<(char, bool)> = Vec::with_capacity(n); // (glyph, is_rtl)

    let prev_base = |idx: usize| -> Option<char> {
        let mut j = idx;
        while j > 0 {
            j -= 1;
            if is_transparent(chars[j]) {
                continue;
            }
            return Some(chars[j]);
        }
        None
    };

    let next_base = |idx: usize| -> Option<char> {
        let mut j = idx + 1;
        while j < n {
            if is_transparent(chars[j]) {
                j += 1;
                continue;
            }
            return Some(chars[j]);
        }
        None
    };

    let mut i = 0usize;
    while i < n {
        let ch = chars[i];
        if is_transparent(ch) {
            i += 1;
            continue;
        }
        if ch == '\u{0644}' {
            // Check Lam-Alef ligature (skipping transparent marks between them).
            let mut k = i + 1;
            while k < n && is_transparent(chars[k]) {
                k += 1;
            }
            if k < n {
                let connected_prev = prev_base(i).map(joins_next).unwrap_or(false);
                if let Some(lig) = lam_alef(chars[k], connected_prev) {
                    shaped.push((lig, true));
                    i = k + 1;
                    continue;
                }
            }
        }
        if let Some((iso, fin, init, med)) = forms(ch) {
            let conn_prev = prev_base(i).map(joins_next).unwrap_or(false) && joins_prev(ch);
            let conn_next = next_base(i).map(joins_prev).unwrap_or(false) && init.is_some();
            let g = match (conn_prev, conn_next) {
                (true, true) => med.unwrap_or(fin),
                (true, false) => fin,
                (false, true) => init.unwrap_or(iso),
                (false, false) => iso,
            };
            shaped.push((g, true));
        } else {
            shaped.push((ch, is_arabic_letter(ch)));
        }
        i += 1;
    }

    // Group into RTL / LTR / neutral runs.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Rtl,
        Ltr,
        Neutral,
    }

    let char_kind = |c: char, is_rtl: bool| -> Kind {
        if is_rtl {
            Kind::Rtl
        } else if c.is_ascii_alphanumeric() || c == '%' || c == '_' {
            Kind::Ltr
        } else {
            Kind::Neutral
        }
    };

    let mut runs: Vec<(Kind, Vec<char>)> = Vec::new();
    for &(c, is_rtl) in &shaped {
        let k = char_kind(c, is_rtl);
        if let Some((lk, buf)) = runs.last_mut() {
            if *lk == k {
                buf.push(c);
                continue;
            }
        }
        runs.push((k, vec![c]));
    }

    // Attach neutral runs between two LTR runs into LTR (keeps "12.5%", "3 + 2", "e4-e5", "O-O" intact).
    let mut merged: Vec<(bool, Vec<char>)> = Vec::new(); // (is_rtl, chars)
    let rlen = runs.len();
    let mut ri = 0usize;
    while ri < rlen {
        let (k, ref buf) = runs[ri];
        match k {
            Kind::Rtl => merged.push((true, buf.clone())),
            Kind::Ltr => {
                if let Some((false, prev)) = merged.last_mut() {
                    prev.extend(buf.iter().copied());
                } else {
                    merged.push((false, buf.clone()));
                }
            }
            Kind::Neutral => {
                let prev_ltr = merged.last().map(|(rtl, _)| !*rtl).unwrap_or(false);
                let next_ltr = runs.get(ri + 1).map(|(nk, _)| *nk == Kind::Ltr).unwrap_or(false);
                let only_tight_ltr_punct = buf.iter().all(|c| !c.is_whitespace());
                if prev_ltr && next_ltr && only_tight_ltr_punct {
                    if let Some((false, prev)) = merged.last_mut() {
                        prev.extend(buf.iter().copied());
                    }
                } else if prev_ltr
                    && buf.len() == 1
                    && matches!(buf[0], '%' | '+' | '#' | '!' | '?')
                {
                    if let Some((false, prev)) = merged.last_mut() {
                        prev.push(buf[0]);
                    }
                } else {
                    let mirrored: Vec<char> = buf.iter().map(|&c| mirror_bracket(c)).collect();
                    merged.push((true, mirrored));
                }
            }
        }
        ri += 1;
    }

    // Reorder runs from right to left and reverse characters inside RTL runs.
    let mut out = String::with_capacity(input.len() * 2);
    for (is_rtl, chars) in merged.into_iter().rev() {
        if is_rtl {
            for c in chars.into_iter().rev() {
                out.push(c);
            }
        } else {
            for c in chars {
                out.push(c);
            }
        }
    }
    out
}

pub fn shape_if_ar(lang: Lang, text: &str) -> String {
    if lang.is_ar() {
        shape_arabic(text)
    } else {
        text.to_string()
    }
}

pub fn tr(lang: Lang, key: &str) -> String {
    let raw = match lang {
        Lang::En => tr_en(key),
        Lang::Ar => tr_ar(key),
    };
    shape_if_ar(lang, raw)
}

fn tr_en(key: &str) -> &'static str {
    match key {
        "app_subtitle" => "Fast Offline Chess Analyzer & Engine Suite",
        "play_vs_engine" => "Play vs Engine",
        "play_vs_engine_sub" => "Challenge built-in or UCI engines",
        "analyze_board" => "Analyze Board",
        "analyze_board_sub" => "Live lines, threat arrows & heatmap",
        "review_game" => "Review Game",
        "review_game_sub" => "Import Lichess, Chess.com or PGN",
        "custom_position" => "Custom Position",
        "custom_position_sub" => "Drag & drop board editor & FEN",
        "training" => "Training",
        "training_sub" => "Puzzles from mistakes, only-move & speed drills",
        "engine_vs_engine" => "Engine vs Engine",
        "engine_vs_engine_sub" => "Pit two engines at human pace",
        "batch_summary" => "Batch Summary",
        "journey_timeline" => "Journey Timeline",
        "clip_studio" => "Brilliant Clips",
        "settings_engines" => "Settings & Plugins",
        "home" => "Home",
        "back" => "Back",
        "import_game" => "Import Game",
        "history" => "History",
        "new_board" => "New Board",
        "reset_board" => "Reset Board",
        "flip" => "Flip [F]",
        "cancel_review" => "Cancel Review",
        "pause_review" => "Pause",
        "resume_review" => "Resume Review",
        "discard" => "Discard",
        "review_other" => "Review with other engine",
        "analysis" => "Analysis",
        "sound" => "Sound",
        "settings" => "Settings",
        "export_pgn" => "Export PGN",
        "moves" => "Moves",
        "review" => "Review",
        "tools" => "Tools",
        "live_engine" => "Live Engine",
        "best_arrow" => "Best Arrow",
        "threat" => "Threat",
        "heatmap" => "Control Heatmap",
        "hanging" => "Hanging Pieces",
        "compare_engine" => "Compare Engine",
        "syzygy_tablebase" => "Syzygy Tablebase",
        "time_machine" => "Time Machine (What-If)",
        "return_to_review" => "Return to Original Review",
        "promote_variation" => "Promote to Mainline",
        "delete_variation" => "Delete Variation",
        "back_to_game" => "Back to game",
        "in_custom_position" => "In custom position",
        "extract_puzzles" => "Extract Puzzles to Training",
        "create_clip" => "Create Clip",
        "puzzle_trainer" => "Puzzle Trainer",
        "speed_drill" => "Decision Speed Drill",
        "hint" => "Hint",
        "next_puzzle" => "Next Puzzle",
        "retry" => "Retry",
        "skip" => "Skip",
        "solved" => "Solved!",
        "wrong_move" => "Not the best move. Try again!",
        "overview_highlights" => "Overview & Highlights",
        "playstyle_psychology" => "Playstyle & Psychology",
        "openings_time" => "Openings & Time Controls",
        "opponent_scout" => "Opponent Scout",
        "best_sacrifice" => "Best Sacrifice",
        "best_move" => "Best Move",
        "practice_puzzles" => "Practice These Puzzles in Training",
        "summarize_history" => "Summarize History",
        "start_batch" => "Start Batch Review",
        "tab_general" => "General",
        "tab_accessibility" => "Accessibility",
        "tab_engines" => "Engines & UCI",
        "tab_plugins" => "Plugins",
        "tab_ai" => "AI Coach",
        "language" => "Language",
        "start_on_startup" => "Start on Windows startup",
        "auto_check_updates" => "Check for updates on launch (opt-in)",
        "check_updates_now" => "Check for Updates Now",
        "colorblind_mode" => "Colorblind Mode",
        "tts_enabled" => "Voice Move Readout (TTS)",
        "tts_rate" => "Speech Rate",
        "test_voice" => "Test Voice",
        "update_available" => "Update available",
        "cls_brilliant" => "Brilliant",
        "cls_great" => "Great",
        "cls_best" => "Best",
        "cls_excellent" => "Excellent",
        "cls_good" => "Good",
        "cls_book" => "Book",
        "cls_forced" => "Forced",
        "cls_inaccuracy" => "Inaccuracy",
        "cls_mistake" => "Mistake",
        "cls_miss" => "Miss",
        "cls_blunder" => "Blunder",
        "play_as_white" => "Play as White",
        "play_as_black" => "Play as Black",
        "smart_play" => "Smart Play (Live Grading)",
        "show_solution" => "Show Solution",
        "enable_internet" => "Enable Internet",
        "clear" => "Clear",
        "more" => "More",
        "re_review" => "Re-Review",
        "start_review" => "Start Review",
        "no_puzzles_in_filter" => "No puzzles match this filter yet.",
        "show_all_puzzles" => "Show All Puzzles",
        "review_more_details" => "More details",
        "review_hide_details" => "Hide details",
        _ => key_fallback(key),
    }
}

fn tr_ar(key: &str) -> &'static str {
    match key {
        "app_subtitle" => "محلل شطرنج سريع دون اتصال ومجموعة محركات",
        "play_vs_engine" => "اللعب ضد المحرك",
        "play_vs_engine_sub" => "تحدى المحركات المدمجة أو محركات UCI",
        "analyze_board" => "تحليل الرقعة",
        "analyze_board_sub" => "تفرعات حية وأسهم تهديد وخريطة سيطرة",
        "review_game" => "مراجعة مباراة",
        "review_game_sub" => "استيراد من Lichess و Chess.com و PGN",
        "custom_position" => "وضعية مخصصة",
        "custom_position_sub" => "محرر رقعة بالسحب والإفلات و FEN",
        "training" => "التدريب",
        "training_sub" => "ألغاز من أخطائك والنقلة الوحيدة واختبار السرعة",
        "engine_vs_engine" => "محرك ضد محرك",
        "engine_vs_engine_sub" => "شاهد مباراة بين محركين بسرعة بشرية",
        "batch_summary" => "المراجعة الجماعية",
        "journey_timeline" => "رحلة التقييم",
        "clip_studio" => "مقاطع اللحظات الرائعة",
        "settings_engines" => "الإعدادات والإضافات",
        "home" => "الرئيسية",
        "back" => "رجوع",
        "import_game" => "استيراد مباراة",
        "history" => "السجل",
        "new_board" => "رقعة جديدة",
        "reset_board" => "إعادة تعيين الرقعة",
        "flip" => "قلب الرقعة [F]",
        "cancel_review" => "إلغاء المراجعة",
        "pause_review" => "إيقاف مؤقت",
        "resume_review" => "استئناف المراجعة",
        "discard" => "تجاهل",
        "review_other" => "مراجعة بمحرك آخر",
        "analysis" => "تحليل",
        "sound" => "الصوت",
        "settings" => "الإعدادات",
        "export_pgn" => "تصدير PGN",
        "moves" => "النقلات",
        "review" => "المراجعة",
        "tools" => "أدوات",
        "live_engine" => "المحرك المباشر",
        "best_arrow" => "سهم الأفضل",
        "threat" => "التهديد",
        "heatmap" => "خريطة السيطرة",
        "hanging" => "القطع المعلقة",
        "compare_engine" => "مقارنة محركين",
        "syzygy_tablebase" => "قواعد النهايات Syzygy",
        "time_machine" => "آلة الزمن (ماذا لو)",
        "return_to_review" => "العودة للمراجعة الأصلية",
        "promote_variation" => "ترقية للخط الرئيسي",
        "delete_variation" => "حذف التفرع",
        "back_to_game" => "العودة للمباراة",
        "in_custom_position" => "داخل وضعية مخصصة",
        "extract_puzzles" => "تحويل الأخطاء لألغاز تدريب",
        "create_clip" => "إنشاء مقطع",
        "puzzle_trainer" => "مدرب الألغاز",
        "speed_drill" => "تدريب سرعة القرار",
        "hint" => "تلميح",
        "next_puzzle" => "اللغز التالي",
        "retry" => "إعادة",
        "skip" => "تخطي",
        "solved" => "إجابة صحيحة!",
        "wrong_move" => "ليست أفضل نقلة. حاول مرة أخرى!",
        "overview_highlights" => "الملخص وأبرز اللحظات",
        "playstyle_psychology" => "الأسلوب والتحليل النفسي",
        "openings_time" => "الافتتاحيات وأنظمة الوقت",
        "opponent_scout" => "كاشف الخصم",
        "best_sacrifice" => "أفضل تضحية",
        "best_move" => "أفضل نقلة",
        "practice_puzzles" => "تدرب على هذه الألغاز الآن",
        "summarize_history" => "تلخيص السجل الحالي",
        "start_batch" => "بدء المراجعة الجماعية",
        "tab_general" => "عام",
        "tab_accessibility" => "إمكانية الوصول",
        "tab_engines" => "المحركات و UCI",
        "tab_plugins" => "الإضافات",
        "tab_ai" => "مدرب الذكاء الاصطناعي",
        "language" => "اللغة",
        "start_on_startup" => "التشغيل تلقائياً عند بدء ويندوز",
        "auto_check_updates" => "التحقق من التحديثات عند التشغيل",
        "check_updates_now" => "فحص التحديثات الآن",
        "colorblind_mode" => "وضع عمى الألوان",
        "tts_enabled" => "قراءة النقلات صوتياً",
        "tts_rate" => "سرعة الصوت",
        "test_voice" => "تجربة الصوت",
        "update_available" => "يتوفر تحديث جديد",
        "cls_brilliant" => "نقلة عبقرية",
        "cls_great" => "نقلة رائعة",
        "cls_best" => "أفضل نقلة",
        "cls_excellent" => "ممتازة",
        "cls_good" => "جيدة",
        "cls_book" => "نقلة نظرية",
        "cls_forced" => "إجبارية",
        "cls_inaccuracy" => "عدم دقة",
        "cls_mistake" => "خطأ",
        "cls_miss" => "فرصة ضائعة",
        "cls_blunder" => "خطأ فادح",
        "play_as_white" => "العب بالأبيض",
        "play_as_black" => "العب بالأسود",
        "smart_play" => "لعب ذكي (تقييم مباشر)",
        "show_solution" => "إظهار الحل",
        "enable_internet" => "تفعيل الإنترنت",
        "clear" => "مسح",
        "more" => "المزيد",
        "re_review" => "إعادة المراجعة",
        "start_review" => "بدء المراجعة",
        "no_puzzles_in_filter" => "لا توجد ألغاز تطابق هذا التصنيف حالياً.",
        "show_all_puzzles" => "عرض كل الألغاز",
        "review_more_details" => "عرض التفاصيل",
        "review_hide_details" => "إخفاء التفاصيل",
        _ => key_fallback(key),
    }
}

fn key_fallback(key: &str) -> &'static str {
    // Leak is never used; return empty marker only for unknown keys.
    let _ = key;
    ""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_shaping_maps_lam_alef_and_presentation_forms() {
        let shaped = shape_arabic("لا");
        assert_eq!(shaped.chars().count(), 1);
        let ch = shaped.chars().next().unwrap();
        assert_eq!(ch, '\u{FEFB}');

        let word = shape_arabic("تحليل");
        assert_ne!(word, "تحليل");
        assert!(word.chars().all(|c| ('\u{FE80}'..='\u{FEFC}').contains(&c)));
    }

    #[test]
    fn mixed_arabic_and_ltr_keeps_numbers_intact() {
        let s = shape_arabic("الدقة 92.5% ممتاز");
        assert!(s.contains("92.5%"));
        let plain = shape_arabic("Stockfish 17");
        assert_eq!(plain, "Stockfish 17");
    }
}
