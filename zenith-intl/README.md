# `zenith-intl`

Deterministic, zero-float, CLDR-table-driven internationalization helpers for Zenith.

All locale, currency, decimal, and date rules live in `src/data_generated.rs`, generated from **CLDR 49.1.0** and **SIX ISO 4217 List One** by `scripts/generate_cldr.py`. No runtime ICU dependency; same bytes in produce the same bytes out on any machine.

## Supported locales (42)

- **English:** `en-US`, `en-MY`, `en-SG`, `en-GB`, `en-IN` (lakhs/crores `12,34,567.8`), `en-AU`, `en-CA`
- **Arabic (RTL):** `ar-SA`, `ar-AE`, `ar-EG`, `ar-QA`, `ar-KW`, `ar-BH`, `ar-OM`
- **Malay & Southeast Asia:** `ms-MY`, `ms-SG`, `id-ID`, `th-TH`, `vi-VN`, `fil-PH`
- **East Asia:** `zh-Hans-CN`, `zh-Hans-SG`, `zh-Hans-MY`, `zh-Hant-TW`, `zh-Hant-HK`, `ja-JP`, `ko-KR`
- **South Asia:** `ta-IN`, `ta-MY`, `ta-SG`, `hi-IN`
- **Europe:** `de-DE`, `de-AT`, `de-CH`, `fr-FR`, `es-ES`, `it-IT`, `nl-NL`, `pt-BR`, `pt-PT`, `pl-PL`, `tr-TR`

Table size: `src/data_generated.rs` is `64,322 B` (~`63 KB`; `+33,294 B` / `+32.5 KB` for the 27 locales added beyond the initial 15).

Regenerate and verify against local CLDR 49.1.0 files:

```bash
python3 zenith-intl/scripts/generate_cldr.py --cldr-dir /path/to/cldr-49.1.0 --out zenith-intl/src/data_generated.rs
python3 zenith-intl/scripts/generate_cldr.py --cldr-dir /path/to/cldr-49.1.0 --out zenith-intl/src/data_generated.rs --check
```

## Document attributes & span formats

```kdl
zenith version=1 locale="ar-SA" numbers="auto" {
  project id="intl.example" name="Payslip Example"
  tokens format="zenith-token-v1" {
    token id="color.bg" type="color" value="#ffffff"
    token id="color.ink" type="color" value="#18181b"
    token id="type.body" type="dimension" value=(px)14
  }
  styles {}
  document id="doc.example" title="Payslip" {
    page id="p1" w=(px)400 h=(px)260 background=(token)"color.bg" {
      text id="money" x=(px)20 y=(px)20 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {
        span "0" data-ref="net" format="currency"
      }
      text id="qty" x=(px)20 y=(px)60 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {
        span "0" data-ref="qty" format="number" precision=1
      }
      text id="rate" x=(px)20 y=(px)100 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {
        span "0" data-ref="rate" format="percent" precision=1
      }
      text id="dt" x=(px)20 y=(px)140 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" {
        span "0" data-ref="dt" format="date" date-style="long"
      }
      field id="f1" type="page-number" x=(px)20 y=(px)180 w=(px)360 h=(px)30 font-size=(token)"type.body" fill=(token)"color.ink" align="start"
    }
  }
}
```

### Rules

- **`locale` validation:** unknown document locales emit a hard `document.invalid_locale` error listing all 42 supported tags.
- **`numbers="auto|latn|native"`:** `auto` (default) follows CLDR `defaultNumberingSystem` for `doc.locale` (e.g. `ar-SA` → Arabic-Indic digits `٠..=٩`, `ar-AE` → Western digits `0..=9`). Absent `doc.locale` defaults to Western digits. Explicit `latn` / `native` overrides `auto`.
- **Exact decimal arithmetic:** `currency`, `number`, and `percent` use base-10 string/integer arithmetic (no `f64`), rounding **half away from zero**.
- **Currency isolation:** currency codes come strictly from data (`{"amount_minor": "450000", "currency": "SAR"}`), never from language. Passing `precision` on a locale-aware `currency` span is rejected with `data.currency_precision_forbidden`.
- **Paragraph direction:** explicit `direction="..."` wins. Otherwise only non-data-formatted literal spans vote (so codes like `SAR` or CLDR LRM marks around `%` never flip an RTL cell). When no literal span votes, the document direction (`page-progression="rtl"` or RTL `doc.locale`) applies.
- **PDF `/Lang`:** PDF export populates the Catalog `/Lang` entry from `--lang` / `RenderOptions::lang`, falling back to `doc.locale`.
- **Long table pagination (`paginate=#true`):** tables with explicit `column width=(px)...` (or `footer-rows`) use the $O(N)$ single-layout fast path. Tables with auto-width columns and no `footer-rows` keep per-page layout so existing documents remain byte-identical.
- **Mixed Arabic/Latin row spacing:** Arabic (`NotoSansArabic` `hhea` `2.112em`) has a taller ascent than Latin (`NotoSans` `hhea` `1.362em`), so mixed-script rows align to the taller baseline (`~4–5 px` lower). Set an explicit fixed `line-height` token on the table style when uniform row pitch is desired.

## Table aggregates & verification

```kdl
table id="lines" paginate=#true repeat-header=#true header-rows=1 {
  aggregate id="net" op="sum" field="net_amount"
  aggregate id="items_n" op="count"
  verify aggregate="net" expected="expected_net"
  column width=(px)240
  column width=(px)120
  row {
    cell { text id="h0" { span "Item" } }
    cell h-align="end" { text id="h1" { span "Net" } }
  }
  row repeat="items" {
    cell { text id="rc0" { span "Sample" data-ref="item.name" } }
    cell h-align="end" { text id="rc1" { span "0" data-ref="item.net_amount" format="currency" } }
  }
}
field id="bf" type="aggregate" target="lines.net" scope="brought-forward" x=(px)20 y=(px)252 w=(px)110 h=(px)18
field id="pg" type="aggregate" target="lines.net" scope="page" x=(px)140 y=(px)252 w=(px)110 h=(px)18
field id="rn" type="aggregate" target="lines.net" scope="running" x=(px)260 y=(px)252 w=(px)110 h=(px)18
```

- **Column independence:** moving, renaming, or hiding columns never changes which values are summed or checked.
- **No formulas:** Zenith adds supplied exact `i128` minor units (never floats, never rounding) and checks declared equalities.
- **Scope definitions:** `running(p) = brought-forward(p) + page(p)`; `brought-forward(p) = running(p - 1)`; `running(last) = whole table`.
- **Repeated rows only:** header and footer rows never count; a hand-written body row in an aggregate table is an error naming the row number.
- **No leaked values:** aggregate and `verify` diagnostics report only table id, aggregate id, field path, row number, and error code.

## License

CLDR data is redistributed under the Unicode License v3 (`CLDR-LICENSE.txt`).
