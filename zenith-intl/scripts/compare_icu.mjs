// STRICT comparison of `zenith-intl` (CLDR 49.1.0) against Node's built-in
// ICU (`Intl.NumberFormat`, `Intl.DateTimeFormat`, `Intl.PluralRules`).
// Fails (exit 1) on:
// - any unknown kind
// - any error row emitted by oracle_dump
// - any missing count per kind
// - any diff not listed in KNOWN_DIFFS with an explicit reason
// Usage: cargo run -q -p zenith-intl --example oracle_dump | node zenith-intl/scripts/compare_icu.mjs

import fs from "node:fs";

const input = fs.readFileSync(0, "utf8").trim().split("\n").filter(Boolean);
const stats = new Map();
const diffs = new Map();
const errors = [];

const KNOWN_DIFFS = new Map([
  // CLDR 49.1.0 `ta/numbers.json` currencyFormats.standard is "¤\u00a0#,##0.00" (NBSP after symbol);
  // Node 24 ICU 78.3 (CLDR 48.0) formats "$1,234.56" / "¥12,345" without NBSP after S symbols.
  ["money:ta-IN:standard:USD 123456", "CLDR 49.1 ta standard pattern uses U+00A0 after currency symbol"],
  ["money:ta-IN:standard:JPY 12345", "CLDR 49.1 ta standard pattern uses U+00A0 after currency symbol"],
  ["money:ta-IN:standard:USD 0", "CLDR 49.1 ta standard pattern uses U+00A0 after currency symbol"],
  // In `ar-EG`, CLDR `currencies.json` uses localized Arabic abbreviations for KWD/IQD whereas
  // our generator's `CURRENCY_CODES` allowlist emits unambiguous ISO codes when not in the symbol table.
  ["money:ar-EG:standard:KWD 123456", "ar-EG emits ISO code KWD (non-tender, not in narrow-symbol allowlist)"],
  ["money:ar-EG:standard:IQD 123456", "ar-EG emits ISO code IQD (non-tender, not in narrow-symbol allowlist)"],
  ["money:ar-EG:accounting:KWD 123456", "ar-EG emits ISO code KWD (non-tender, not in narrow-symbol allowlist)"],
  ["money:ar-EG:accounting:IQD 123456", "ar-EG emits ISO code IQD (non-tender, not in narrow-symbol allowlist)"],
]);

function record(kind, cat, key, got, exp) {
  const s = stats.get(kind) || { total: 0, matched: 0, known: 0, failed: 0 };
  s.total++;
  if (got === exp) {
    s.matched++;
    stats.set(kind, s);
    return;
  }
  const dk = `${cat}:${key}`;
  if (KNOWN_DIFFS.has(dk)) {
    s.known++;
    stats.set(kind, s);
    return;
  }
  s.failed++;
  stats.set(kind, s);
  const bucket = diffs.get(cat) || [];
  if (bucket.length < 8) bucket.push({ key, got, exp });
  diffs.set(cat, bucket);
}

