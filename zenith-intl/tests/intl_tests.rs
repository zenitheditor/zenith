//! Unit & integration tests for `zenith-intl` using real SHA-256-verified
//! CLDR 49.1.0 + SIX ISO 4217 List One data.

use zenith_intl::date::{
    DateError, DateStyle, TimeStyle, format_date, format_time, parse_date_time,
};
use zenith_intl::decimal::{format_number, format_percent};
use zenith_intl::money::{
    CurrencyDigits, CurrencyDisplay, MAX_SAFE_JSON_INT, MoneyError, SignStyle, cldr_display_digits,
    format_money, format_money_with_digits, iso_minor_units, parse_minor_units_json_int,
    parse_minor_units_str,
};
use zenith_intl::plural::{PluralCategory, plural_category, select_plural_case};
use zenith_intl::{CLDR_VERSION, resolve_locale};

#[test]
fn expanded_edge_cases_18_digits_leap_day_years_offsets_indian_grouping() {
    let en_my = resolve_locale("en-MY").unwrap();
    let ta_in = resolve_locale("ta-IN").unwrap();
    let ar_eg = resolve_locale("ar-EG").unwrap();

    // 18-digit exact minor units (no float precision loss).
    assert_eq!(
        format_money(
            false,
            "123456789012345678",
            "MYR",
            en_my,
            CurrencyDisplay::Auto,
            SignStyle::Standard
        )
        .unwrap(),
        "RM\u{00a0}1,234,567,890,123,456.78"
    );
    // Negative 18-digit accounting.
    assert_eq!(
        format_money(
            true,
            "123456789012345678",
            "MYR",
            en_my,
            CurrencyDisplay::Auto,
            SignStyle::Accounting
        )
        .unwrap(),
        "(RM\u{00a0}1,234,567,890,123,456.78)"
    );
    // Indian grouping (10,000,000 -> 1,00,00,000).
    assert_eq!(
        zenith_intl::decimal::format_number("10000000", ta_in, None).unwrap(),
        "1,00,00,000"
    );
    // Leap day, 1999, 2100, and numeric offsets.
    let leap = parse_date_time("2024-02-29T00:00:00+08:00").unwrap();
    assert_eq!(format_date(&leap, en_my, DateStyle::Medium), "29 Feb 2024");
    let y1999 = parse_date_time("1999-12-31T23:59:00-05:00").unwrap();
    assert_eq!(format_date(&y1999, en_my, DateStyle::Medium), "31 Dec 1999");
    let y2100 = parse_date_time("2100-01-01T12:00:00+00:00").unwrap();
    assert_eq!(format_date(&y2100, en_my, DateStyle::Medium), "1 Jan 2100");
    assert_eq!(
        format_time(&y2100, en_my, TimeStyle::H12, None).unwrap(),
        "12:00\u{202f}pm"
    );
    assert_eq!(
        format_date(&leap, ar_eg, DateStyle::Short),
        "29\u{200f}/2\u{200f}/2024"
    );
}

#[test]
fn format_money_parts_reports_exact_integer_end_for_decimal_alignment() {
    let en_us = resolve_locale("en-US").unwrap();
    let jpy = zenith_intl::money::format_money_parts(
        false,
        "1234567",
        "JPY",
        en_us,
        CurrencyDisplay::Auto,
        SignStyle::Standard,
    )
    .unwrap();
    assert_eq!(jpy.text, "¥1,234,567");
    assert_eq!(&jpy.text[..jpy.integer_end], "¥1,234,567");

    let myr = zenith_intl::money::format_money_parts(
        false,
        "1250",
        "MYR",
        en_us,
        CurrencyDisplay::Auto,
        SignStyle::Standard,
    )
    .unwrap();
    assert_eq!(myr.text, "MYR\u{00a0}12.50");
    assert_eq!(&myr.text[..myr.integer_end], "MYR\u{00a0}12");
    assert_eq!(&myr.text[myr.integer_end..], ".50");

    let kwd = zenith_intl::money::format_money_parts(
        false,
        "1234",
        "KWD",
        en_us,
        CurrencyDisplay::Auto,
        SignStyle::Standard,
    )
    .unwrap();
    assert_eq!(kwd.text, "KWD\u{00a0}1.234");
    assert_eq!(&kwd.text[..kwd.integer_end], "KWD\u{00a0}1");
    assert_eq!(&kwd.text[kwd.integer_end..], ".234");

    let ar_eg = resolve_locale("ar-EG").unwrap();
    let ar_neg = zenith_intl::money::format_money_parts(
        true,
        "55000",
        "MYR",
        ar_eg,
        CurrencyDisplay::Auto,
        SignStyle::Standard,
    )
    .unwrap();
    assert_eq!(&ar_neg.text[ar_neg.integer_end..], ".00\u{00a0}MYR");
}

