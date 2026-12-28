# zenith-intl

Deterministic, zero-float, zero-dependency locale formatting driven by SHA-256-verified
CLDR `49.1.0` and SIX ISO 4217 List One tables (`src/data_generated.rs`, licence:
`CLDR-LICENSE.txt`).

## Supported Locales (15)

`en-US`, `en-MY`, `en-SG`, `en-GB`, `ms-MY`, `ms-SG`, `zh-Hans-CN`, `zh-Hans-SG`,
`zh-Hans-MY`, `ta-IN`, `ta-MY`, `ta-SG`, `ar-EG`, `ar-SA`, `ar-AE`.

Bare language tags resolve through CLDR likely subtags (`en` → `en-US`, `ms` → `ms-MY`,
`ta` → `ta-IN`, `zh` → `zh-Hans-CN`, `ar` → `ar-EG`).

## Alignment & Formatting in `.zen` Documents

- **Logical alignment (recommended):** `align="start"` / `align="end"` follow the document
  direction (`page-progression="rtl"` on the root `zenith` node).
- **Physical alignment:** `align="left"` / `align="right"` always stay at the physical
  left/right edge in both LTR and RTL (matching CSS).
- **Decimal alignment:** `h-align="decimal"` and `align="decimal"` align table amounts
  using the exact `FormattedAmount::integer_end` byte offset from
  `zenith_intl::money::format_money_parts` and real `rustybuzz` glyph advances — never
  guessing whether `,` or `.` is thousands or fractional. Widest amount sits flush at the
  outer end edge (right in LTR, left in RTL).
- **Currency data:** language decides *how* an amount is written; data decides *which*
  currency (`{ "amount_minor": "450000", "currency": "MYR" }`). Unknown ISO 4217 codes
  return `MoneyError::UnknownCurrency`. Omitting `precision` on locale-aware currency
  preserves exact ISO minor units; passing `precision` with locale-aware currency emits
  `data.currency_precision_forbidden`.
- **Arabic numbering systems (`NumberingSystem`):** `Auto` follows CLDR
  `defaultNumberingSystem` (`arab` for `ar-EG` and `ar-SA`, `latn` for `ar-AE`). Authors
  may override with `Latn` (`4,500.00`) or `Native` (`٤٬٥٠٠٫٠٠`).
- **Bold fallback warning:** `font.weight_fallback` (Warning) is emitted when a fallback
  face's weight differs from the requested weight by `>= 200` (e.g. bold CJK falling back
  to Regular 400; Arabic, Hebrew, and Tamil ship bundled OFL-1.1 Bold faces).

## Example

```kdl
zenith version=1 page-progression="rtl" {
  project id="example.payslip" name="Payslip"
  document id="doc.payslip" title="Payslip" {
    page id="p1" w=(px)600 h=(px)300 {
      table id="rows" x=(px)24 y=(px)24 w=(px)552 h=(px)180 {
        column width=(px)372
        column width=(px)180
        row repeat="items" {
          cell {
            text id="lbl" { span "Label" data-ref="label" }
          }
          cell h-align="decimal" {
            text id="amt" align="decimal" {
              span "0" data-ref="amount" format="currency" locale="ar-SA"
            }
          }
        }
      }
    }
  }
}
```

## Regenerating Tables

```sh
python3 zenith-intl/scripts/generate_cldr.py --cldr-dir /tmp/cldr-49.1.0 --out zenith-intl/src/data_generated.rs
python3 zenith-intl/scripts/generate_cldr.py --cldr-dir /tmp/cldr-49.1.0 --out zenith-intl/src/data_generated.rs --check
```
