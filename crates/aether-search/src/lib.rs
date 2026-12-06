//! # AETHER Search
//!
//! Everything the launcher needs to turn keystrokes into a ranked, actionable list:
//! fuzzy matching with typo tolerance, frecency-aware ranking, an inline calculator,
//! offline unit/currency conversion and natural date arithmetic.
//!
//! This crate never touches the OS. Providers live in `aether-indexer` (files),
//! `aether-apps` (applications) and `aether-platform` (shell commands/settings).

pub mod datetime;
pub mod fuzzy;
pub mod math;
pub mod query;
pub mod rank;
pub mod units;

pub use fuzzy::{edit_distance, match_score, FuzzyMatch, MatchKind};
pub use query::{Mode, ParsedQuery};
pub use rank::{Candidate, Kind, MatchVia, Ranker, Scored};

/// A fully resolved inline answer (calculator, conversion or date).
#[derive(Clone, Debug, PartialEq)]
pub struct InlineAnswer {
    pub text: String,
    pub detail: String,
}

/// Try every inline provider in priority order. Returns `None` when the query is
/// not an expression, conversion or date phrase.
pub fn inline_answer(
    query: &str,
    today: datetime::Date,
    currency: &units::CurrencyTable,
) -> Option<InlineAnswer> {
    let q = query.trim();
    if q.is_empty() {
        return None;
    }
    if let Some(result) = units::parse_and_convert(q) {
        return match result {
            Ok(c) => Some(InlineAnswer {
                text: format!("{} {}", math::format_result(c.value), c.unit),
                detail: "unit conversion".into(),
            }),
            Err(e) => Some(InlineAnswer {
                text: e.to_string(),
                detail: "conversion error".into(),
            }),
        };
    }
    if let Some((amount, from, to)) = currency.parse(q) {
        if let Some(v) = currency.convert(amount, &from, &to) {
            return Some(InlineAnswer {
                text: format!("{} {}", math::format_result(v), to),
                detail: format!(
                    "{from} -> {to}, rates as of {} ({})",
                    currency.as_of, currency.source
                ),
            });
        }
    }
    if let Some(text) = datetime::parse_date_query(q, today) {
        return Some(InlineAnswer {
            text,
            detail: "date calculation".into(),
        });
    }
    if math::looks_like_expression(q) {
        return match math::evaluate(q) {
            Ok(v) => Some(InlineAnswer {
                text: math::format_result(v),
                detail: "calculator".into(),
            }),
            Err(e) => Some(InlineAnswer {
                text: e.to_string(),
                detail: "calculator error".into(),
            }),
        };
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datetime::Date;

    fn table() -> units::CurrencyTable {
        units::CurrencyTable::offline_snapshot("2026-01-01")
    }

    #[test]
    fn routes_each_inline_provider() {
        let today = Date::new(2026, 12, 6);
        let t = table();
        assert_eq!(inline_answer("2+2", today, &t).unwrap().text, "4");
        assert!(inline_answer("10 km to mi", today, &t)
            .unwrap()
            .text
            .contains("mi"));
        assert!(inline_answer("$100 in eur", today, &t)
            .unwrap()
            .text
            .contains("EUR"));
        assert!(inline_answer("days until 2027-01-01", today, &t).is_some());
        assert!(inline_answer("firefox", today, &t).is_none());
    }

    #[test]
    fn currency_answers_are_labelled_with_their_snapshot() {
        let today = Date::new(2026, 12, 6);
        let answer = inline_answer("$10 in gbp", today, &table()).unwrap();
        assert!(answer.detail.contains("2026-01-01"));
        assert!(answer.detail.contains("offline"));
    }
}