#[test]
fn ar_sa_and_ar_ae_and_latn_native_numbering_system() {
    let ar_sa = resolve_locale("ar-SA").unwrap();
    let ar_ae = resolve_locale("ar-AE").unwrap();
    assert!(ar_sa.default_native_digits, "CLDR ar-SA defaults to arab");
    assert!(!ar_ae.default_native_digits, "CLDR ar-AE defaults to latn");

    let sa_auto = zenith_intl::money::format_money_with_numbers(
        false,
        "450000",
        "MYR",
        ar_sa,
        CurrencyDisplay::Auto,
        SignStyle::Standard,
        zenith_intl::NumberingSystem::Auto,
    )
    .unwrap();
    assert!(sa_auto.text.contains("٤٬٥٠٠٫٠٠"), "got {:?}", sa_auto.text);

    let sa_latn = zenith_intl::money::format_money_with_numbers(
        false,
        "450000",
        "MYR",
        ar_sa,
        CurrencyDisplay::Auto,
        SignStyle::Standard,
        zenith_intl::NumberingSystem::Latn,
    )
    .unwrap();
    assert!(sa_latn.text.contains("4,500.00"), "got {:?}", sa_latn.text);

    let ae_auto = zenith_intl::money::format_money_with_numbers(
        false,
        "450000",
        "MYR",
        ar_ae,
        CurrencyDisplay::Auto,
        SignStyle::Standard,
        zenith_intl::NumberingSystem::Auto,
    )
    .unwrap();
    assert!(ae_auto.text.contains("4,500.00"), "got {:?}", ae_auto.text);

    let ae_native = zenith_intl::money::format_money_with_numbers(
        false,
        "450000",
        "MYR",
        ar_ae,
        CurrencyDisplay::Auto,
        SignStyle::Standard,
        zenith_intl::NumberingSystem::Native,
    )
    .unwrap();
    assert!(
        ae_native.text.contains("٤٬٥٠٠٫٠٠"),
        "got {:?}",
        ae_native.text
    );

    let dt = parse_date_time("2026-12-28").unwrap();
    assert_eq!(
        zenith_intl::date::format_date_with_numbers(
            &dt,
            ar_sa,
            DateStyle::Long,
            zenith_intl::NumberingSystem::Auto
        ),
        "٢٨ ديسمبر ٢٠٢٦"
    );
    assert_eq!(
        zenith_intl::date::format_date_with_numbers(
            &dt,
            ar_sa,
            DateStyle::Long,
            zenith_intl::NumberingSystem::Latn
        ),
        "28 ديسمبر 2026"
    );
    assert_eq!(
        zenith_intl::date::format_date_with_numbers(
            &dt,
            ar_ae,
            DateStyle::Long,
            zenith_intl::NumberingSystem::Auto
        ),
        "28 ديسمبر 2026"
    );
    assert_eq!(
        zenith_intl::date::format_date_with_numbers(
            &dt,
            ar_ae,
            DateStyle::Long,
            zenith_intl::NumberingSystem::Native
        ),
        "٢٨ ديسمبر ٢٠٢٦"
    );
}

