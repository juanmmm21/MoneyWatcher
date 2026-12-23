use std::collections::{HashMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

use crate::banksync::{reconcile, Decision, EntryMap, IncomingMovement, LocalMovement};
use crate::domain::{
    normalize_description, AccountId, BankConnectionId, BankLinkId, ImportId, Money,
    NewTransaction, TransactionId,
};

use super::{format_date, parse_date, Database, ImportRecord, StorageError, StorageResult};

/// Permiso concedido por el usuario en su banco.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BankConnection {
    pub id: BankConnectionId,
    pub bank_name: String,
    pub country: String,
    /// No sale hacia la interfaz: no le hace falta para nada.
    #[serde(skip)]
    pub session_id: String,
    pub valid_until: DateTime<Utc>,
    pub ended: bool,
}

/// Cuenta del banco y la cuenta de la app a la que van sus movimientos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BankLink {
    pub id: BankLinkId,
    pub connection_id: BankConnectionId,
    #[serde(skip)]
    pub remote_uid: String,
    pub label: String,
    pub currency: String,
    pub account_id: Option<AccountId>,
    pub confirmed: bool,
    pub synced_through: Option<NaiveDate>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBankLink {
    pub remote_uid: String,
    /// Identifica la cuenta entre autorizaciones distintas.
    pub remote_hash: String,
    pub label: String,
    pub currency: String,
}

/// Resultado de comparar un apunte, listo para guardar.
#[derive(Debug, Clone)]
pub(crate) enum BankSyncRow {
    Existing {
        key: String,
        transaction_id: TransactionId,
    },
    New {
        key: String,
        transaction: NewTransaction,
    },
}

impl Database {
    /// Guarda una autorización. Las cuentas que ya se conocían pasan a ella con
    /// su destino y su historia intactos: renovar el permiso no obliga a volver
    /// a configurar nada.
    pub fn save_bank_connection(
        &mut self,
        bank_name: &str,
        country: &str,
        session_id: &str,
        valid_until: DateTime<Utc>,
        links: &[NewBankLink],
    ) -> StorageResult<BankConnectionId> {
        let tx = self.connection_mut().transaction()?;
        tx.execute(
            "INSERT INTO bank_connections
                 (bank_name, country, session_id, valid_until, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                bank_name,
                country,
                session_id,
                valid_until.to_rfc3339(),
                Utc::now().to_rfc3339()
            ],
        )?;
        let id = tx.last_insert_rowid();
        for link in links {
            tx.execute(
                "INSERT INTO bank_links (connection_id, remote_uid, remote_hash, label, currency)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (remote_hash) DO UPDATE SET
                     connection_id = excluded.connection_id,
                     remote_uid = excluded.remote_uid,
                     label = excluded.label,
                     currency = excluded.currency,
                     last_error = NULL",
                params![
                    id,
                    link.remote_uid,
                    link.remote_hash,
                    link.label,
                    link.currency
                ],
            )?;
        }
        // La autorización anterior se queda sin cuentas al renovarla entera.
        tx.execute(
            "DELETE FROM bank_connections
             WHERE id NOT IN (SELECT connection_id FROM bank_links)",
            [],
        )?;
        tx.commit()?;
        Ok(BankConnectionId(id))
    }

    pub fn bank_connections(&self) -> StorageResult<Vec<BankConnection>> {
        let mut statement = self
            .connection()
            .prepare(&format!("{SELECT_CONNECTION} ORDER BY bank_name, id"))?;
        let rows = statement.query_map([], map_connection)?;
        rows.map(|row| row?).collect()
    }

    pub fn bank_connection(&self, id: BankConnectionId) -> StorageResult<BankConnection> {
        self.connection()
            .query_row(
                &format!("{SELECT_CONNECTION} WHERE id = ?1"),
                params![id.value()],
                map_connection,
            )
            .optional()?
            .ok_or(StorageError::NotFound {
                entity: "bank connection",
                id: id.value(),
            })?
    }

