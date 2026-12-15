//! Spotting numbers in an answer that didn't come from a tool.
//!
//! The rule is that the model only repeats numbers the engine produced. This
//! checks it: every number in the answer must match a number in the tool
//! results, the player summary or the question, allowing for the rounding
//! people do ("1.5M" for 1,512,345). Small whole numbers (under 10) are
//! skipped, because lists and phrases like "3 options" are full of them.

use serde_json::Value;

/// A number as written in text, with how precisely it was written.
#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    pub text: String,
    pub value: f64,
    /// The size of the last digit written: 1.5M is precise to 100K.
    pub unit: f64,
    /// Written as an amount of GP: "1.5M", "450k", "825 gp", "300 coins".
    pub money: bool,
}

/// Which numbers in an answer must be backed by the data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumberCheck {
    /// Every number: for small models, whose memory of the game is unreliable.
    #[default]
    All,
    /// Only GP amounts: for frontier models, which know the game's fixed
    /// numbers (levels, XP, hit points) but can't know today's prices.
    Money,
}

/// Numbers in `answer` that none of `sources` back up.
pub fn ungrounded(answer: &str, sources: &[&str], values: &[&Value]) -> Vec<String> {
    ungrounded_with(answer, sources, values, NumberCheck::All)
}

/// [`ungrounded`], checking only the numbers `check` asks for.
pub fn ungrounded_with(
    answer: &str,
    sources: &[&str],
    values: &[&Value],
    check: NumberCheck,
) -> Vec<String> {
    let mut known: Vec<Written> = sources.iter().flat_map(|s| scan(s, true)).collect();
    for value in values {
        collect_json(value, &mut known);
    }
    numbers(answer)
        .into_iter()
        .filter(|n| check == NumberCheck::All || n.money)
        .filter(|n| !(n.value.fract() == 0.0 && n.value.abs() < 10.0))
        .filter(|n| {
            !known.iter().any(|k| {
                // Signs aren't read ("-13" is read as 13), so compare sizes.
                (n.value - k.value.abs()).abs() <= n.unit.max(k.unit)
                    // A percentage can be written as a fraction (0.02 = 2%).
                    || (n.value / 100.0 - k.value).abs() <= n.unit / 100.0
            })
        })
        .map(|n| n.text)
        .collect()
}

fn collect_json(value: &Value, out: &mut Vec<Written>) {
    match value {
        Value::Number(n) => {
            if let Some(v) = n.as_f64() {
                out.push(Written {
                    text: n.to_string(),
                    value: v,
                    unit: if v.fract() == 0.0 { 1.0 } else { 0.01 },
                    money: false,
                });
            }
        }
        Value::String(s) => out.extend(scan(s, true)),
        Value::Array(items) => items.iter().for_each(|v| collect_json(v, out)),
        Value::Object(map) => map.values().for_each(|v| collect_json(v, out)),
        _ => {}
    }
}

/// Every number written in `text`, outside links.
pub fn numbers(text: &str) -> Vec<Written> {
    scan(text, false)
}

/// `exact` treats trailing zeros as exact (for tool output); otherwise a
/// round number like 3,080,000 is taken as rounded to its last nonzero digit.
fn scan(text: &str, exact: bool) -> Vec<Written> {
    let text = strip_links(text);
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let starts_number = chars[i].is_ascii_digit()
            && (i == 0 || !(chars[i - 1].is_alphanumeric() || chars[i - 1] == '.'));
        if !starts_number {
            i += 1;
            continue;
        }
        let start = i;
        let mut int_part = String::new();
        while i < chars.len()
            && (chars[i].is_ascii_digit()
                || (chars[i] == ','
                    && i + 3 < chars.len() + 1
                    && chars
                        .get(i + 1..i + 4)
                        .is_some_and(|d| d.iter().all(char::is_ascii_digit))))
        {
            if chars[i] != ',' {
                int_part.push(chars[i]);
            }
            i += 1;
        }
        let mut decimals = String::new();
        if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
            i += 1;
            while i < chars.len() && chars[i].is_ascii_digit() {
                decimals.push(chars[i]);
                i += 1;
            }
        }
        // A digit glued to letters ("3a", "x2") isn't a quantity.
        let (scale, end) = suffix(&chars, i);
        if scale.is_none() && end < chars.len() && chars[end].is_alphabetic() {
            let word_end = (end..chars.len())
                .find(|&j| !chars[j].is_alphanumeric())
                .unwrap_or(chars.len());
            if word_end - end <= 2 {
                i = word_end;
                continue;
            }
        }
        let scale_value = scale.unwrap_or(1.0);
        let Ok(base) = format!(
            "{int_part}{}{decimals}",
            if decimals.is_empty() { "" } else { "." }
        )
        .parse::<f64>() else {
            i = end.max(start + 1);
            continue;
        };
        let value = base * scale_value;
        let unit = if !decimals.is_empty() {
            10f64.powi(-(decimals.len() as i32)) * scale_value
        } else if exact || value < 1000.0 {
            // Levels and counts are never rounded.
            scale_value
        } else {
            let zeros = int_part.len() - int_part.trim_end_matches('0').len();
            let zeros = zeros.min(int_part.len().saturating_sub(1));
            10f64.powi(zeros as i32) * scale_value
        };
        out.push(Written {
            text: chars[start..end]
                .iter()
                .collect::<String>()
                .trim()
                .to_string(),
            value,
            unit,
            money: scale.is_some() || names_money(&chars, end),
        });
        i = end.max(start + 1);
    }
    out
}

