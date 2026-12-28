//! Compile-time bytes of the fallback faces, gated by `embed`, `embed-indic`, and `embed-sea`.

#[cfg(feature = "embed")]
pub(crate) const NOTO_SANS_ARABIC: &[u8] = include_bytes!("../fonts/NotoSansArabic-Regular.ttf");
#[cfg(feature = "embed")]
pub(crate) const NOTO_SANS_ARABIC_BOLD: &[u8] = include_bytes!("../fonts/NotoSansArabic-Bold.ttf");
#[cfg(feature = "embed")]
pub(crate) const NOTO_SANS_HEBREW: &[u8] = include_bytes!("../fonts/NotoSansHebrew-Regular.ttf");
#[cfg(feature = "embed")]
pub(crate) const NOTO_SANS_HEBREW_BOLD: &[u8] = include_bytes!("../fonts/NotoSansHebrew-Bold.ttf");
#[cfg(feature = "embed")]
pub(crate) const NOTO_SANS_CJK_SC: &[u8] = include_bytes!("../fonts/NotoSansCJKsc-Fallback.otf");
#[cfg(feature = "embed")]
pub(crate) const NOTO_SANS_TAMIL: &[u8] = include_bytes!("../fonts/NotoSansTamil-Regular.ttf");
#[cfg(feature = "embed")]
pub(crate) const NOTO_SANS_TAMIL_BOLD: &[u8] = include_bytes!("../fonts/NotoSansTamil-Bold.ttf");
#[cfg(feature = "embed")]
pub(crate) const NOTO_EMOJI: &[u8] = include_bytes!("../fonts/NotoEmoji-Regular.ttf");

// Opt-in Indic pack (`embed-indic`, 854,092 B).
#[cfg(feature = "embed-indic")]
pub(crate) const NOTO_SANS_DEVANAGARI: &[u8] =
    include_bytes!("../fonts/NotoSansDevanagari-Regular.ttf");
#[cfg(feature = "embed-indic")]
pub(crate) const NOTO_SANS_DEVANAGARI_BOLD: &[u8] =
    include_bytes!("../fonts/NotoSansDevanagari-Bold.ttf");
#[cfg(feature = "embed-indic")]
pub(crate) const NOTO_SANS_BENGALI: &[u8] = include_bytes!("../fonts/NotoSansBengali-Regular.ttf");
#[cfg(feature = "embed-indic")]
pub(crate) const NOTO_SANS_BENGALI_BOLD: &[u8] =
    include_bytes!("../fonts/NotoSansBengali-Bold.ttf");

// Opt-in Southeast Asian pack (`embed-sea`, 771,264 B).
#[cfg(feature = "embed-sea")]
pub(crate) const NOTO_SANS_THAI: &[u8] = include_bytes!("../fonts/NotoSansThai-Regular.ttf");
#[cfg(feature = "embed-sea")]
pub(crate) const NOTO_SANS_THAI_BOLD: &[u8] = include_bytes!("../fonts/NotoSansThai-Bold.ttf");
#[cfg(feature = "embed-sea")]
pub(crate) const NOTO_SANS_LAO: &[u8] = include_bytes!("../fonts/NotoSansLao-Regular.ttf");
#[cfg(feature = "embed-sea")]
pub(crate) const NOTO_SANS_LAO_BOLD: &[u8] = include_bytes!("../fonts/NotoSansLao-Bold.ttf");
#[cfg(feature = "embed-sea")]
pub(crate) const NOTO_SANS_MYANMAR: &[u8] = include_bytes!("../fonts/NotoSansMyanmar-Regular.ttf");
#[cfg(feature = "embed-sea")]
pub(crate) const NOTO_SANS_MYANMAR_BOLD: &[u8] =
    include_bytes!("../fonts/NotoSansMyanmar-Bold.ttf");
#[cfg(feature = "embed-sea")]
pub(crate) const NOTO_SANS_KHMER: &[u8] = include_bytes!("../fonts/NotoSansKhmer-Regular.ttf");
#[cfg(feature = "embed-sea")]
pub(crate) const NOTO_SANS_KHMER_BOLD: &[u8] = include_bytes!("../fonts/NotoSansKhmer-Bold.ttf");