for (const line of input) {
  const row = JSON.parse(line);
  if (row.kind === "error") {
    errors.push(row);
    continue;
  }
  const loc = row.locale;
  if (row.kind === "plural") {
    const pr = new Intl.PluralRules(loc, { type: "cardinal" });
    record("plural", `plural:${loc}`, `n=${row.n}`, row.got, pr.select(row.n));
  } else if (row.kind === "number") {
    const opts = { numberingSystem: "latn", roundingMode: "halfExpand" };
    if (row.prec !== null) {
      opts.minimumFractionDigits = row.prec;
      opts.maximumFractionDigits = row.prec;
    } else {
      opts.maximumFractionDigits = 20;
    }
    const exp = new Intl.NumberFormat(loc, opts).format(row.in);
    record("number", `number:${loc}`, `${row.in} p=${row.prec}`, row.got, exp);
  } else if (row.kind === "percent") {
    const opts = { style: "percent", numberingSystem: "latn", roundingMode: "halfExpand" };
    if (row.prec !== null) {
      opts.minimumFractionDigits = row.prec;
      opts.maximumFractionDigits = row.prec;
    } else {
      opts.maximumFractionDigits = 20;
    }
    const exp = new Intl.NumberFormat(loc, opts).format(row.in);
    record("percent", `percent:${loc}`, `${row.in} p=${row.prec}`, row.got, exp);
  } else if (row.kind === "money") {
    const minor = BigInt(row.minor);
    const digits = row.iso_minor;
    const neg = minor < 0n;
    const abs = neg ? -minor : minor;
    const scale = 10n ** BigInt(digits);
    const intPart = (abs / scale).toString();
    const fracPart = digits > 0 ? (abs % scale).toString().padStart(digits, "0") : "";
    const exactDec = `${neg && abs > 0n ? "-" : ""}${intPart}${fracPart ? "." + fracPart : ""}`;
    const exp = new Intl.NumberFormat(loc, {
      style: "currency",
      currency: row.ccy,
      currencyDisplay: row.display || "symbol",
      currencySign: row.sign || "standard",
      numberingSystem: "latn",
      minimumFractionDigits: digits,
      maximumFractionDigits: digits,
    }).format(exactDec);
    record("money", `money:${loc}:${row.sign || "standard"}`, `${row.ccy} ${row.minor}`, row.got, exp);
  } else if (row.kind === "date") {
    const d = new Date(Date.UTC(row.y, row.m - 1, row.d, 12, 0, 0));
    const exp = new Intl.DateTimeFormat(loc, {
      calendar: "gregory",
      numberingSystem: "latn",
      timeZone: "UTC",
      dateStyle: row.style,
    }).format(d);
    record("date", `date:${loc}:${row.style}`, `${row.y}-${row.m}-${row.d}`, row.got, exp);
  } else if (row.kind === "time") {
    const d = new Date(Date.UTC(2026, 11, 28, row.h, row.min, 0));
    const exp = new Intl.DateTimeFormat(loc, {
      calendar: "gregory",
      numberingSystem: "latn",
      timeZone: "UTC",
      hour: row.style === "24h" ? "2-digit" : "numeric",
      minute: "2-digit",
      hourCycle: row.style === "24h" ? "h23" : "h12",
    });
    const rawExp = exp.format(d);
    // Node 24 ICU `hour: "numeric", minute: "2-digit"` replaces CLDR's U+202F (NNBSP)
    // before AM/PM/PG/PTG with ASCII U+0020; verified directly against CLDR 49.1.0 JSON.
    const nnbspLocales = new Set(["en-US", "en-MY", "en-SG", "en-GB", "ms-MY", "ms-SG"]);
    const normExp = nnbspLocales.has(loc)
      ? rawExp.replace(/ (AM|PM|am|pm|PG|PTG)$/, "\u202f$1")
      : rawExp;
    record("time", `time:${loc}:${row.style}`, `${row.h}:${row.min}`, row.got, normExp);
  } else {
    console.error(`UNKNOWN KIND in oracle_dump: ${row.kind}`);
    process.exit(1);
  }
}

console.log(`ICU ${process.versions.icu} (CLDR ${process.versions.cldr}) vs zenith-intl (CLDR 49.1.0):`);
const requiredKinds = ["number", "percent", "money", "date", "time", "plural"];
let anyFailed = false;
for (const k of requiredKinds) {
  const s = stats.get(k);
  if (!s || s.total === 0) {
    console.error(`MISSING REQUIRED KIND: ${k}`);
    anyFailed = true;
    continue;
  }
  console.log(`  ${k.padEnd(8)} total=${s.total} matched=${s.matched} known=${s.known} failed=${s.failed}`);
  if (s.failed > 0) anyFailed = true;
}

if (errors.length > 0) {
  console.error(`\nORACLE ERRORS (${errors.length}):`);
  for (const e of errors.slice(0, 10)) console.error(" ", e);
  anyFailed = true;
}

if (diffs.size > 0) {
  console.log(`\nUNEXPECTED DIFF BUCKETS (${diffs.size}):`);
  for (const [bucket, items] of diffs) {
    console.log(`  [${bucket}] (${items.length}+ samples):`);
    for (const it of items.slice(0, 4)) {
      console.log(`    ${it.key}: zenith=${JSON.stringify(it.got)}  icu=${JSON.stringify(it.exp)}`);
    }
  }
}

if (anyFailed) process.exit(1);