#[test]
fn cldr_metadata_and_likely_subtags_resolve() {
    assert_eq!(CLDR_VERSION, "49.1.0");
    assert_eq!(resolve_locale("en").unwrap().tag, "en-US");
    assert_eq!(resolve_locale("ms").unwrap().tag, "ms-MY");
    assert_eq!(resolve_locale("ta").unwrap().tag, "ta-IN");
    assert_eq!(resolve_locale("zh").unwrap().tag, "zh-Hans-CN");
    assert_eq!(resolve_locale("zh-Hans").unwrap().tag, "zh-Hans-CN");
    assert_eq!(resolve_locale("ar").unwrap().tag, "ar-EG");
    assert!(resolve_locale("ar").unwrap().rtl);
    assert!(resolve_locale("xx-ZZ").is_none());
}

#[test]
fn regional_dates_and_grouping_match_cldr_49() {
    let dt = parse_date_time("2026-12-28T14:30:00+08:00").unwrap();
    assert_eq!(
        format_date(&dt, resolve_locale("en-US").unwrap(), DateStyle::Medium),
        "Dec 28, 2026"
    );
    assert_eq!(
        format_date(&dt, resolve_locale("en-SG").unwrap(), DateStyle::Medium),
        "28 Dec 2026"
    );
    assert_eq!(
        format_date(&dt, resolve_locale("ms-MY").unwrap(), DateStyle::Medium),
        "28 Dis 2026"
    );
    assert_eq!(
        format_date(&dt, resolve_locale("zh-Hans").unwrap(), DateStyle::Medium),
        "2026年12月28日"
    );
    // ar-EG uses RTL marks (U+200F) in date_medium.
    assert_eq!(
        format_date(&dt, resolve_locale("ar-EG").unwrap(), DateStyle::Medium),
        "28\u{200f}/12\u{200f}/2026"
    );
    assert_eq!(
        format_time(
            &dt,
            resolve_locale("en-SG").unwrap(),
            TimeStyle::H24,
            Some("MYT")
        )
        .unwrap(),
        "14:30 MYT"
    );
    // IANA zone name alone is refused.
    assert_eq!(
        parse_date_time("2026-12-28T14:30:00[Asia/Kuala_Lumpur]"),
        Err(DateError::TzNameUnsupported)
    );
    // ta-IN uses 3,2 grouping; ta-MY and ta-SG use 3,3.
    assert_eq!(
        format_number("1234567", resolve_locale("ta-IN").unwrap(), None).unwrap(),
        "12,34,567"
    );
    assert_eq!(
        format_number("1234567", resolve_locale("ta-MY").unwrap(), None).unwrap(),
        "1,234,567"
    );
    assert_eq!(
        format_number("1234567", resolve_locale("ta-SG").unwrap(), None).unwrap(),
        "1,234,567"
    );
}

#[test]
fn numbers_and_percents_never_round_silently_and_round_half_away() {
    let en = resolve_locale("en-US").unwrap();
    assert_eq!(
        format_number("1234.56789", en, None).unwrap(),
        "1,234.56789"
    );
    assert_eq!(format_percent("0.06", en, None).unwrap(), "6%");
    assert_eq!(format_percent("0.125", en, None).unwrap(), "12.5%");
    assert_eq!(format_percent("0.0625", en, None).unwrap(), "6.25%");
    assert_eq!(format_number("2.5", en, Some(0)).unwrap(), "3");
    assert_eq!(format_number("-2.5", en, Some(0)).unwrap(), "-3");
    assert_eq!(format_number("0.005", en, Some(2)).unwrap(), "0.01");
    assert_eq!(format_percent("0.0655", en, Some(1)).unwrap(), "6.6%");
}