    pub fn bank_links(&self) -> StorageResult<Vec<BankLink>> {
        let mut statement = self
            .connection()
            .prepare(&format!("{SELECT_LINK} ORDER BY id"))?;
        let rows = statement.query_map([], map_link)?;
        rows.map(|row| row?).collect()
    }

    pub fn bank_link(&self, id: BankLinkId) -> StorageResult<BankLink> {
        self.connection()
            .query_row(
                &format!("{SELECT_LINK} WHERE id = ?1"),
                params![id.value()],
                map_link,
            )
            .optional()?
            .ok_or(StorageError::NotFound {
                entity: "bank link",
                id: id.value(),
            })?
    }

    /// Elige a qué cuenta van los movimientos, o ninguna. Cambiar el destino
    /// obliga a revisar de nuevo la primera descarga.
    pub fn assign_bank_link(
        &self,
        id: BankLinkId,
        account_id: Option<AccountId>,
    ) -> StorageResult<BankLink> {
        self.connection().execute(
            "UPDATE bank_links
             SET account_id = ?2, confirmed = 0, synced_through = NULL, last_success_at = NULL,
                 last_error = NULL
             WHERE id = ?1 AND account_id IS NOT ?2",
            params![id.value(), account_id.map(AccountId::value)],
        )?;
        self.bank_link(id)
    }

    pub fn end_bank_connection(&self, id: BankConnectionId) -> StorageResult<()> {
        self.connection().execute(
            "UPDATE bank_connections SET ended = 1 WHERE id = ?1",
            params![id.value()],
        )?;
        Ok(())
    }

    /// Olvida el permiso. Los movimientos y su correspondencia con los apuntes
    /// se quedan: volver a conectar el banco no puede duplicar nada.
    pub fn delete_bank_connection(&self, id: BankConnectionId) -> StorageResult<()> {
        self.connection().execute(
            "DELETE FROM bank_connections WHERE id = ?1",
            params![id.value()],
        )?;
        Ok(())
    }

    pub(crate) fn record_bank_link_failure(
        &self,
        id: BankLinkId,
        code: &str,
        at: DateTime<Utc>,
    ) -> StorageResult<()> {
        self.connection().execute(
            "UPDATE bank_links SET last_error = ?2, last_attempt_at = ?3 WHERE id = ?1",
            params![id.value(), code, at.to_rfc3339()],
        )?;
        Ok(())
    }

    /// Último día con movimientos llegados de un extracto o del banco.
    pub fn latest_imported_date(&self, account_id: AccountId) -> StorageResult<Option<NaiveDate>> {
        let raw: Option<String> = self.connection().query_row(
            "SELECT MAX(booked_on) FROM transactions
             WHERE account_id = ?1 AND source = 'imported'",
            params![account_id.value()],
            |row| row.get(0),
        )?;
        raw.as_deref().map(parse_date).transpose()
    }

