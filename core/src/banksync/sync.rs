//! Guardar una descarga, o enseñar qué haría antes de guardarla.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use serde::Serialize;

use crate::domain::{
    normalize_description, BankLinkId, Money, NewTransaction, TransactionId, TransactionSource,
};
use crate::importer::{balance_check_of, ParsedRow};
use crate::storage::{BankSyncRow, Database, ImportRecord, StorageResult, TransactionFilter};

use super::model::{RemoteEntry, RemoteStatement};
use super::reconcile::{reconcile, Decision, IncomingMovement, LocalMovement, DATE_TOLERANCE_DAYS};
use super::{BankSyncError, BankSyncResult, SyncJob};

/// Cuántos movimientos nuevos se enseñan antes de aceptar la primera descarga.
const PREVIEW_ROWS: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRow {
    pub booked_on: NaiveDate,
    pub description: String,
    pub amount: Money,
}

/// Qué pasaría al aceptar la descarga, y las tres comprobaciones que dicen si
/// cuadra: contra el saldo del banco, contra lo importado y contra las fechas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPreview {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub downloaded: usize,
    /// Ya estaban en la app, importados de un extracto o de antes.
    pub already_there: usize,
    pub new: usize,
    pub new_income: Money,
    pub new_expenses: Money,
    /// Los más recientes de los nuevos.
    pub sample: Vec<PreviewRow>,
    #[serde(flatten)]
    pub left_out: LeftOut,
    /// Saltos de saldo comprobados, si el banco da el saldo de cada apunte.
    pub balance_checked: Option<usize>,
    /// De ellos, los que no cuadran al céntimo.
    pub balance_mismatches: usize,
    /// Nuevos con fecha de un periodo que ya se había importado: o faltaban en
    /// el extracto o no se han reconocido.
    pub new_in_covered_period: usize,
    /// Importados que el banco no menciona.
    pub missing_in_bank: usize,
    /// Lo que da el banco empieza después de lo último importado: hay un hueco.
    pub gap_after: Option<NaiveDate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftOut {
    pub pending: usize,
    pub foreign_currency: usize,
    pub unreadable: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncOutcome {
    pub inserted: usize,
    pub already_there: usize,
    /// `None` si no había nada nuevo: no se crea una importación vacía al día.
    pub import: Option<ImportRecord>,
}

struct Comparison {
    decisions: Vec<Decision>,
    locals: Vec<LocalMovement>,
    imported: HashSet<TransactionId>,
}

fn compare(
    database: &Database,
    job: &SyncJob,
    entries: &[RemoteEntry],
) -> StorageResult<Comparison> {
    let known = database.bank_entry_map(job.account_id)?;
    let linked: HashSet<TransactionId> = known.values().flatten().copied().collect();
    let stored = database.transactions(&TransactionFilter {
        account_ids: vec![job.account_id],
        // Un movimiento anterior al periodo pedido no puede responder por un
        // apunte: el suyo no se ha descargado y se comería el de otro.
        from: job.plan.from,
        ..Default::default()
    })?;

    let imported = stored
        .iter()
        .filter(|transaction| transaction.source == TransactionSource::Imported)
        .map(|transaction| transaction.id)
        .collect();
    let locals: Vec<LocalMovement> = stored
        .into_iter()
        .map(|transaction| LocalMovement {
            linked: linked.contains(&transaction.id),
            id: transaction.id,
            booked_on: transaction.booked_on,
            value_on: transaction.value_on,
            amount: transaction.amount,
            description: normalize_description(&transaction.description),
        })
        .collect();
    let incoming: Vec<IncomingMovement> = entries
        .iter()
        .map(|entry| IncomingMovement {
            key: entry.key.clone(),
            booked_on: entry.booked_on,
            other_dates: [entry.value_on, entry.transaction_on]
                .into_iter()
                .flatten()
                .collect(),
            amount: entry.amount,
            description: normalize_description(&entry.description),
        })
        .collect();

    Ok(Comparison {
        decisions: reconcile(&incoming, &locals, &known, job.plan.insert_from),
        locals,
        imported,
    })
}

/// Lo que haría la descarga, sin tocar nada.
pub fn preview(
    database: &Database,
    job: &SyncJob,
    statement: &RemoteStatement,
) -> BankSyncResult<SyncPreview> {
    let entries = &statement.entries;
    let comparison = compare(database, job, entries)?;
    let latest_local = database.latest_imported_date(job.account_id)?;
    let from = entries.iter().map(|entry| entry.booked_on).min();
    let to = entries.iter().map(|entry| entry.booked_on).max();

    let mut fresh: Vec<&RemoteEntry> = entries
        .iter()
        .zip(&comparison.decisions)
        .filter(|(_, decision)| **decision == Decision::New)
        .map(|(entry, _)| entry)
        .collect();
    fresh.sort_by_key(|entry| std::cmp::Reverse(entry.booked_on));

    let total = |negative: bool| {
        Money::from_minor_units(
            fresh
                .iter()
                .map(|entry| entry.amount)
                .filter(|amount| amount.is_negative() == negative)
                .map(Money::minor_units)
                .sum(),
        )
    };

    let answered: HashSet<TransactionId> = comparison
        .decisions
        .iter()
        .filter_map(|decision| match decision {
            Decision::Known(id) => *id,
            Decision::Matched(id) => Some(*id),
            Decision::New | Decision::Edge => None,
        })
        .collect();
    // En los bordes del periodo es normal que las fechas no coincidan.
    let margin = Duration::days(DATE_TOLERANCE_DAYS);
    let missing_in_bank = match (from, to) {
        (Some(from), Some(to)) => comparison
            .locals
            .iter()
            .filter(|local| {
                comparison.imported.contains(&local.id)
                    && !answered.contains(&local.id)
                    && local.booked_on >= from + margin
                    && local.booked_on <= to - margin
            })
            .count(),
        _ => 0,
    };

    let balance = balance_check_of(&balance_rows(entries));

    Ok(SyncPreview {
        from,
        to,
        downloaded: entries.len(),
        already_there: comparison
            .decisions
            .iter()
            .filter(|decision| matches!(decision, Decision::Known(_) | Decision::Matched(_)))
            .count(),
        new: fresh.len(),
        new_income: total(false),
        new_expenses: total(true),
        sample: fresh
            .iter()
            .take(PREVIEW_ROWS)
            .map(|entry| PreviewRow {
                booked_on: entry.booked_on,
                description: entry.description.clone(),
                amount: entry.amount,
            })
            .collect(),
        left_out: LeftOut {
            pending: statement.pending,
            foreign_currency: statement.foreign_currency,
            unreadable: statement.unreadable,
        },
        balance_checked: balance
            .as_ref()
            .map(|check| check.matched + check.mismatches.len()),
        balance_mismatches: balance.map_or(0, |check| check.mismatches.len()),
        new_in_covered_period: latest_local.map_or(0, |latest| {
            fresh
                .iter()
                .filter(|entry| entry.booked_on < latest)
                .count()
        }),
        missing_in_bank,
        gap_after: latest_local.filter(|latest| from.is_some_and(|from| from > *latest)),
    })
}

/// Los apuntes con la forma de las filas de un extracto, para pasarles la misma
/// comprobación de saldo que a un fichero.
fn balance_rows(entries: &[RemoteEntry]) -> Vec<ParsedRow> {
    entries
        .iter()
        .zip(1..)
        .map(|(entry, line)| ParsedRow {
            line,
            booked_on: entry.booked_on,
            value_on: entry.value_on,
            description: String::new(),
            counterparty: None,
            amount: entry.amount,
            fee: None,
            balance_after: entry.balance_after,
        })
        .collect()
}

/// Guarda la descarga y deja la cuenta sincronizada y confirmada.
pub fn settle(
    database: &mut Database,
    job: &SyncJob,
    statement: &RemoteStatement,
    now: DateTime<Local>,
) -> BankSyncResult<SyncOutcome> {
    let link = database.bank_link(job.link_id)?;
    // Mientras el banco contestaba, el usuario pudo cambiar la cuenta de
    // destino: lo descargado ya no iría a donde él quiere.
    if link.account_id != Some(job.account_id) {
        return Err(BankSyncError::NeedsReview);
    }
    let connection = database.bank_connection(link.connection_id)?;

    let comparison = compare(database, job, &statement.entries)?;
    let mut already_there = 0;
    let mut rows = Vec::new();
    for (entry, decision) in statement.entries.iter().zip(comparison.decisions) {
        match decision {
            Decision::Edge => {}
            Decision::Known(_) => already_there += 1,
            Decision::Matched(id) => {
                already_there += 1;
                rows.push(BankSyncRow::Existing {
                    key: entry.key.clone(),
                    transaction_id: id,
                });
            }
            Decision::New => rows.push(BankSyncRow::New {
                key: entry.key.clone(),
                transaction: NewTransaction {
                    account_id: job.account_id,
                    booked_on: entry.booked_on,
                    value_on: entry.value_on,
                    description: entry.description.clone(),
                    counterparty: entry.counterparty.clone(),
                    amount: entry.amount,
                    balance_after: entry.balance_after,
                    category_id: None,
                    notes: None,
                    source: TransactionSource::Imported,
                    import_id: None,
                },
            }),
        }
    }

    let (inserted, import) = database.store_bank_sync(
        job.link_id,
        job.account_id,
        &format!("Banco · {}", connection.bank_name),
        &rows,
        already_there,
        now.date_naive(),
        now.with_timezone(&Utc),
    )?;
    Ok(SyncOutcome {
        inserted,
        already_there,
        import,
    })
}

/// Apunta un fallo en la cuenta. Si el banco ha cortado el permiso, da la
/// conexión entera por terminada para no seguir preguntando.
pub fn record_failure(
    database: &Database,
    link_id: BankLinkId,
    error: &BankSyncError,
    now: DateTime<Utc>,
) -> StorageResult<()> {
    database.record_bank_link_failure(link_id, error.code(), now)?;
    if matches!(error, BankSyncError::SessionEnded) {
        let link = database.bank_link(link_id)?;
        database.end_bank_connection(link.connection_id)?;
    }
    Ok(())
}

/// Mapa de apuntes conocidos: clave del banco → movimiento de la app.
pub(crate) type EntryMap = HashMap<String, Option<TransactionId>>;
