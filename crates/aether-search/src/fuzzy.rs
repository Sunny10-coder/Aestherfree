//! Fuzzy matching with typo tolerance.
//!
//! Ranking uses a single ordered scale so callers can compare scores across match
//! kinds: exact > prefix > word-prefix > substring > subsequence > typo. The
//! matcher returns matched character positions so the launcher can highlight them
//! without re-deriving the alignment.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MatchKind {
    Approximate,
    Subsequence,
    Substring,
    WordPrefix,
    Prefix,
    Exact,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: i32,
    pub kind: MatchKind,
    /// Character indices in the haystack, for highlight rendering.
    pub positions: Vec<usize>,
}

fn is_separator(c: char) -> bool {
    matches!(
        c,
        ' ' | '_' | '-' | '.' | '\\' | '/' | '(' | '[' | ':' | ',' | '+' | '&'
    )
}

fn boundary_bonus(chars: &[char], i: usize) -> i32 {
    if i == 0 {
        return 45;
    }
    if is_separator(chars[i - 1]) {
        return 35;
    }
    // camelCase / PascalCase boundary
    if chars[i - 1].is_lowercase() && chars[i].is_uppercase() {
        return 25;
    }
    // digit boundary, e.g. "v2" in "Aether v2"
    0
}

/// Bounded Damerau-Levenshtein distance (optimal string alignment).
/// Returns `None` when the distance exceeds `max`.
pub fn edit_distance(a: &[char], b: &[char], max: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    if a.is_empty() {
        return (b.len() <= max).then_some(b.len());
    }
    if b.is_empty() {
        return (a.len() <= max).then_some(a.len());
    }
    let mut prev_prev = vec![usize::MAX; b.len() + 1];
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        let mut row_min = cur[0];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(prev_prev[j - 2] + 1);
            }
            cur[j] = v;
            row_min = row_min.min(v);
        }
        if row_min > max {
            return None;
        }
        std::mem::swap(&mut prev_prev, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    let d = prev[b.len()];
    (d <= max).then_some(d)
}

fn fold(s: &str) -> Vec<char> {
    s.chars().flat_map(|c| c.to_lowercase()).collect()
}

/// Score `needle` against `haystack`, returning the best alignment found.
pub fn match_score(needle: &str, haystack: &str) -> Option<FuzzyMatch> {
    let n = fold(needle);
    if n.is_empty() {
        return Some(FuzzyMatch {
            score: 0,
            kind: MatchKind::Approximate,
            positions: vec![],
        });
    }
    let h_original: Vec<char> = haystack.chars().collect();
    let h = fold(haystack);
    if h.is_empty() {
        return None;
    }

    // 1. Exact (case-insensitive) match.
    if h == n {
        return Some(FuzzyMatch {
            score: 100_000,
            kind: MatchKind::Exact,
            positions: (0..h_original.len()).collect(),
        });
    }

    // 2. Prefix.
    if h.len() >= n.len() && h[..n.len()] == n[..] {
        let penalty = (h.len() - n.len()).min(60) as i32 * 4;
        return Some(FuzzyMatch {
            score: 88_000 - penalty,
            kind: MatchKind::Prefix,
            positions: (0..n.len()).collect(),
        });
    }

    // 3. Word-prefix: every needle character starts a word in the haystack.
    let mut word_positions = Vec::new();
    let mut ni = 0;
    for (i, c) in h.iter().enumerate() {
        if ni >= n.len() {
            break;
        }
        let at_boundary = i == 0 || is_separator(h[i - 1]);
        if at_boundary && *c == n[ni] {
            word_positions.push(i);
            ni += 1;
        }
    }
    if ni == n.len() {
        return Some(FuzzyMatch {
            score: 74_000 - (h.len().saturating_sub(n.len())).min(50) as i32 * 2,
            kind: MatchKind::WordPrefix,
            positions: word_positions,
        });
    }

    // 4. Substring.
    if let Some(pos) = find_subslice(&h, &n) {
        let penalty = pos.min(80) as i32 * 6;
        return Some(FuzzyMatch {
            score: 60_000 - penalty,
            kind: MatchKind::Substring,
            positions: (pos..pos + n.len()).collect(),
        });
    }

    // 5. Subsequence with contiguity and boundary bonuses.
    if let Some(m) = subsequence(&h, &n, &h_original) {
        return Some(m);
    }

    // 6. Typo tolerance: compare against the best-aligned window of similar length
    //    and against each word of the haystack.
    let max_dist = if n.len() <= 3 {
        1
    } else if n.len() <= 8 {
        1
    } else {
        2
    };
    let mut best: Option<(usize, usize)> = None; // (distance, start)
    for start in 0..h.len() {
        for len in n.len().saturating_sub(1)..=(n.len() + 1) {
            if start + len > h.len() {
                continue;
            }
            if let Some(d) = edit_distance(&n, &h[start..start + len], max_dist) {
                if best.map(|(bd, _)| d < bd).unwrap_or(true) {
                    best = Some((d, start));
                }
            }
        }
    }
    best.map(|(d, start)| {
        let len = n.len().min(h.len() - start);
        FuzzyMatch {
            score: 40_000 - d as i32 * 6_000 - start.min(40) as i32 * 20,
            kind: MatchKind::Approximate,
            positions: (start..start + len).collect(),
        }
    })
}