#[test]
fn iso_minor_units_separate_from_cldr_display_and_no_value_loss() {
    // Official SIX ISO 4217 minor units (NEVER CLDR display digits).
    assert_eq!(iso_minor_units("IDR").unwrap(), 2);
    assert_eq!(iso_minor_units("IQD").unwrap(), 3);
    assert_eq!(iso_minor_units("JPY").unwrap(), 0);
    assert_eq!(iso_minor_units("KWD").unwrap(), 3);
    assert_eq!(iso_minor_units("MYR").unwrap(), 2);
    assert_eq!(iso_minor_units("CLF").unwrap(), 4);

    // CLDR short display digits differ for IDR (0) and IQD (0).
    assert_eq!(cldr_display_digits("IDR").unwrap(), 0);
    assert_eq!(cldr_display_digits("IQD").unwrap(), 0);
    assert_eq!(iso_minor_units("ABC"), Err(MoneyError::UnknownCurrency));
    assert_eq!(iso_minor_units("ZZZ"), Err(MoneyError::UnknownCurrency));
    assert_eq!(cldr_display_digits("ABC"), Err(MoneyError::UnknownCurrency));
    // Arabic negative currency keeps the same directional mark (U+200F, no extra LRM).
    let ar = resolve_locale("ar-EG").unwrap();
    assert_eq!(
        format_money(
            false,
            "450000",
            "MYR",
            ar,
            CurrencyDisplay::Auto,
            SignStyle::Standard
        )
        .unwrap(),
        "\u{200f}4,500.00\u{00a0}MYR"
    );
    // Matches ICU 78.3 byte-for-byte: ar-EG CLDR pattern emits RLM + minusSign (LRM + '-') + amount + NBSP + code.
    assert_eq!(
        format_money(
            true,
            "55000",
            "MYR",
            ar,
            CurrencyDisplay::Auto,
            SignStyle::Standard
        )
        .unwrap(),
        "\u{200f}\u{200e}-550.00\u{00a0}MYR"
    );

    let us = resolve_locale("en-US").unwrap();
    // Default exact ISO display preserves every minor digit.
    assert_eq!(
        format_money(
            false,
            "123456",
            "IDR",
            us,
            CurrencyDisplay::Code,
            SignStyle::Standard
        )
        .unwrap(),
        "IDR\u{00a0}1,234.56"
    );
    assert_eq!(
        format_money(
            false,
            "123450",
            "IQD",
            us,
            CurrencyDisplay::Code,
            SignStyle::Standard
        )
        .unwrap(),
        "IQD\u{00a0}123.450"
    );
    assert_eq!(
        format_money(
            false,
            "1500",
            "JPY",
            us,
            CurrencyDisplay::Code,
            SignStyle::Standard
        )
        .unwrap(),
        "JPY\u{00a0}1,500"
    );
    assert_eq!(
        format_money(
            false,
            "12345",
            "KWD",
            us,
            CurrencyDisplay::Code,
            SignStyle::Standard
        )
        .unwrap(),
        "KWD\u{00a0}12.345"
    );
    assert_eq!(
        format_money(
            false,
            "12345",
            "MYR",
            us,
            CurrencyDisplay::Code,
            SignStyle::Standard
        )
        .unwrap(),
        "MYR\u{00a0}123.45"
    );
    assert_eq!(
        format_money(
            false,
            "12345",
            "CLF",
            us,
            CurrencyDisplay::Code,
            SignStyle::Standard
        )
        .unwrap(),
        "CLF\u{00a0}1.2345"
    );

    // Short CLDR display succeeds ONLY when dropped minor digits are all zero.
    assert_eq!(
        format_money_with_digits(
            false,
            "123400",
            "IDR",
            us,
            CurrencyDisplay::Code,
            SignStyle::Standard,
            CurrencyDigits::DisplayShort,
        )
        .unwrap(),
        "IDR\u{00a0}1,234"
    );
    // Non-zero minor digits with DisplayShort => PrecisionLoss (refused in delivery).
    assert_eq!(
        format_money_with_digits(
            false,
            "123456",
            "IDR",
            us,
            CurrencyDisplay::Code,
            SignStyle::Standard,
            CurrencyDigits::DisplayShort,
        ),
        Err(MoneyError::PrecisionLoss)
    );
    assert_eq!(
        format_money_with_digits(
            false,
            "123450",
            "IQD",
            us,
            CurrencyDisplay::Code,
            SignStyle::Standard,
            CurrencyDigits::DisplayShort,
        ),
        Err(MoneyError::PrecisionLoss)
    );
}