    pub(crate) fn bank_entry_map(&self, account_id: AccountId) -> StorageResult<EntryMap> {
        let mut statement = self
            .connection()
            .prepare("SELECT entry_key, transaction_id FROM bank_entries WHERE account_id = ?1")?;
        let rows = statement.query_map(params![account_id.value()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<i64>>(1)?.map(TransactionId),
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Guarda una descarga entera en una sola transacción SQL: o entra completa
    /// y la cuenta avanza, o no ha pasado nada y mañana se repite.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn store_bank_sync(
        &mut self,
        link_id: BankLinkId,
        account_id: AccountId,
        source_name: &str,
        rows: &[BankSyncRow],
        already_there: usize,
        through: NaiveDate,
        at: DateTime<Utc>,
    ) -> StorageResult<(usize, Option<ImportRecord>)> {
        let inserted = rows
            .iter()
            .filter(|row| matches!(row, BankSyncRow::New { .. }))
            .count();

        let tx = self.connection_mut().transaction()?;
        let import_id = if inserted > 0 {
            tx.execute(
                "INSERT INTO imports
                     (account_id, source_name, imported_at, imported_count, duplicate_count)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    account_id.value(),
                    source_name,
                    at.to_rfc3339(),
                    inserted as i64,
                    already_there as i64
                ],
            )?;
            Some(ImportId(tx.last_insert_rowid()))
        } else {
            None
        };

        for row in rows {
            let (key, transaction_id) = match row {
                BankSyncRow::Existing {
                    key,
                    transaction_id,
                } => (key, transaction_id.value()),
                BankSyncRow::New { key, transaction } => {
                    (key, insert_distinct(&tx, transaction, import_id)?)
                }
            };
            tx.execute(
                "INSERT INTO bank_entries (account_id, entry_key, transaction_id)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT (account_id, entry_key)
                 DO UPDATE SET transaction_id = excluded.transaction_id",
                params![account_id.value(), key, transaction_id],
            )?;
        }

        tx.execute(
            "UPDATE bank_links
             SET confirmed = 1, synced_through = ?2, last_success_at = ?3, last_attempt_at = ?3,
                 last_error = NULL
             WHERE id = ?1",
            params![link_id.value(), format_date(through), at.to_rfc3339()],
        )?;
        tx.commit()?;

        let import = import_id.map(|id| self.import(id)).transpose()?;
        Ok((inserted, import))
    }
}

/// Inserta un movimiento que ya se sabe distinto de los que hay. Si coincide en
/// todo con otro (dos cafés iguales el mismo día) ocupa la siguiente ocurrencia
/// libre, que es como los numera también el importador de extractos.
fn insert_distinct(
    conn: &Connection,
    transaction: &NewTransaction,
    import_id: Option<ImportId>,
) -> StorageResult<i64> {
    let mut occurrence = 0;
    loop {
        let affected = conn.execute(
            "INSERT OR IGNORE INTO transactions
                 (account_id, booked_on, value_on, description, counterparty, amount,
                  balance_after, source, import_id, fingerprint)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                transaction.account_id.value(),
                format_date(transaction.booked_on),
                transaction.value_on.map(format_date),
                transaction.description.trim(),
                transaction.counterparty.as_deref().map(str::trim),
                transaction.amount.minor_units(),
                transaction.balance_after.map(Money::minor_units),
                transaction.source.as_str(),
                import_id.map(ImportId::value),
                transaction.fingerprint_for_occurrence(occurrence),
            ],
        )?;
        if affected > 0 {
            return Ok(conn.last_insert_rowid());
        }
        occurrence += 1;
    }
}

/// Filas de un extracto que ya entraron por la sincronización.
///
/// El banco redacta el concepto de una forma en su API y de otra en su Excel,
/// así que la huella no las reconoce y habría que sumar dos veces el mismo
/// gasto. En una cuenta sin sincronizar no hay nada que comparar y el
/// importador se comporta como siempre.
pub(super) fn rows_already_synced(
    conn: &Connection,
    transactions: &[NewTransaction],
) -> StorageResult<HashSet<usize>> {
    let mut by_account: HashMap<AccountId, Vec<usize>> = HashMap::new();
    for (index, transaction) in transactions.iter().enumerate() {
        by_account
            .entry(transaction.account_id)
            .or_default()
            .push(index);
    }

    let mut already = HashSet::new();
    for (account_id, indexes) in by_account {
        let mut locals = synced_movements(conn, account_id)?;
        if locals.is_empty() {
            continue;
        }

        // Antes de este día la sincronización no trajo nada. Una fila anterior
        // es un movimiento que falta, aunque al día siguiente haya otro igual.
        let covered_from = locals.iter().map(|local| local.booked_on).min();

        // Lo que la huella ya reconoce se queda con su movimiento.
        let mut find =
            conn.prepare("SELECT id FROM transactions WHERE account_id = ?1 AND fingerprint = ?2")?;
        let mut seen: HashMap<String, u32> = HashMap::new();
        let mut claimed = HashSet::new();
        let mut unknown = Vec::new();
        for index in indexes {
            let transaction = &transactions[index];
            let occurrence = seen.entry(transaction.fingerprint()).or_insert(0);
            let fingerprint = transaction.fingerprint_for_occurrence(*occurrence);
            *occurrence += 1;
            let existing: Option<i64> = find
                .query_row(params![account_id.value(), fingerprint], |row| row.get(0))
                .optional()?;
            match existing {
                Some(id) => {
                    claimed.insert(TransactionId(id));
                }
                None if transaction
                    .value_on
                    .max(Some(transaction.booked_on))
                    .ge(&covered_from) =>
                {
                    unknown.push(index);
                }
                None => {}
            }
        }
        locals.retain(|local| !claimed.contains(&local.id));

        let incoming: Vec<IncomingMovement> = unknown
            .iter()
            .map(|index| {
                let transaction = &transactions[*index];
                IncomingMovement {
                    key: String::new(),
                    booked_on: transaction.booked_on,
                    other_dates: transaction.value_on.into_iter().collect(),
                    amount: transaction.amount,
                    description: normalize_description(&transaction.description),
                }
            })
            .collect();
        let decisions = reconcile(&incoming, &locals, &EntryMap::new(), None);
        already.extend(
            unknown
                .into_iter()
                .zip(decisions)
                .filter(|(_, decision)| matches!(decision, Decision::Matched(_)))
                .map(|(index, _)| index),
        );
    }
    Ok(already)
}

