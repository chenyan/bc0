/// Lightweight, Unicode-safe case-insensitive fuzzy matcher.
///
/// Returns `Some(score)` if every character of `pattern` appears in order in `text`.
/// Higher scores reward exact prefix matches, contiguous runs, and word-boundary hits.
pub fn fuzzy_score(pattern: &str, text: &str) -> Option<i32> {
    if pattern.is_empty() {
        return Some(0);
    }
    let pat: Vec<char> = pattern.to_lowercase().chars().collect();
    let txt: Vec<char> = text.to_lowercase().chars().collect();

    if pat.len() > txt.len() {
        return None;
    }

    // Fast exact prefix bonus
    let starts_with = txt.starts_with(&pat);

    let mut pi = 0usize;
    let mut score: i32 = 0;
    let mut prev_match: Option<usize> = None;

    for (ti, &tc) in txt.iter().enumerate() {
        if tc == pat[pi] {
            score += 10;
            if ti == 0 {
                score += 20;
            } else if matches!(txt[ti - 1], '_' | ' ' | '.' | '(' | '[' | ':' | '-') {
                score += 15;
            }
            if let Some(prev) = prev_match {
                if ti == prev + 1 {
                    score += 12; // consecutive bonus
                } else {
                    score -= (ti - prev - 1).min(10) as i32;
                }
            }
            prev_match = Some(ti);
            pi += 1;
            if pi == pat.len() {
                if starts_with {
                    score += 50;
                }
                if pat.len() == txt.len() {
                    score += 40; // exact match bonus
                }
                // Slightly prefer shorter candidates
                score -= (txt.len() - pat.len()).min(30) as i32;
                return Some(score);
            }
        }
    }

    None
}