#[test]
fn per_locale_symbols_accounting_and_safe_int_limit() {
    let us = resolve_locale("en-US").unwrap();
    let sg = resolve_locale("en-SG").unwrap();
    let my = resolve_locale("ms-MY").unwrap();

    // en-SG: SGD '$', USD 'US$'; en-US: USD '$'; ms-MY: MYR 'RM'.
    assert_eq!(
        format_money(
            false,
            "123450",
            "SGD",
            sg,
            CurrencyDisplay::Auto,
            SignStyle::Standard
        )
        .unwrap(),
        "$1,234.50"
    );
    assert_eq!(
        format_money(
            false,
            "123450",
            "USD",
            sg,
            CurrencyDisplay::Auto,
            SignStyle::Standard
        )
        .unwrap(),
        "US$1,234.50"
    );
    assert_eq!(
        format_money(
            false,
            "123450",
            "USD",
            us,
            CurrencyDisplay::Auto,
            SignStyle::Standard
        )
        .unwrap(),
        "$1,234.50"
    );
    assert_eq!(
        format_money(
            false,
            "123450",
            "MYR",
            my,
            CurrencyDisplay::Auto,
            SignStyle::Standard
        )
        .unwrap(),
        "RM\u{00a0}1,234.50"
    );
    assert_eq!(
        format_money(
            true,
            "500",
            "MYR",
            my,
            CurrencyDisplay::Auto,
            SignStyle::Accounting
        )
        .unwrap(),
        "(RM\u{00a0}5.00)"
    );
    assert_eq!(
        format_money(
            true,
            "0",
            "USD",
            us,
            CurrencyDisplay::Auto,
            SignStyle::Accounting
        )
        .unwrap(),
        "$0.00"
    );
    // Reject JSON number > 2^53; accept digit string beyond 2^53.
    assert_eq!(
        parse_minor_units_json_int(MAX_SAFE_JSON_INT + 1),
        Err(MoneyError::UnsafeJsonNumber)
    );
    let (neg, big) = parse_minor_units_str("999999999999999999").unwrap();
    assert!(!neg);
    assert_eq!(
        format_money(
            neg,
            &big,
            "USD",
            us,
            CurrencyDisplay::Auto,
            SignStyle::Standard
        )
        .unwrap(),
        "$9,999,999,999,999,999.99"
    );
}

#[test]
fn plurals_exact_first_missing_other_error_and_arabic_six_categories() {
    let en = resolve_locale("en-US").unwrap();
    assert_eq!(
        select_plural_case(en.plural_rules, 0, 0, &["=0", "one", "other"]).unwrap(),
        "=0"
    );
    assert_eq!(
        select_plural_case(en.plural_rules, 1, 0, &["=1", "one", "other"]).unwrap(),
        "=1"
    );
    assert_eq!(
        select_plural_case(en.plural_rules, 1, 0, &["one", "other"]).unwrap(),
        "one"
    );
    assert_eq!(
        select_plural_case(en.plural_rules, 2, 0, &["one", "other"]).unwrap(),
        "other"
    );
    assert_eq!(
        select_plural_case(en.plural_rules, 1, 0, &["one"]),
        Err("data.plural_missing_other")
    );

    let ar = resolve_locale("ar").unwrap();
    assert_eq!(plural_category(ar.plural_rules, 0, 0), PluralCategory::Zero);
    assert_eq!(plural_category(ar.plural_rules, 1, 0), PluralCategory::One);
    assert_eq!(plural_category(ar.plural_rules, 2, 0), PluralCategory::Two);
    assert_eq!(plural_category(ar.plural_rules, 5, 0), PluralCategory::Few);
    assert_eq!(
        plural_category(ar.plural_rules, 15, 0),
        PluralCategory::Many
    );
    assert_eq!(
        plural_category(ar.plural_rules, 100, 0),
        PluralCategory::Other
    );
}