fn subsequence(h: &[char], n: &[char], original: &[char]) -> Option<FuzzyMatch> {
    let mut positions = Vec::with_capacity(n.len());
    let mut score = 20_000i32;
    let mut ni = 0;
    let mut last: Option<usize> = None;
    for (i, c) in h.iter().enumerate() {
        if ni >= n.len() {
            break;
        }
        if *c == n[ni] {
            if let Some(l) = last {
                if i == l + 1 {
                    score += 40;
                } else {
                    score -= ((i - l - 1) as i32 * 3).min(60);
                }
            }
            score += boundary_bonus(original, i);
            positions.push(i);
            last = Some(i);
            ni += 1;
        }
    }
    if ni == n.len() {
        // Prefer shorter haystacks: they are usually the more specific result.
        score -= (h.len() as i32).min(120);
        Some(FuzzyMatch {
            score,
            kind: MatchKind::Subsequence,
            positions,
        })
    } else {
        None
    }
}

fn find_subslice(hay: &[char], needle: &[char]) -> Option<usize> {
    if needle.len() > hay.len() {
        return None;
    }
    (0..=hay.len() - needle.len()).find(|&i| &hay[i..i + needle.len()] == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_beats_prefix_beats_substring() {
        let exact = match_score("code", "code").unwrap();
        let prefix = match_score("code", "code.exe").unwrap();
        let sub = match_score("code", "vscode").unwrap();
        assert_eq!(exact.kind, MatchKind::Exact);
        assert!(exact.score > prefix.score);
        assert!(prefix.score > sub.score);
    }

    #[test]
    fn is_case_insensitive() {
        let m = match_score("FIREFOX", "firefox.exe").unwrap();
        assert_eq!(m.kind, MatchKind::Prefix);
        assert_eq!(m.positions, vec![0, 1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn word_prefix_matches_initials() {
        let m = match_score("ps", "Photo Shop").unwrap();
        assert_eq!(m.kind, MatchKind::WordPrefix, "{m:?}");
        assert_eq!(m.positions, vec![0, 6]);
    }

    #[test]
    fn subsequence_matches_abbreviation() {
        let m = match_score("tskmgr", "Task Manager").unwrap();
        assert_eq!(m.kind, MatchKind::Subsequence);
        assert_eq!(m.positions.len(), 6);
    }

    #[test]
    fn tolerates_single_typo() {
        // A dropped letter is still a valid subsequence and should rank above a
        // pure typo match.
        let dropped = match_score("firefx", "Firefox").unwrap();
        assert_eq!(dropped.kind, MatchKind::Subsequence);
        // An inserted letter is not a subsequence, so it needs edit distance.
        let inserted = match_score("firefpx", "Firefox").unwrap();
        assert_eq!(inserted.kind, MatchKind::Approximate, "{inserted:?}");
        let transposed = match_score("explrorer", "explorer").unwrap();
        assert_eq!(transposed.kind, MatchKind::Approximate);
    }

    #[test]
    fn rejects_unrelated_strings() {
        assert!(match_score("zzzzqqq", "Task Manager").is_none());
        assert!(match_score("abc", "").is_none());
        assert!(match_score("", "anything").unwrap().score == 0);
    }

    #[test]
    fn edit_distance_is_bounded_and_correct() {
        let a: Vec<char> = "kitten".chars().collect();
        let b: Vec<char> = "sitting".chars().collect();
        assert_eq!(edit_distance(&a, &b, 3), Some(3));
        assert_eq!(edit_distance(&a, &b, 2), None);
        let c: Vec<char> = "ab".chars().collect();
        let d: Vec<char> = "ba".chars().collect();
        assert_eq!(edit_distance(&c, &d, 1), Some(1));
    }

    #[test]
    fn positions_point_at_real_characters() {
        let hay = "Aether File Manager";
        let m = match_score("afm", hay).unwrap();
        for p in &m.positions {
            assert!(*p < hay.chars().count());
        }
        assert_eq!(m.kind, MatchKind::WordPrefix);
    }

    #[test]
    fn shorter_haystack_ranks_higher_for_same_subsequence() {
        let short = match_score("aem", "aethermanager").unwrap();
        let long = match_score("aem", "aethermanagerextra").unwrap();
        assert_eq!(short.kind, MatchKind::Subsequence);
        assert_eq!(long.kind, MatchKind::Subsequence);
        assert!(
            short.score > long.score,
            "{} vs {}",
            short.score,
            long.score
        );
    }
}
