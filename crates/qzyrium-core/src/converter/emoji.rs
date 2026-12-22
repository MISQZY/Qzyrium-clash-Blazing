use crate::atomic::write_atomic;
use crate::net::{read_response_capped, shared_client};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Decode exactly one regional-indicator pair, without changing its display text.
pub fn flag_code(flag: &str) -> Option<String> {
    let mut chars = flag.trim_end_matches('\u{fe0f}').chars();
    let pair = [chars.next()?, chars.next()?];
    if chars.next().is_some() || !pair.iter().all(|c| ('\u{1f1e6}'..='\u{1f1ff}').contains(c)) {
        return None;
    }
    Some(
        pair.map(|c| (b'A' + (c as u32 - 0x1f1e6) as u8) as char)
            .into_iter()
            .collect(),
    )
}

pub fn country_flag(code: &str) -> Option<String> {
    if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    code.bytes()
        .map(|b| char::from_u32(0x1f1e6 + u32::from(b.to_ascii_uppercase() - b'A')))
        .collect()
}

/// Use the same grapheme boundaries and Unicode properties as Electron's emojiParts.
pub fn split_emoji_segments(text: &str) -> Vec<(bool, String)> {
    use unicode_segmentation::UnicodeSegmentation;
    static EMOJI: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"[\p{Extended_Pictographic}\p{Regional_Indicator}\x{20e3}]").unwrap()
    });
    if text.is_empty() {
        return Vec::new();
    }
    if text.is_ascii() || !EMOJI.is_match(text) {
        return vec![(false, text.to_owned())];
    }
    let mut parts = Vec::new();
    let mut start = 0;
    for (offset, cluster) in text.grapheme_indices(true) {
        if EMOJI.is_match(cluster) {
            if start < offset {
                parts.push((false, text[start..offset].to_owned()));
            }
            parts.push((true, cluster.to_owned()));
            start = offset + cluster.len();
        }
    }
    if start < text.len() {
        parts.push((false, text[start..].to_owned()));
    }
    parts
}

/// Hex codepoint filename stem for a Twemoji SVG asset (matching Electron `emojiAsset`).
pub fn emoji_hex_id(emoji: &str) -> String {
    let has_zwj = emoji.contains('\u{200D}');
    emoji
        .chars()
        .filter(|&c| has_zwj || c != '\u{FE0F}')
        .map(|c| format!("{:x}", c as u32))
        .collect::<Vec<_>>()
        .join("-")
}

/// Local cache path for a Twemoji SVG glyph (`<emoji_dir>/<hex>.svg`).
pub fn emoji_cache_path(emoji: &str, emoji_dir: &Path) -> PathBuf {
    emoji_dir.join(format!("{}.svg", emoji_hex_id(emoji)))
}

/// Download and cache a Twemoji SVG glyph matching Electron `lib/emoji.ts`.
pub async fn download_emoji_svg(emoji: &str, emoji_dir: &Path) -> Result<PathBuf> {
    let hex = emoji_hex_id(emoji);
    if hex.is_empty() || hex.len() > 64 {
        bail!("Invalid or overlong emoji codepoint sequence");
    }
    let dest = emoji_dir.join(format!("{}.svg", hex));
    if dest.exists()
        && std::fs::metadata(&dest)
            .map(|m| m.len() > 0)
            .unwrap_or(false)
    {
        return Ok(dest);
    }
    let _ = std::fs::create_dir_all(emoji_dir);
    let url = format!(
        "https://cdn.jsdelivr.net/gh/jdecked/twemoji@16.0.1/assets/svg/{}.svg",
        hex
    );
    let client = shared_client()?;
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(10))
        .send()
        .await?
        .error_for_status()?;
    const MAX_EMOJI_BYTES: usize = 512 * 1024;
    let bytes = read_response_capped(resp, MAX_EMOJI_BYTES).await?;
    super::logos::validate_svg_payload(&bytes)
        .context("Fetched emoji SVG failed security validation")?;
    let dest_clone = dest.clone();
    tokio::task::spawn_blocking(move || write_atomic(&dest_clone, &bytes, false))
        .await
        .context("Emoji save task panicked")??;
    Ok(dest)
}

#[cfg(test)]
mod emoji_tests {
    use super::*;

    #[test]
    fn flags_are_whole_graphemes_and_preserve_original_names() {
        let de = country_flag("de").unwrap();
        let jp = country_flag("JP").unwrap();
        let name = format!("A{de}{jp}\u{fe0f} B");
        let parts = split_emoji_segments(&name);
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[1], (true, de));
        assert_eq!(flag_code(&parts[2].1).as_deref(), Some("JP"));
        assert_eq!(emoji_hex_id(&parts[2].1), "1f1ef-1f1f5");
        assert_eq!(parts.into_iter().map(|(_, s)| s).collect::<String>(), name);
        assert!(flag_code("\u{1f1e6}").is_none());
        assert!(country_flag("U1").is_none());
        assert!(country_flag("USA").is_none());
    }

    #[test]
    fn subdivision_flags_zwj_and_keycaps_stay_intact() {
        for emoji in [
            "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
            "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}",
            "1\u{fe0f}\u{20e3}",
        ] {
            assert_eq!(split_emoji_segments(emoji), vec![(true, emoji.to_owned())]);
        }
        assert_eq!(
            split_emoji_segments("DE -> JP"),
            vec![(false, "DE -> JP".into())]
        );
    }

    #[test]
    fn emoji_svg_validation_accepts_twemoji_and_rejects_active_svg() {
        let valid = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 36"><path fill="#3B88C3" d="M36 27a4 4 0 0 1-4 4H4z"/></svg>"##;
        assert!(super::super::logos::validate_svg_payload(valid).is_ok());

        for bad in [
            b"<svg><script>alert(1)</script></svg>".as_slice(),
            b"<svg onload=\"alert(1)\"><path d=\"M0 0\"/></svg>".as_slice(),
            b"<svg><use href=\"#x\"/></svg>".as_slice(),
            b"<svg><image href=\"https://evil/x\"/></svg>".as_slice(),
        ] {
            assert!(super::super::logos::validate_svg_payload(bad).is_err());
        }
    }
}
