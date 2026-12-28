//! Small formatting helpers shared by the sources and the UI.

/// Format a float with a fixed number of decimals and optional thousands separators.
pub fn format_number(value: f64, decimals: usize, group: bool) -> String {
    if !value.is_finite() {
        return "--".to_owned();
    }
    let negative = value < 0.0;
    let fixed = format!("{:.*}", decimals, value.abs());
    let (int_part, frac_part) = match fixed.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (fixed.as_str(), None),
    };
    let grouped = if group {
        let bytes = int_part.as_bytes();
        let mut out = String::with_capacity(int_part.len() + int_part.len() / 3);
        for (i, ch) in bytes.iter().enumerate() {
            if i > 0 && (bytes.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(*ch as char);
        }
        out
    } else {
        int_part.to_owned()
    };
    let mut out = String::new();
    if negative && value.abs() > 0.0 {
        out.push('-');
    }
    out.push_str(&grouped);
    if let Some(frac) = frac_part {
        out.push('.');
        out.push_str(frac);
    }
    out
}

/// `+0.79%` / `-1.20%` / `0.00%`.
pub fn format_change_pct(pct: f64) -> String {
    if !pct.is_finite() {
        return "--".to_owned();
    }
    let rounded = (pct * 100.0).round() / 100.0;
    if rounded > 0.0 {
        format!("+{rounded:.2}%")
    } else if rounded < 0.0 {
        format!("{rounded:.2}%")
    } else {
        "0.00%".to_owned()
    }
}

/// `+11.72` / `-0.34`.
pub fn format_signed(value: f64, decimals: usize) -> String {
    if !value.is_finite() {
        return "--".to_owned();
    }
    let rounded = if decimals == 0 {
        value.round()
    } else {
        let f = 10f64.powi(decimals as i32);
        (value * f).round() / f
    };
    if rounded > 0.0 {
        format!("+{:.*}", decimals, rounded)
    } else if rounded < 0.0 {
        format!("{:.*}", decimals, rounded)
    } else {
        format!("{:.*}", decimals, 0.0)
    }
}

/// Percentage change between two prices, or `None` when the base is unusable.
pub fn pct_change(price: f64, base: f64) -> Option<f64> {
    if base.abs() < f64::EPSILON || !price.is_finite() || !base.is_finite() {
        return None;
    }
    Some((price - base) / base * 100.0)
}

/// Parse a float that may carry a `%`, `+` or whitespace; empty / `--` is `None`.
pub fn parse_num(s: &str) -> Option<f64> {
    let t = s.trim().trim_end_matches('%').trim();
    if t.is_empty() || t == "--" || t == "-" {
        return None;
    }
    t.replace(',', "").parse::<f64>().ok().filter(|v| v.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_group_and_round() {
        assert_eq!(format_number(1498.12, 2, true), "1,498.12");
        assert_eq!(format_number(3704.5, 2, true), "3,704.50");
        assert_eq!(format_number(6.7051, 4, false), "6.7051");
        assert_eq!(format_number(-12.0, 1, false), "-12.0");
        assert_eq!(format_number(f64::NAN, 2, true), "--");
    }

    #[test]
    fn signed_and_percent_text() {
        assert_eq!(format_change_pct(0.7934), "+0.79%");
        assert_eq!(format_change_pct(-1.204), "-1.20%");
        assert_eq!(format_change_pct(0.0), "0.00%");
        assert_eq!(format_signed(11.72, 2), "+11.72");
        assert_eq!(format_signed(-0.34, 2), "-0.34");
        assert_eq!(format_signed(0.0, 2), "0.00");
    }

    #[test]
    fn parse_num_handles_api_strings() {
        assert_eq!(parse_num(" +0.64% "), Some(0.64));
        assert_eq!(parse_num("0.7280"), Some(0.728));
        assert_eq!(parse_num(""), None);
        assert_eq!(parse_num("--"), None);
        assert_eq!(parse_num("abc"), None);
    }
}
