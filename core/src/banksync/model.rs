//! Traducción de los apuntes de Enable Banking a movimientos de la app.

use std::collections::HashMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::domain::{normalize_description, Money};

/// Cómo se le pide el periodo al banco.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchStrategy {
    /// Exactamente desde la fecha pedida, o error si el banco no llega.
    Exact,
    /// Lo más atrás que el banco ofrezca sin pasar de la fecha pedida.
    Longest,
}

impl FetchStrategy {
    pub const fn as_str(self) -> &'static str {
        match self {
            FetchStrategy::Exact => "default",
            FetchStrategy::Longest => "longest",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawAmount {
    pub currency: String,
    pub amount: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawParty {
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawTransactionCode {
    pub description: Option<String>,
}

/// Apunte tal y como llega. Solo se declaran los campos que se usan: los IBAN y
/// direcciones de terceros que también manda la API ni siquiera se leen.
#[derive(Debug, Clone, Deserialize)]
pub struct RawTransaction {
    pub entry_reference: Option<String>,
    pub transaction_amount: RawAmount,
    pub credit_debit_indicator: String,
    pub status: String,
    pub booking_date: Option<NaiveDate>,
    pub value_date: Option<NaiveDate>,
    pub transaction_date: Option<NaiveDate>,
    pub creditor: Option<RawParty>,
    pub debtor: Option<RawParty>,
    pub bank_transaction_code: Option<RawTransactionCode>,
    pub remittance_information: Option<Vec<String>>,
    pub balance_after_transaction: Option<RawAmount>,
}

/// Apunte asentado, listo para comparar con lo que ya hay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEntry {
    /// Identidad del apunte entre descargas.
    pub key: String,
    pub booked_on: NaiveDate,
    pub value_on: Option<NaiveDate>,
    /// Día de la compra, que algunos extractos usan como fecha contable.
    pub transaction_on: Option<NaiveDate>,
    pub description: String,
    pub counterparty: Option<String>,
    pub amount: Money,
    pub balance_after: Option<Money>,
}

/// Una descarga ya interpretada, con lo que se ha dejado fuera y por qué.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatement {
    #[serde(skip)]
    pub entries: Vec<RemoteEntry>,
    /// Sin asentar: entrarán cuando el banco los dé por definitivos.
    pub pending: usize,
    /// En otra divisa: la app es solo en euros (ADR 0006).
    pub foreign_currency: usize,
    /// Sin fecha o con un importe que no se puede leer con exactitud.
    pub unreadable: usize,
}

/// Interpreta todas las páginas de una descarga.
///
/// **Solo entra lo asentado.** Un cargo pendiente cambia de importe, de
/// concepto y de identificador al asentarse (una gasolinera retiene 100 € y
/// cobra 43), así que guardarlo obligaría a adivinar después cuál era. Esperar
/// uno o dos días hace imposible ese duplicado.
pub fn normalize_pages(pages: Vec<Vec<RawTransaction>>) -> RemoteStatement {
    let mut statement = RemoteStatement::default();
    let mut seen: HashMap<String, u32> = HashMap::new();

    for page in pages {
        let mut in_page: HashMap<String, u32> = HashMap::new();

        for raw in page {
            match raw.status.as_str() {
                "BOOK" => {}
                "RJCT" | "CNCL" => continue,
                _ => {
                    statement.pending += 1;
                    continue;
                }
            }
            if raw.transaction_amount.currency != "EUR" {
                statement.foreign_currency += 1;
                continue;
            }
            let (Some(booked_on), Some(amount)) = (
                raw.booking_date.or(raw.transaction_date).or(raw.value_date),
                signed_amount(&raw),
            ) else {
                statement.unreadable += 1;
                continue;
            };

            let description = describe(&raw);
            let reference = raw
                .entry_reference
                .as_deref()
                .map(str::trim)
                .filter(|reference| !reference.is_empty());

            // La referencia del banco debería bastar, pero hay bancos que
            // repiten la misma en recibos distintos: con fecha e importe una
            // referencia reutilizada no se come un movimiento.
            let base = match reference {
                Some(reference) => format!("ref|{reference}|{booked_on}|{}", amount.minor_units()),
                None => format!(
                    "text|{}|{booked_on}|{}",
                    normalize_description(&description),
                    amount.minor_units()
                ),
            };

            let total = seen.entry(base.clone()).or_insert(0);
            let occurrence = if reference.is_some() {
                // Dos páginas que se solapan repiten el apunte; dos veces en la
                // misma página son dos movimientos.
                let local = in_page.entry(base.clone()).or_insert(0);
                let occurrence = *local;
                *local += 1;
                if occurrence < *total {
                    continue;
                }
                occurrence
            } else {
                *total
            };
            *total = occurrence + 1;

            let counterparty = counterparty(&raw);
            statement.entries.push(RemoteEntry {
                key: digest(&format!("{base}|{occurrence}")),
                booked_on,
                value_on: raw.value_date,
                transaction_on: raw.transaction_date,
                description,
                counterparty,
                amount,
                balance_after: raw
                    .balance_after_transaction
                    .as_ref()
                    .filter(|balance| balance.currency == "EUR")
                    .and_then(|balance| parse_amount(&balance.amount)),
            });
        }
    }

    statement
}

fn digest(value: &str) -> String {
    Sha256::digest(value.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// El sentido lo da el indicador, no el signo: hay bancos que mandan los cargos
/// en negativo y otros en positivo.
fn signed_amount(raw: &RawTransaction) -> Option<Money> {
    let amount = parse_amount(&raw.transaction_amount.amount)?.abs();
    match raw.credit_debit_indicator.as_str() {
        "CRDT" => Some(amount),
        "DBIT" => Some(Money::from_minor_units(-amount.minor_units())),
        _ => None,
    }
}

/// Lee un importe de la API, que siempre usa punto decimal.
///
/// No se usa `Money::parse_flexible` porque aquí no hay nada que adivinar: para
/// él `1.234` son mil doscientos treinta y cuatro euros, que en un extracto
/// español es lo correcto y aquí multiplicaría el importe por mil.
fn parse_amount(raw: &str) -> Option<Money> {
    let raw = raw.trim();
    let (negative, digits) = match raw.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, raw.strip_prefix('+').unwrap_or(raw)),
    };
    let (units, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let all_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if units.is_empty() || !all_digits(units) || !all_digits(fraction) {
        return None;
    }
    // Un tercer decimal con valor obligaría a redondear, o sea a inventar.
    let fraction = fraction.trim_end_matches('0');
    if fraction.len() > 2 {
        return None;
    }
    let cents: i64 = format!("{fraction:0<2}").parse().ok()?;
    let minor = units
        .parse::<i64>()
        .ok()?
        .checked_mul(100)?
        .checked_add(cents)?;
    Some(Money::from_minor_units(if negative {
        -minor
    } else {
        minor
    }))
}

fn clean(value: &str) -> Option<String> {
    let joined = value.split_whitespace().collect::<Vec<_>>().join(" ");
    (!joined.is_empty()).then_some(joined)
}

fn counterparty(raw: &RawTransaction) -> Option<String> {
    let party = if raw.credit_debit_indicator == "DBIT" {
        raw.creditor.as_ref()
    } else {
        raw.debtor.as_ref()
    };
    party
        .and_then(|party| party.name.as_deref())
        .and_then(clean)
}

fn describe(raw: &RawTransaction) -> String {
    raw.remittance_information
        .as_ref()
        .and_then(|lines| clean(&lines.join(" ")))
        .or_else(|| counterparty(raw))
        .or_else(|| {
            raw.bank_transaction_code
                .as_ref()
                .and_then(|code| code.description.as_deref())
                .and_then(clean)
        })
        .unwrap_or_else(|| "Movimiento sin concepto".to_string())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Apunte sintético con la forma exacta de la documentación.
    pub fn raw(reference: Option<&str>, day: u32, amount: &str, text: &str) -> RawTransaction {
        let (indicator, amount) = match amount.strip_prefix('-') {
            Some(amount) => ("DBIT", amount),
            None => ("CRDT", amount),
        };
        serde_json::from_value(serde_json::json!({
            "entry_reference": reference,
            "transaction_amount": { "currency": "EUR", "amount": amount },
            "creditor": { "name": null, "postal_address": { "country": "ES" } },
            "credit_debit_indicator": indicator,
            "status": "BOOK",
            "booking_date": format!("2026-03-{day:02}"),
            "value_date": null,
            "remittance_information": [text],
            "transaction_id": "cambia-en-cada-descarga"
        }))
        .unwrap()
    }

    #[test]
    fn reads_signs_and_exact_cents() {
        let statement = normalize_pages(vec![vec![
            raw(Some("a"), 1, "-45.12", "TIENDA NORTE"),
            raw(Some("b"), 2, "1850.5", "NOMINA"),
            raw(Some("c"), 3, "-12.710000000", "CAFE"),
        ]]);
        let amounts: Vec<i64> = statement
            .entries
            .iter()
            .map(|entry| entry.amount.minor_units())
            .collect();
        assert_eq!(amounts, vec![-4_512, 185_050, -1_271]);
    }

    #[test]
    fn a_dot_is_never_a_thousands_separator() {
        assert_eq!(parse_amount("1.230"), Some(Money::from_minor_units(123)));
        assert_eq!(parse_amount("1.234"), None, "redondear sería inventar");
        for broken in ["", "-", "1,20", "1.2.3", "abc", "99999999999999999999"] {
            assert_eq!(parse_amount(broken), None, "{broken}");
        }
    }

    #[test]
    fn a_debit_already_negative_stays_an_expense() {
        let mut entry = raw(Some("a"), 1, "-5.00", "CAFE");
        entry.transaction_amount.amount = "-5.00".into();
        let statement = normalize_pages(vec![vec![entry]]);
        assert_eq!(statement.entries[0].amount.minor_units(), -500);
    }

    #[test]
    fn only_booked_euro_entries_get_in() {
        let mut pending = raw(None, 1, "-100.00", "GASOLINERA");
        pending.status = "PDNG".into();
        let mut rejected = raw(None, 1, "-9.00", "RECIBO");
        rejected.status = "RJCT".into();
        let mut dollars = raw(Some("d"), 1, "-9.00", "SHOP");
        dollars.transaction_amount.currency = "USD".into();
        let mut undated = raw(Some("u"), 1, "-9.00", "X");
        undated.booking_date = None;

        let statement = normalize_pages(vec![vec![pending, rejected, dollars, undated]]);
        assert!(statement.entries.is_empty());
        assert_eq!(statement.pending, 1);
        assert_eq!(statement.foreign_currency, 1);
        assert_eq!(statement.unreadable, 1);
    }

    #[test]
    fn overlapping_pages_do_not_repeat_an_entry() {
        let statement = normalize_pages(vec![
            vec![
                raw(Some("a"), 1, "-1.00", "CAFE"),
                raw(Some("b"), 2, "-2.00", "PAN"),
            ],
            vec![
                raw(Some("b"), 2, "-2.00", "PAN"),
                raw(Some("c"), 3, "-3.00", "BUS"),
            ],
        ]);
        assert_eq!(statement.entries.len(), 3);
    }

    #[test]
    fn identical_purchases_are_different_entries() {
        // Sin referencia, y con una referencia que el banco repite.
        for reference in [None, Some("0")] {
            let purchase = || raw(reference, 1, "-1.00", "CAFE");
            let statement = normalize_pages(vec![vec![purchase(), purchase(), purchase()]]);
            assert_eq!(statement.entries.len(), 3);
            assert_ne!(statement.entries[0].key, statement.entries[1].key);
        }
    }

    #[test]
    fn falls_back_to_the_counterparty_for_the_description() {
        let mut entry = raw(Some("a"), 1, "-5.00", "  ");
        entry.creditor = Some(RawParty {
            name: Some("Tienda  Norte".into()),
        });
        let statement = normalize_pages(vec![vec![entry]]);
        assert_eq!(statement.entries[0].description, "Tienda Norte");
        assert_eq!(
            statement.entries[0].counterparty.as_deref(),
            Some("Tienda Norte")
        );
    }
}
