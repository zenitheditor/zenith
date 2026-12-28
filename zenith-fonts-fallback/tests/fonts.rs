//! The embedded fonts match the pinned digests, parse, and cover the
//! scripts the chain exists for.
#![cfg(feature = "embed")]

use sha2::{Digest, Sha256};
use zenith_fonts_fallback::fallback_faces;

fn bytes_of(file: &str) -> &'static [u8] {
    fallback_faces()
        .iter()
        .find(|f| f.file == file)
        .and_then(|f| f.bytes)
        .expect("embedded face")
}

#[test]
fn embedded_bytes_hash_to_the_pinned_sha256() {
    for face in fallback_faces() {
        let Some(bytes) = face.bytes else {
            continue;
        };
        let digest = format!("{:x}", Sha256::digest(bytes));
        assert_eq!(digest, face.sha256, "{}", face.file);
    }
}

#[test]
fn every_face_parses_with_its_family_and_weight() {
    for face in fallback_faces() {
        let Some(bytes) = face.bytes else {
            continue;
        };
        let parsed = ttf_parser::Face::parse(bytes, 0).expect(face.file);
        let family = parsed
            .names()
            .into_iter()
            .filter(|n| n.name_id == ttf_parser::name_id::FAMILY && n.is_unicode())
            .find_map(|n| n.to_string())
            .expect("family name");
        assert_eq!(family, face.family, "{}", face.file);
        assert_eq!(parsed.weight().to_number(), face.weight, "{}", face.file);
        assert!(!parsed.is_italic(), "{}", face.file);
    }
}

#[test]
fn chain_order_is_arabic_hebrew_cjk_emoji() {
    let families: Vec<&str> = fallback_faces().iter().map(|f| f.family).collect();
    assert_eq!(
        families,
        [
            "Noto Sans Arabic",
            "Noto Sans Arabic",
            "Noto Sans Hebrew",
            "Noto Sans Hebrew",
            "Noto Sans CJK SC",
            "Noto Sans Tamil",
            "Noto Sans Tamil",
            "Noto Sans Devanagari",
            "Noto Sans Devanagari",
            "Noto Sans Bengali",
            "Noto Sans Bengali",
            "Noto Sans Thai",
            "Noto Sans Thai",
            "Noto Sans Lao",
            "Noto Sans Lao",
            "Noto Sans Myanmar",
            "Noto Sans Myanmar",
            "Noto Sans Khmer",
            "Noto Sans Khmer",
            "Noto Emoji"
        ]
    );
}

#[test]
fn each_face_covers_its_script() {
    let cases = [
        ("NotoSansArabic-Regular.ttf", "عربى"),
        ("NotoSansHebrew-Regular.ttf", "עברית"),
        ("NotoSansCJKsc-Fallback.otf", "你好안녕こんにちは。"),
        ("NotoSansTamil-Regular.ttf", "தமிழ்"),
        ("NotoEmoji-Regular.ttf", "😀"),
    ];
    for (file, text) in cases {
        let face = ttf_parser::Face::parse(bytes_of(file), 0).expect(file);
        for ch in text.chars() {
            assert!(face.glyph_index(ch).is_some(), "{file} lacks {ch}");
        }
    }
}

fn check_coverage_slice(files: &[&str]) {
    for face in fallback_faces().iter().filter(|f| files.contains(&f.file)) {
        let Some(bytes) = face.bytes else {
            continue;
        };
        let parsed = ttf_parser::Face::parse(bytes, 0).expect(face.file);
        for ch in (0..=u32::from(char::MAX)).filter_map(char::from_u32) {
            assert_eq!(
                face.covers(ch),
                parsed.glyph_index(ch).is_some(),
                "{} U+{:04X}",
                face.file,
                u32::from(ch)
            );
        }
    }
}

#[test]
fn coverage_table_matches_cmap_arabic_hebrew() {
    check_coverage_slice(&[
        "NotoSansArabic-Regular.ttf",
        "NotoSansArabic-Bold.ttf",
        "NotoSansHebrew-Regular.ttf",
        "NotoSansHebrew-Bold.ttf",
    ]);
}

