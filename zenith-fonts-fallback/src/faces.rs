//! The fallback chain manifest.

use crate::coverage;

/// One face of the fallback chain. Every face is upright (normal style).
#[derive(Debug, Clone, Copy)]
pub struct FallbackFace {
    /// The stable font id a Zenith provider assigns to the face:
    /// `"{family_kebab_lower}-{weight}-normal"`.
    pub id: &'static str,
    /// The file name under `fonts/`.
    pub file: &'static str,
    /// The family name in the face's name table.
    pub family: &'static str,
    /// The face weight.
    pub weight: u16,
    /// The SHA-256 hex digest of the file.
    pub sha256: &'static str,
    /// The embedded bytes, or `None` without the `embed` feature.
    pub bytes: Option<&'static [u8]>,
    /// The code points the face maps, as sorted inclusive ranges. Every
    /// build holds it, with or without the `embed` feature.
    coverage: &'static [(u32, u32)],
}

impl FallbackFace {
    /// `true` when this build embeds the face.
    #[must_use]
    pub fn is_embedded(&self) -> bool {
        self.bytes.is_some()
    }

    /// `true` when the face maps `ch` to a glyph. The test equals the one
    /// the shaper runs on the parsed face.
    #[must_use]
    pub fn covers(&self, ch: char) -> bool {
        let cp = u32::from(ch);
        self.coverage
            .binary_search_by(|&(start, end)| {
                if end < cp {
                    std::cmp::Ordering::Less
                } else if start > cp {
                    std::cmp::Ordering::Greater
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .is_ok()
    }
}

/// Expand to `Some(embedded::$name)` with the `embed` feature, else `None`.
macro_rules! embedded {
    ($name:ident) => {{
        #[cfg(feature = "embed")]
        let bytes = Some(crate::embedded::$name);
        #[cfg(not(feature = "embed"))]
        let bytes = None;
        bytes
    }};
}

macro_rules! embedded_indic {
    ($name:ident) => {{
        #[cfg(feature = "embed-indic")]
        let bytes = Some(crate::embedded::$name);
        #[cfg(not(feature = "embed-indic"))]
        let bytes = None;
        bytes
    }};
}

macro_rules! embedded_sea {
    ($name:ident) => {{
        #[cfg(feature = "embed-sea")]
        let bytes = Some(crate::embedded::$name);
        #[cfg(not(feature = "embed-sea"))]
        let bytes = None;
        bytes
    }};
}

/// The chain, in fallback order. Emoji is last, so a CJK or script face
/// wins for a symbol both cover.
///
/// A `static`, not a `const`: every use of a `const` copies the array.
static FACES: [FallbackFace; 20] = [
    FallbackFace {
        id: "noto-sans-arabic-400-normal",
        file: "NotoSansArabic-Regular.ttf",
        family: "Noto Sans Arabic",
        weight: 400,
        sha256: "bdca411e84c02a4fc78337f06babbb9384a4c125a49cd288bc10ec3711c5fe8b",
        bytes: embedded!(NOTO_SANS_ARABIC),
        coverage: &coverage::ARABIC,
    },
    FallbackFace {
        id: "noto-sans-arabic-700-normal",
        file: "NotoSansArabic-Bold.ttf",
        family: "Noto Sans Arabic",
        weight: 700,
        sha256: "4e5462d2e8be880317b9f49b5b2da109ddb6a3563d91cc604b67f3535832a555",
        bytes: embedded!(NOTO_SANS_ARABIC_BOLD),
        coverage: &coverage::ARABIC_BOLD,
    },
    FallbackFace {
        id: "noto-sans-hebrew-400-normal",
        file: "NotoSansHebrew-Regular.ttf",
        family: "Noto Sans Hebrew",
        weight: 400,
        sha256: "b2af525b860f344139e1fca57fe545f375a8ef3c6b1b0728bb51c7c86c870163",
        bytes: embedded!(NOTO_SANS_HEBREW),
        coverage: &coverage::HEBREW,
    },
    FallbackFace {
        id: "noto-sans-hebrew-700-normal",
        file: "NotoSansHebrew-Bold.ttf",
        family: "Noto Sans Hebrew",
        weight: 700,
        sha256: "da9226e886c245a7e11673c24dec82bded64d8574c1e1f03983bf89297d2aaa8",
        bytes: embedded!(NOTO_SANS_HEBREW_BOLD),
        coverage: &coverage::HEBREW_BOLD,
    },
    FallbackFace {
        id: "noto-sans-cjk-sc-400-normal",
        file: "NotoSansCJKsc-Fallback.otf",
        family: "Noto Sans CJK SC",
        weight: 400,
        sha256: "2e827dfaab2a1f3195c09fab6efd20e78f087069bb3f6bbaeac3692fde3ac128",
        bytes: embedded!(NOTO_SANS_CJK_SC),
        coverage: &coverage::CJK_SC,
    },
    FallbackFace {
        id: "noto-sans-tamil-400-normal",
        file: "NotoSansTamil-Regular.ttf",
        family: "Noto Sans Tamil",
        weight: 400,
        sha256: "3c0a186feb3c63c7f6d63e1511dcdc144e745ae09b98e217c83f3e317974f6f9",
        bytes: embedded!(NOTO_SANS_TAMIL),
        coverage: &coverage::TAMIL,
    },
    FallbackFace {
        id: "noto-sans-tamil-700-normal",
        file: "NotoSansTamil-Bold.ttf",
        family: "Noto Sans Tamil",
        weight: 700,
        sha256: "683682d585698b8b44da066d4903762d8aaa471bdffb919ac869753689ba3950",
        bytes: embedded!(NOTO_SANS_TAMIL_BOLD),
        coverage: &coverage::TAMIL_BOLD,
    },
    FallbackFace {
        id: "noto-sans-devanagari-400-normal",
        file: "NotoSansDevanagari-Regular.ttf",
        family: "Noto Sans Devanagari",
        weight: 400,
        sha256: "385e78e6359a9d88a0f243d53b1209d7548361ba2194e2b9ec779bcaa7e8949d",
        bytes: embedded_indic!(NOTO_SANS_DEVANAGARI),
        coverage: &coverage::DEVANAGARI,
    },
    FallbackFace {
        id: "noto-sans-devanagari-700-normal",
        file: "NotoSansDevanagari-Bold.ttf",
        family: "Noto Sans Devanagari",
        weight: 700,
        sha256: "19cc835a064c4af63e3c20feb54f5bf51dc25ffa52c0f493a23904572af8b26e",
        bytes: embedded_indic!(NOTO_SANS_DEVANAGARI_BOLD),
        coverage: &coverage::DEVANAGARI_BOLD,
    },
    FallbackFace {
        id: "noto-sans-bengali-400-normal",
        file: "NotoSansBengali-Regular.ttf",
        family: "Noto Sans Bengali",
        weight: 400,
        sha256: "6300c5370cd688b0641343de4c786de6d412bb6c578d129dae75e93a0322dcab",
        bytes: embedded_indic!(NOTO_SANS_BENGALI),
        coverage: &coverage::BENGALI,
    },
    FallbackFace {
        id: "noto-sans-bengali-700-normal",
        file: "NotoSansBengali-Bold.ttf",
        family: "Noto Sans Bengali",
        weight: 700,
        sha256: "7ad632c41ae1ac0931bfffb703470df0fd03e76bcb78f1fcd023d35fbed5ea8e",
        bytes: embedded_indic!(NOTO_SANS_BENGALI_BOLD),
        coverage: &coverage::BENGALI_BOLD,
    },
    FallbackFace {
        id: "noto-sans-thai-400-normal",
        file: "NotoSansThai-Regular.ttf",
        family: "Noto Sans Thai",
        weight: 400,
        sha256: "404ddfb5ed0aaa6b6ec8a85700d682978992062d67da93903967b56cbd9a4acc",
        bytes: embedded_sea!(NOTO_SANS_THAI),
        coverage: &coverage::THAI,
    },
    FallbackFace {
        id: "noto-sans-thai-700-normal",
        file: "NotoSansThai-Bold.ttf",
        family: "Noto Sans Thai",
        weight: 700,
        sha256: "2b67cfb22337a868c6c85709e648ea30c79e0a7c530a5fc169a73d3f461d7c52",
        bytes: embedded_sea!(NOTO_SANS_THAI_BOLD),
        coverage: &coverage::THAI_BOLD,
    },
    FallbackFace {
        id: "noto-sans-lao-400-normal",
        file: "NotoSansLao-Regular.ttf",
        family: "Noto Sans Lao",
        weight: 400,
        sha256: "4a64d40850990992913d4be44b2e87a93d52f76882c1f0c0755edcb12ec57aa2",
        bytes: embedded_sea!(NOTO_SANS_LAO),
        coverage: &coverage::LAO,
    },
    FallbackFace {
        id: "noto-sans-lao-700-normal",
        file: "NotoSansLao-Bold.ttf",
        family: "Noto Sans Lao",
        weight: 700,
        sha256: "b6275642ccc7f773b59f67b3240f939342d89ddadc98e0a6c3ebca2e2ce10e19",
        bytes: embedded_sea!(NOTO_SANS_LAO_BOLD),
        coverage: &coverage::LAO_BOLD,
    },
    FallbackFace {
        id: "noto-sans-myanmar-400-normal",
        file: "NotoSansMyanmar-Regular.ttf",
        family: "Noto Sans Myanmar",
        weight: 400,
        sha256: "9dd2bc76a822a974efce803a4b07302d14d01d5c1fa9e33a258d15a9cb513a7d",
        bytes: embedded_sea!(NOTO_SANS_MYANMAR),
        coverage: &coverage::MYANMAR,
    },
    FallbackFace {
        id: "noto-sans-myanmar-700-normal",
        file: "NotoSansMyanmar-Bold.ttf",
        family: "Noto Sans Myanmar",
        weight: 700,
        sha256: "0f20a5e23dfa2efd0fd98b384d8c1c6ab379810985b79e0ae4369936dec6897b",
        bytes: embedded_sea!(NOTO_SANS_MYANMAR_BOLD),
        coverage: &coverage::MYANMAR_BOLD,
    },
    FallbackFace {
        id: "noto-sans-khmer-400-normal",
        file: "NotoSansKhmer-Regular.ttf",
        family: "Noto Sans Khmer",
        weight: 400,
        sha256: "5c1ec068352f1e1fe8e7a3218230360d054e104d377ef40c0423b17c34c3c259",
        bytes: embedded_sea!(NOTO_SANS_KHMER),
        coverage: &coverage::KHMER,
    },
    FallbackFace {
        id: "noto-sans-khmer-700-normal",
        file: "NotoSansKhmer-Bold.ttf",
        family: "Noto Sans Khmer",
        weight: 700,
        sha256: "2c622badc8c31ace01705c48924d8466f6e28c841a9bc81f276a950b4d6cf91d",
        bytes: embedded_sea!(NOTO_SANS_KHMER_BOLD),
        coverage: &coverage::KHMER_BOLD,
    },
    FallbackFace {
        id: "noto-emoji-400-normal",
        file: "NotoEmoji-Regular.ttf",
        family: "Noto Emoji",
        weight: 400,
        sha256: "73cd897c832fa39bb7f78f8aa3f039e298734873653b3351de49c90839f976db",
        bytes: embedded!(NOTO_EMOJI),
        coverage: &coverage::EMOJI,
    },
];

/// Every fallback face, in chain order, whether or not this build embeds it.
#[must_use]
pub fn fallback_faces() -> &'static [FallbackFace] {
    &FACES
}

/// The face the shaper picks for `ch` when no other face covers it: the
/// first face in chain order that covers `ch`. `None` when no face does.
///
/// A host that does not embed the chain fetches this face's file. With
/// the faces registered in chain order, it then shapes `ch` as a build
/// that embeds every face.
#[must_use]
pub fn fallback_face_for(ch: char) -> Option<&'static FallbackFace> {
    FACES.iter().find(|f| f.covers(ch))
}

/// The fallback face whose file name is `file`, in any case.
#[must_use]
pub fn fallback_face_by_file(file: &str) -> Option<&'static FallbackFace> {
    FACES.iter().find(|f| f.file.eq_ignore_ascii_case(file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_follow_the_family_weight_scheme() {
        for face in fallback_faces() {
            let base = face.family.to_lowercase().replace(' ', "-");
            assert_eq!(face.id, format!("{base}-{}-normal", face.weight));
        }
    }

    #[test]
    fn lookup_by_file_ignores_case() {
        let face = fallback_face_by_file("notoemoji-regular.ttf").expect("found");
        assert_eq!(face.family, "Noto Emoji");
        assert!(fallback_face_by_file("NotoColorEmoji.ttf").is_none());
    }

    #[test]
    fn each_script_maps_to_its_face() {
        let cases = [
            ('ع', "NotoSansArabic-Regular.ttf"),
            ('ש', "NotoSansHebrew-Regular.ttf"),
            ('你', "NotoSansCJKsc-Fallback.otf"),
            ('안', "NotoSansCJKsc-Fallback.otf"),
            ('こ', "NotoSansCJKsc-Fallback.otf"),
            ('क', "NotoSansDevanagari-Regular.ttf"),
            ('ক', "NotoSansBengali-Regular.ttf"),
            ('ก', "NotoSansThai-Regular.ttf"),
            ('ກ', "NotoSansLao-Regular.ttf"),
            ('က', "NotoSansMyanmar-Regular.ttf"),
            ('ក', "NotoSansKhmer-Regular.ttf"),
            ('😀', "NotoEmoji-Regular.ttf"),
        ];
        for (ch, file) in cases {
            let face = fallback_face_for(ch).map(|f| f.file);
            assert_eq!(face, Some(file), "{ch}");
        }
    }

    #[test]
    fn uncovered_code_points_map_to_no_face() {
        // A private-use code point and an unassigned plane-3 code point.
        assert!(fallback_face_for('\u{E000}').is_none());
        assert!(fallback_face_for('\u{3FFFD}').is_none());
    }

    #[test]
    fn range_ends_are_covered_and_gaps_are_not() {
        for face in fallback_faces() {
            assert!(!face.coverage.is_empty(), "{}", face.file);
            for pair in face.coverage.windows(2) {
                let (s0, e0) = pair[0];
                let (s1, _) = pair[1];
                assert!(
                    s0 <= e0 && e0 + 1 < s1,
                    "{}: unsorted or touching",
                    face.file
                );
                // The code point after a range is not covered (a surrogate is no char).
                if let Some(gap) = char::from_u32(e0 + 1) {
                    assert!(!face.covers(gap), "{} U+{:04X}", face.file, e0 + 1);
                }
            }
            for &(start, end) in face.coverage {
                for cp in [start, end] {
                    let ch = char::from_u32(cp).expect("range end is a char");
                    assert!(face.covers(ch), "{} U+{cp:04X}", face.file);
                }
            }
        }
    }

    #[test]
    #[cfg(not(feature = "embed"))]
    fn no_face_is_embedded_without_the_feature() {
        assert!(fallback_faces().iter().all(|f| !f.is_embedded()));
    }
}
