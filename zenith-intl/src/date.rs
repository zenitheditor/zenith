//! Civil date/time and explicit-offset instant formatting (NO TZ database!).
//! IANA time zone names alone are rejected with `DateError::TzNameUnsupported`.

use crate::LocaleData;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateStyle {
    Short,
    Medium,
    Long,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeStyle {
    H24,
    H12,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateError {
    InvalidDate,
    TzNameUnsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CivilDateTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: Option<u8>,
    pub minute: Option<u8>,
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Parse `"YYYY-MM-DD"`, `"YYYY-MM-DDTHH:MM[:SS]"`, or an instant with an
/// explicit numeric offset (`+08:00`, `-05:00`, `Z`). Rejects IANA zone names.
pub fn parse_date_time(raw: &str) -> Result<CivilDateTime, DateError> {
    if raw.contains('/') {
        return Err(DateError::TzNameUnsupported);
    }
    let (date_part, rest) = match raw.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (raw, None),
    };
    let mut dp = date_part.split('-');
    let year: i32 = dp
        .next()
        .ok_or(DateError::InvalidDate)?
        .parse()
        .map_err(|_| DateError::InvalidDate)?;
    let month: u8 = dp
        .next()
        .ok_or(DateError::InvalidDate)?
        .parse()
        .map_err(|_| DateError::InvalidDate)?;
    let day: u8 = dp
        .next()
        .ok_or(DateError::InvalidDate)?
        .parse()
        .map_err(|_| DateError::InvalidDate)?;
    if dp.next().is_some()
        || !(1..=12).contains(&month)
        || day < 1
        || day > days_in_month(year, month)
    {
        return Err(DateError::InvalidDate);
    }
    let Some(t_raw) = rest else {
        return Ok(CivilDateTime {
            year,
            month,
            day,
            hour: None,
            minute: None,
        });
    };
    // Strip trailing Z or ±HH:MM offset; reject alphabetic zone names.
    let time_only = if let Some(stripped) = t_raw.strip_suffix('Z') {
        stripped
    } else if let Some(pos) = t_raw.find(['+', '-']) {
        let off = &t_raw[pos + 1..];
        let mut op = off.split(':');
        let oh: u8 = op
            .next()
            .ok_or(DateError::InvalidDate)?
            .parse()
            .map_err(|_| DateError::InvalidDate)?;
        let om: u8 = op
            .next()
            .ok_or(DateError::InvalidDate)?
            .parse()
            .map_err(|_| DateError::InvalidDate)?;
        if op.next().is_some() || oh > 23 || om > 59 {
            return Err(DateError::InvalidDate);
        }
        &t_raw[..pos]
    } else if t_raw.bytes().any(|b| b.is_ascii_alphabetic()) {
        return Err(DateError::TzNameUnsupported);
    } else {
        t_raw
    };
    let mut tp = time_only.split(':');
    let hour: u8 = tp
        .next()
        .ok_or(DateError::InvalidDate)?
        .parse()
        .map_err(|_| DateError::InvalidDate)?;
    let minute: u8 = tp
        .next()
        .ok_or(DateError::InvalidDate)?
        .parse()
        .map_err(|_| DateError::InvalidDate)?;
    if let Some(sec_s) = tp.next() {
        let sec: u8 = sec_s
            .split('.')
            .next()
            .unwrap_or(sec_s)
            .parse()
            .map_err(|_| DateError::InvalidDate)?;
        if sec > 60 {
            return Err(DateError::InvalidDate);
        }
    }
    if tp.next().is_some() || hour > 23 || minute > 59 {
        return Err(DateError::InvalidDate);
    }
    Ok(CivilDateTime {
        year,
        month,
        day,
        hour: Some(hour),
        minute: Some(minute),
    })
}

/// Format a civil date honoring [`crate::NumberingSystem`] (`Auto` follows CLDR
/// `defaultNumberingSystem`, `Latn` keeps Western digits, `Native` uses
/// Eastern Arabic-Indic digits for RTL locales).
pub fn format_date_with_numbers(
    dt: &CivilDateTime,
    locale: &LocaleData,
    style: DateStyle,
    numbers: crate::NumberingSystem,
) -> String {
    let raw = format_date(dt, locale, style);
    let use_native = match numbers {
        crate::NumberingSystem::Auto => locale.default_native_digits,
        crate::NumberingSystem::Latn => false,
        crate::NumberingSystem::Native => locale.rtl,
    };
    if use_native {
        crate::money::to_arabic_indic(&raw)
    } else {
        raw
    }
}

pub fn format_date(dt: &CivilDateTime, locale: &LocaleData, style: DateStyle) -> String {
    let tpl = match style {
        DateStyle::Short => locale.date_short,
        DateStyle::Medium => locale.date_medium,
        DateStyle::Long => locale.date_long,
    };
    let idx = (dt.month - 1) as usize;
    let yy = format!("{:02}", dt.year.rem_euclid(100));
    tpl.replace("{mmmm}", locale.months_long[idx])
        .replace("{mmm}", locale.months_short[idx])
        .replace("{mm}", &format!("{:02}", dt.month))
        .replace("{m}", &dt.month.to_string())
        .replace("{dd}", &format!("{:02}", dt.day))
        .replace("{d}", &dt.day.to_string())
        .replace("{yy}", &yy)
        .replace("{y}", &dt.year.to_string())
}

pub fn format_time(
    dt: &CivilDateTime,
    locale: &LocaleData,
    style: TimeStyle,
    zone_label: Option<&str>,
) -> Result<String, DateError> {
    let (hour, minute) = match (dt.hour, dt.minute) {
        (Some(h), Some(m)) => (h, m),
        _ => return Err(DateError::InvalidDate),
    };
    let mut out = match style {
        TimeStyle::H24 => locale
            .time_24h
            .replace("{HH}", &format!("{hour:02}"))
            .replace("{MM}", &format!("{minute:02}")),
        TimeStyle::H12 => {
            let ampm = if hour < 12 { locale.am } else { locale.pm };
            let h12 = match hour % 12 {
                0 => 12,
                n => n,
            };
            locale
                .time_12h
                .replace("{h}", &h12.to_string())
                .replace("{MM}", &format!("{minute:02}"))
                .replace("{ampm}", ampm)
        }
    };
    if let Some(label) = zone_label
        && !label.is_empty()
    {
        out.push(' ');
        out.push_str(label);
    }
    Ok(out)
}
