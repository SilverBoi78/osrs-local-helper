//! Short number formats shared by the tools and slash commands.

/// GP the way players write it: 950, 12.4K, 1.41M, 2.05B.
pub fn gp(amount: i64) -> String {
    let sign = if amount < 0 { "-" } else { "" };
    let n = amount.unsigned_abs() as f64;
    let (value, suffix) = if n >= 1e9 {
        (n / 1e9, "B")
    } else if n >= 1e6 {
        (n / 1e6, "M")
    } else if n >= 1e4 {
        (n / 1e3, "K")
    } else {
        return format!("{sign}{}", thousands(amount.unsigned_abs()));
    };
    let digits = if value >= 100.0 {
        0
    } else if value >= 10.0 {
        1
    } else {
        2
    };
    let text = format!("{value:.digits$}");
    let text = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    };
    format!("{sign}{text}{suffix}")
}

/// 1234567 -> "1,234,567".
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(gp(950), "950");
        assert_eq!(gp(9_999), "9,999");
        assert_eq!(gp(12_400), "12.4K");
        assert_eq!(gp(1_412_000), "1.41M");
        assert_eq!(gp(3_000_000), "3M");
        assert_eq!(gp(-250_000), "-250K");
        assert_eq!(gp(2_050_000_000), "2.05B");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
}