#[test]
fn coverage_table_matches_cmap_cjk_tamil_emoji() {
    check_coverage_slice(&[
        "NotoSansCJKsc-Fallback.otf",
        "NotoSansTamil-Regular.ttf",
        "NotoSansTamil-Bold.ttf",
        "NotoEmoji-Regular.ttf",
    ]);
}

#[test]
fn coverage_table_matches_cmap_indic() {
    check_coverage_slice(&[
        "NotoSansDevanagari-Regular.ttf",
        "NotoSansDevanagari-Bold.ttf",
        "NotoSansBengali-Regular.ttf",
        "NotoSansBengali-Bold.ttf",
    ]);
}

#[test]
fn coverage_table_matches_cmap_sea() {
    check_coverage_slice(&[
        "NotoSansThai-Regular.ttf",
        "NotoSansThai-Bold.ttf",
        "NotoSansLao-Regular.ttf",
        "NotoSansLao-Bold.ttf",
        "NotoSansMyanmar-Regular.ttf",
        "NotoSansMyanmar-Bold.ttf",
        "NotoSansKhmer-Regular.ttf",
        "NotoSansKhmer-Bold.ttf",
    ]);
}

/// Real sentences from Universal Declaration of Human Rights (UDHR) Article 1
/// (OHCHR, https://www.ohchr.org/en/universal-declaration-of-human-rights),
/// exercising conjuncts, vowel matras, tone marks, and stacked signs.
#[test]
#[cfg(feature = "embed-extended")]
fn udhr_article_1_covered_by_extended_fonts() {
    let cases = [
        (
            "NotoSansDevanagari-Regular.ttf",
            "सभी मनुष्यों को गौरव और अधिकारों के मामले में जन्मजात स्वतन्त्रता और समानता प्राप्त है।",
        ),
        (
            "NotoSansBengali-Regular.ttf",
            "সমস্ত মানুষ স্বাধীনভাবে সমান মর্যাদা এবং অধিকার নিয়ে জন্মগ্রহণ করে।",
        ),
        (
            "NotoSansThai-Regular.ttf",
            "มนุษย์ทั้งปวงเกิดมามีอิสระและเสมอภาคกันในศักดิ์ศรีและสิทธิ",
        ),
        (
            "NotoSansLao-Regular.ttf",
            "ມະນຸດທຸກຄົນເກີດມາມີອິດສະຫຼະ ແລະສະເໝີພາບກັນໃນກຽດສັກສີ ແລະສິດ",
        ),
        (
            "NotoSansMyanmar-Regular.ttf",
            "လူတိုင်းသည် တူညီလွတ်လပ်သော ဂုဏ်သိက္ခာဖြင့် လည်းကောင်း၊ တူညီလွတ်လပ်သော အခွင့်အရေးများဖြင့် လည်းကောင်း၊ မွေးဖွားလာသူများ ဖြစ်သည်။",
        ),
        (
            "NotoSansKhmer-Regular.ttf",
            "មនុស្សទាំងអស់កើតមកមានសេរីភាព និងភាពស្មើគ្នាក្នុងសិទ្ធិ និងសេចក្តីថ្លៃថ្នូរ។",
        ),
    ];
    for (file, text) in cases {
        let face = ttf_parser::Face::parse(bytes_of(file), 0).expect(file);
        for ch in text.chars().filter(|c| !c.is_whitespace()) {
            assert!(
                face.glyph_index(ch).is_some(),
                "{file} lacks UDHR char {ch:?} (U+{:04X})",
                ch as u32
            );
        }
    }
}

#[test]
fn face_for_a_char_is_the_first_face_that_maps_it() {
    let parsed: Vec<(&zenith_fonts_fallback::FallbackFace, ttf_parser::Face<'_>)> =
        fallback_faces()
            .iter()
            .filter_map(|f| {
                f.bytes
                    .map(|b| (f, ttf_parser::Face::parse(b, 0).expect(f.file)))
            })
            .collect();
    for ch in "عש你안こ😀©→€A".chars() {
        let first = parsed
            .iter()
            .find(|(_, p)| p.glyph_index(ch).is_some())
            .map(|(f, _)| f.file);
        let got = zenith_fonts_fallback::fallback_face_for(ch).map(|f| f.file);
        assert_eq!(got, first, "{ch}");
    }
}