fn synced_movements(conn: &Connection, account_id: AccountId) -> StorageResult<Vec<LocalMovement>> {
    let mut statement = conn.prepare(
        "SELECT id, booked_on, value_on, amount, description FROM transactions
         WHERE account_id = ?1
           AND id IN (SELECT transaction_id FROM bank_entries WHERE account_id = ?1)",
    )?;
    let rows = statement.query_map(params![account_id.value()], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;
    let mut movements = Vec::new();
    for row in rows {
        let (id, booked_on, value_on, amount, description) = row?;
        movements.push(LocalMovement {
            id: TransactionId(id),
            booked_on: parse_date(&booked_on)?,
            value_on: value_on.as_deref().map(parse_date).transpose()?,
            amount: Money::from_minor_units(amount),
            description: normalize_description(&description),
            linked: false,
        });
    }
    Ok(movements)
}

const SELECT_CONNECTION: &str =
    "SELECT id, bank_name, country, session_id, valid_until, ended FROM bank_connections";

const SELECT_LINK: &str = "SELECT id, connection_id, remote_uid, label, currency, account_id,
        confirmed, synced_through, last_success_at, last_attempt_at, last_error
 FROM bank_links";

fn parse_timestamp(raw: &str) -> StorageResult<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .map(|value| value.with_timezone(&Utc))
        .map_err(|_| StorageError::CorruptValue {
            field: "bank sync timestamp",
            value: raw.to_string(),
        })
}

fn map_connection(row: &Row<'_>) -> rusqlite::Result<StorageResult<BankConnection>> {
    let valid_until: String = row.get(4)?;
    let (id, bank_name, country, session_id, ended) = (
        BankConnectionId(row.get(0)?),
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(5)?,
    );
    Ok(
        parse_timestamp(&valid_until).map(|valid_until| BankConnection {
            id,
            bank_name,
            country,
            session_id,
            valid_until,
            ended,
        }),
    )
}

fn map_link(row: &Row<'_>) -> rusqlite::Result<StorageResult<BankLink>> {
    let synced_through: Option<String> = row.get(7)?;
    let last_success_at: Option<String> = row.get(8)?;
    let last_attempt_at: Option<String> = row.get(9)?;
    let link = BankLink {
        id: BankLinkId(row.get(0)?),
        connection_id: BankConnectionId(row.get(1)?),
        remote_uid: row.get(2)?,
        label: row.get(3)?,
        currency: row.get(4)?,
        account_id: row.get::<_, Option<i64>>(5)?.map(AccountId),
        confirmed: row.get(6)?,
        synced_through: None,
        last_success_at: None,
        last_attempt_at: None,
        last_error: row.get(10)?,
    };
    Ok((|| {
        Ok(BankLink {
            synced_through: synced_through.as_deref().map(parse_date).transpose()?,
            last_success_at: last_success_at
                .as_deref()
                .map(parse_timestamp)
                .transpose()?,
            last_attempt_at: last_attempt_at
                .as_deref()
                .map(parse_timestamp)
                .transpose()?,
            ..link
        })
    })())
}
