//! Small shared helpers.

use sha2::{Digest, Sha256};

/// The SHA-256 of text in small letters, as `ubl_sha256` and `xml_sha256` store it.
pub fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The SHA-256 of bytes.
pub fn sha256_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// The first `n` characters of a text.
pub fn take_chars(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

/// `1, true, yes, y, on` mean yes.
pub fn bool_env(value: &str, default: bool) -> bool {
    let raw = if value.trim().is_empty() {
        if default { "true" } else { "false" }
    } else {
        value
    };
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "y" | "on"
    )
}

/// Encode a positive integer as a 5-character base36 ProgressivoInvio.
pub fn progressivo_from_id(n: i64) -> String {
    const BASE36: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut x = n.max(1);
    let mut chars = Vec::new();
    while x > 0 {
        chars.push(BASE36[(x % 36) as usize] as char);
        x /= 36;
    }
    let s: String = chars.into_iter().rev().collect();
    let s = if s.is_empty() { "1".to_owned() } else { s };
    if s.len() >= 5 {
        s[s.len() - 5..].to_owned()
    } else {
        format!("{s:0>5}")
    }
}

/// A percentage with at least two and up to four decimals.
pub fn rate_text(rate: twb_core::Dec4) -> String {
    let mut text = twb_taxes::words::rate_text(rate);
    // `rate_text` uses the shortest exact form; keep at most four decimals.
    if let Some((whole, frac)) = text.split_once('.') {
        let frac: String = frac.chars().take(4).collect();
        let trimmed = frac.trim_end_matches('0');
        let padded = if trimmed.len() < 2 {
            format!("{trimmed:0<2}")
        } else {
            trimmed.to_owned()
        };
        text = format!("{whole}.{padded}");
    }
    text
}

/// A percentage sent with the currency's decimals at least, and at most four.
pub fn rate_text_currency(rate: twb_core::Dec4, currency_decimals: u32) -> String {
    twb_core::rate_text(rate, currency_decimals)
}

/// A rate or a quantity: as many decimals as it has, at least two and at most four.
pub fn quantity_text(value: twb_core::Dec4) -> String {
    twb_core::rate_text(value, 2)
}

/// A unit price: as many decimals as it has, at least the currency's and at most four.
pub fn price_rate_text(value: twb_core::Dec4, currency_decimals: u32) -> String {
    twb_core::rate_text(value, currency_decimals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progressivo_is_five_base36_characters() {
        assert_eq!(progressivo_from_id(1), "00001");
        assert_eq!(progressivo_from_id(12345).len(), 5);
    }
}
