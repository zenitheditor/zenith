//! Compile-time bytes of the fallback faces, with the `embed` feature.

/// Noto Sans Arabic Regular, instanced at weight 400, width 100.
pub(crate) const NOTO_SANS_ARABIC: &[u8] = include_bytes!("../fonts/NotoSansArabic-Regular.ttf");
/// Noto Sans Arabic Bold (hinted), weight 700 (OFL-1.1).
pub(crate) const NOTO_SANS_ARABIC_BOLD: &[u8] = include_bytes!("../fonts/NotoSansArabic-Bold.ttf");
/// Noto Sans Hebrew Regular, instanced at weight 400, width 100.
pub(crate) const NOTO_SANS_HEBREW: &[u8] = include_bytes!("../fonts/NotoSansHebrew-Regular.ttf");
/// Noto Sans Hebrew Bold (hinted), weight 700 (OFL-1.1).
pub(crate) const NOTO_SANS_HEBREW_BOLD: &[u8] = include_bytes!("../fonts/NotoSansHebrew-Bold.ttf");
/// Noto Sans CJK SC Regular, subset to `fonts/cjk-sc-codepoints.txt`.
pub(crate) const NOTO_SANS_CJK_SC: &[u8] = include_bytes!("../fonts/NotoSansCJKsc-Fallback.otf");
/// Noto Sans Tamil Regular (hinted), weight 400 (OFL-1.1, see `fonts/OFL-NotoSansTamil.txt`).
pub(crate) const NOTO_SANS_TAMIL: &[u8] = include_bytes!("../fonts/NotoSansTamil-Regular.ttf");
/// Noto Sans Tamil Bold (hinted), weight 700 (OFL-1.1, see `fonts/OFL-NotoSansTamil.txt`).
pub(crate) const NOTO_SANS_TAMIL_BOLD: &[u8] = include_bytes!("../fonts/NotoSansTamil-Bold.ttf");
/// Noto Emoji (monochrome), instanced at weight 400.
pub(crate) const NOTO_EMOJI: &[u8] = include_bytes!("../fonts/NotoEmoji-Regular.ttf");
