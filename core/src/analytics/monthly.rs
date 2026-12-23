//! Cuánto entra y sale en cada banco cada mes.
//!
//! Igual que el resto de agregaciones, se devuelve ya calculado: el frontend lo
//! pinta sin volver a sumar dinero.

use rusqlite::params_from_iter;
use serde::{Deserialize, Serialize};

use crate::domain::Money;
use crate::storage::{build_where, Database, StorageResult, TransactionFilter};

/// Nombre con el que se agrupan los movimientos sin categoría.
pub const UNCATEGORIZED_LABEL: &str = "Sin categoría";
/// Color neutro de ese grupo: no es una categoría y no debe parecerlo.
pub const UNCATEGORIZED_COLOR: &str = "#8a8a8a";

/// Ingresos y gastos de un banco en un mes natural.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BankMonthlyFlow {
    /// Mes en formato `YYYY-MM`.
    pub month: String,
    pub bank: String,
    pub income: Money,
    /// Positivo: es la magnitud gastada, no el importe con signo.
    pub expense: Money,
    pub net: Money,
}

impl Database {
    /// Ingresos y gastos por banco y mes, ordenados por mes y luego por banco.
    pub fn bank_monthly_flow(
        &self,
        filter: &TransactionFilter,
    ) -> StorageResult<Vec<BankMonthlyFlow>> {
        let (where_clause, values) = build_where(filter);
        let sql = format!(
            "SELECT
                 substr(t.booked_on, 1, 7) AS month,
                 a.bank,
                 COALESCE(SUM(CASE WHEN t.amount > 0 THEN t.amount ELSE 0 END), 0),
                 COALESCE(SUM(CASE WHEN t.amount < 0 THEN -t.amount ELSE 0 END), 0)
             FROM transactions t
             JOIN accounts a ON a.id = t.account_id{where_clause}
             GROUP BY month, a.bank COLLATE NOCASE
             ORDER BY month ASC, a.bank COLLATE NOCASE ASC"
        );

        let mut statement = self.connection().prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(values.iter()), |row| {
            let income: i64 = row.get(2)?;
            let expense: i64 = row.get(3)?;
            Ok(BankMonthlyFlow {
                month: row.get(0)?,
                bank: row.get(1)?,
                income: Money::from_minor_units(income),
                expense: Money::from_minor_units(expense),
                net: Money::from_minor_units(income - expense),
            })
        })?;

        let mut flows = Vec::new();
        for row in rows {
            flows.push(row?);
        }
        Ok(flows)
    }
}
