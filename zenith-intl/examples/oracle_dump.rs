//! Prints deterministic JSON lines for all 13 locales across numbers,
//! percentages, currencies, dates, times, and plurals so
//! `scripts/compare_icu.mjs` can compare `zenith-intl` (CLDR 49.1.0) against
//! ICU (`Intl.*`).

use zenith_intl::data_generated::LOCALES;
use zenith_intl::date::{
    CivilDateTime, DateStyle, TimeStyle, format_date, format_time, parse_date_time,
};
use zenith_intl::decimal::{format_number, format_percent};
use zenith_intl::money::{
    CurrencyDisplay, SignStyle, format_money, iso_minor_units, parse_minor_units_str,
};
use zenith_intl::plural::plural_category;

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn main() {
    let numbers = [
        "0",
        "1",
        "-1",
        "1234.5",
        "-1234.56",
        "9999999.99",
        "0.005",
        "1.235",
        "1234567.89",
    ];
    let precisions: &[Option<usize>] = &[None, Some(0), Some(2), Some(3), Some(4)];
    let currencies = [
        ("USD", "123456"),
        ("MYR", "123456"),
        ("SGD", "123456"),
        ("JPY", "12345"),
        ("KWD", "123456"),
        ("IDR", "123456"),
        ("IQD", "123456"),
        ("CLF", "123456"),
        ("MYR", "-500"),
        ("USD", "0"),
    ];
    let dates = ["2026-01-05", "2026-09-15", "2026-12-28"];
    let times = [
        "2026-12-28T00:05:00Z",
        "2026-12-28T09:30:00Z",
        "2026-12-28T14:30:00Z",
        "2026-12-28T23:59:00Z",
    ];

    for loc in LOCALES {
        for &n in &numbers {
            for &p in precisions {
                if let Ok(v) = format_number(n, loc, p) {
                    println!(
                        "{{\"kind\":\"number\",\"locale\":\"{}\",\"in\":\"{}\",\"prec\":{},\"got\":{}}}",
                        loc.tag,
                        n,
                        p.map(|x| x.to_string())
                            .unwrap_or_else(|| "null".to_owned()),
                        json_str(&v)
                    );
                }
            }
        }
        for &pct in &["0", "0.06", "0.1234", "-0.055", "1.5"] {
            for &p in &[None, Some(0), Some(2)] {
                if let Ok(v) = format_percent(pct, loc, p) {
                    println!(
                        "{{\"kind\":\"percent\",\"locale\":\"{}\",\"in\":\"{}\",\"prec\":{},\"got\":{}}}",
                        loc.tag,
                        pct,
                        p.map(|x| x.to_string())
                            .unwrap_or_else(|| "null".to_owned()),
                        json_str(&v)
                    );
                }
            }
        }
        for &(ccy, amt) in &currencies {
            for (sn, sign) in [
                ("standard", SignStyle::Standard),
                ("accounting", SignStyle::Accounting),
            ] {
                match parse_minor_units_str(amt).and_then(|(neg, digits)| {
                    let mu = iso_minor_units(ccy)?;
                    format_money(neg, &digits, ccy, loc, CurrencyDisplay::Auto, sign)
                        .map(|v| (v, mu))
                }) {
                    Ok((v, mu)) => println!(
                        "{{\"kind\":\"money\",\"locale\":\"{}\",\"ccy\":\"{}\",\"minor\":\"{}\",\"iso_minor\":{},\"sign\":\"{}\",\"got\":{}}}",
                        loc.tag,
                        ccy,
                        amt,
                        mu,
                        sn,
                        json_str(&v)
                    ),
                    Err(e) => println!(
                        "{{\"kind\":\"error\",\"locale\":\"{}\",\"ccy\":\"{}\",\"minor\":\"{}\",\"err\":\"{e:?}\"}}",
                        loc.tag, ccy, amt
                    ),
                }
            }
        }
        for &ds in &dates {
            let d: CivilDateTime = parse_date_time(ds).unwrap();
            for (sn, st) in [
                ("short", DateStyle::Short),
                ("medium", DateStyle::Medium),
                ("long", DateStyle::Long),
            ] {
                let v = format_date(&d, loc, st);
                println!(
                    "{{\"kind\":\"date\",\"locale\":\"{}\",\"style\":\"{}\",\"y\":{},\"m\":{},\"d\":{},\"got\":{}}}",
                    loc.tag,
                    sn,
                    d.year,
                    d.month,
                    d.day,
                    json_str(&v)
                );
            }
        }
        for &ts in &times {
            let dt = parse_date_time(ts).unwrap();
            for (sn, st) in [("24h", TimeStyle::H24), ("12h", TimeStyle::H12)] {
                if let Ok(v) = format_time(&dt, loc, st, None) {
                    println!(
                        "{{\"kind\":\"time\",\"locale\":\"{}\",\"style\":\"{}\",\"h\":{},\"min\":{},\"got\":{}}}",
                        loc.tag,
                        sn,
                        dt.hour.unwrap_or(0),
                        dt.minute.unwrap_or(0),
                        json_str(&v)
                    );
                }
            }
        }
        for n in 0..=200u64 {
            let cat = plural_category(loc.plural_rules, n, 0).as_str();
            println!(
                "{{\"kind\":\"plural\",\"locale\":\"{}\",\"n\":{},\"got\":\"{}\"}}",
                loc.tag, n, cat
            );
        }
    }
}