/// Whether "gp", "coins" or "gold" follows the number at `at`.
fn names_money(chars: &[char], at: usize) -> bool {
    let rest: String = chars[at..]
        .iter()
        .take(8)
        .collect::<String>()
        .to_lowercase();
    let rest = rest.trim_start();
    ["gp", "coins", "gold"].iter().any(|word| {
        rest.strip_prefix(word)
            .is_some_and(|after| after.chars().next().is_none_or(|c| !c.is_alphanumeric()))
    })
}

/// A multiplier after a number: `k`, `m`, `b`, `mil`, `million`, ...
fn suffix(chars: &[char], at: usize) -> (Option<f64>, usize) {
    let rest: String = chars[at..]
        .iter()
        .take(12)
        .collect::<String>()
        .to_lowercase();
    let glued = [
        ("k", 1e3),
        ("m", 1e6),
        ("b", 1e9),
        ("mil", 1e6),
        ("bil", 1e9),
    ];
    let words = [
        ("thousand", 1e3),
        ("million", 1e6),
        ("mil", 1e6),
        ("billion", 1e9),
    ];
    let word_end = |n: usize| chars.get(at + n).is_none_or(|c| !c.is_alphanumeric());
    for (s, v) in glued.iter().rev() {
        if rest.starts_with(s) && word_end(s.chars().count()) {
            return (Some(*v), at + s.chars().count());
        }
    }
    if let Some(after_space) = rest.strip_prefix(' ') {
        for (s, v) in words {
            if after_space.starts_with(s) && word_end(1 + s.chars().count()) {
                return (Some(v), at + 1 + s.chars().count());
            }
        }
    }
    (None, at)
}

fn strip_links(text: &str) -> String {
    text.split_whitespace()
        .map(
            |word| match word.find("http://").or_else(|| word.find("https://")) {
                Some(i) => &word[..i],
                None => word,
            },
        )
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn values(text: &str) -> Vec<f64> {
        numbers(text).into_iter().map(|n| n.value).collect()
    }

    #[test]
    fn reads_numbers_the_way_players_write_them() {
        assert_eq!(values("1,512,345 gp"), vec![1_512_345.0]);
        assert_eq!(values("about 1.5M/hr"), vec![1_500_000.0]);
        assert_eq!(values("450k each"), vec![450_000.0]);
        assert_eq!(values("2 million"), vec![2_000_000.0]);
        assert_eq!(values("level 70, then 99."), vec![70.0, 99.0]);
        assert_eq!(values("5 minutes ago"), vec![5.0]);
        assert_eq!(values("Prayer potion(4)"), vec![4.0]);
        assert!(values("https://oldschool.runescape.wiki/w/Item_123").is_empty());
        assert!(values("ab12 x2").is_empty());
    }

    #[test]
    fn rounding_is_allowed() {
        let tool = json!({"gp_per_hour": 3_082_331, "buy": 1_412_000});
        let t = &tool;
        assert!(ungrounded("It makes about 3.08M an hour.", &[], &[t]).is_empty());
        assert!(ungrounded("Roughly 3.1M/hr, the whip is 1.41M.", &[], &[t]).is_empty());
        assert!(ungrounded("It makes 3,082,331 gp/hr", &[], &[t]).is_empty());
        assert!(ungrounded("Around 3 million per hour.", &[], &[t]).is_empty());
    }

    #[test]
    fn money_check_ignores_game_numbers() {
        let tool = json!({"buy": 1_412_000});
        let t = &tool;
        let answer =
            "You need 46 Agility and 875 coins; the whip is 1.41M, a pie 2,500 gp, a bow 3.2M.";
        assert_eq!(
            ungrounded(answer, &[], &[t]),
            vec!["46", "875", "2,500", "3.2M"]
        );
        assert_eq!(
            ungrounded_with(answer, &[], &[t], NumberCheck::Money),
            vec!["875", "2,500", "3.2M"]
        );
    }

    #[test]
    fn invented_numbers_are_caught() {
        let tool = json!({"gp_per_hour": 3_082_331, "why": "70 Runecraft"});
        let t = &tool;
        assert_eq!(
            ungrounded("You need 77 Runecraft for 4.2M/hr.", &[], &[t]),
            vec!["77", "4.2M"]
        );
        // Numbers from the question or player summary are fine.
        assert!(
            ungrounded(
                "At 70 Runecraft and 85 Agility...",
                &["I have 85 agility"],
                &[t]
            )
            .is_empty()
        );
        // A negative tool number written with its minus sign.
        let margin = json!({"flip_margin_after_tax": -13});
        assert!(ungrounded("Flip margin: -13 GP", &[], &[&margin]).is_empty());
        // Small counts are ignored.
        assert!(ungrounded("Here are 3 options:", &[], &[]).is_empty());
    }
}
