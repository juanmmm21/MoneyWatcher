//! Análisis mes a mes: cuánto entra y sale en cada banco cada mes, en qué
//! categorías se gasta cada mes y cómo queda el último mes cerrado frente a los
//! anteriores.
//!
//! Igual que el resto de agregaciones, todo se devuelve ya calculado: el
//! frontend pinta la rejilla y las comparaciones sin volver a sumar dinero.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use rusqlite::params_from_iter;
use serde::{Deserialize, Serialize};

use super::{BankSummary, CategorySlice, FlowTotals, MonthlyFlow};
use crate::domain::{CategoryId, Direction, Money};
use crate::storage::{build_where, Database, StorageResult, TransactionFilter};

/// Cuántos meses anteriores forman la media con la que se compara el último
/// mes cerrado. Medio año suaviza un mes raro sin arrastrar hábitos que ya
/// cambiaron hace mucho.
pub const BASELINE_MONTHS: usize = 6;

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

/// Gasto de una categoría en un mes natural.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryMonthlySpend {
    pub month: String,
    pub category_id: Option<CategoryId>,
    pub name: String,
    pub color: String,
    /// Positivo: lo gastado en el mes.
    pub total: Money,
    pub transactions: i64,
}

/// Una categoría en el último mes cerrado frente a su media reciente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryChange {
    pub category_id: Option<CategoryId>,
    pub name: String,
    pub color: String,
    pub current: Money,
    /// Media mensual de los meses de referencia, redondeada al céntimo.
    pub baseline: Money,
    /// `current - baseline`: positivo es gastar más que de costumbre.
    pub difference: Money,
}

/// El último mes cerrado comparado con los meses que lo preceden.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthComparison {
    pub month: String,
    /// Meses que forman la media, del más antiguo al más reciente.
    pub baseline_months: Vec<String>,
    pub current_expense: Money,
    pub baseline_expense: Money,
    pub difference: Money,
    /// Ordenadas por el tamaño del cambio, el más grande primero.
    pub changes: Vec<CategoryChange>,
}

/// Todo lo que necesita la vista «Mes a mes» en una sola llamada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyAnalysis {
    /// Todos los meses entre el primero y el último con movimientos, sin
    /// huecos, del más antiguo al más reciente.
    pub months: Vec<String>,
    /// Totales de todo el periodo, para la fila final de la rejilla.
    pub totals: FlowTotals,
    /// Totales de cada mes (todos los bancos juntos).
    pub month_totals: Vec<MonthlyFlow>,
    /// Totales de cada banco en todo el periodo.
    pub bank_totals: Vec<BankSummary>,
    pub bank_months: Vec<BankMonthlyFlow>,
    /// Categorías de gasto del periodo, de la que más pesa a la que menos.
    pub expense_categories: Vec<CategorySlice>,
    pub category_months: Vec<CategoryMonthlySpend>,
    /// `None` si no hay un mes cerrado con meses anteriores con los que
    /// compararlo.
    pub comparison: Option<MonthComparison>,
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

    /// Gasto por categoría y mes. Fuerza la dirección de gasto sea cual sea la
    /// del filtro: mezclar ingresos aquí sumaría la nómina al supermercado.
    pub fn category_monthly_spend(
        &self,
        filter: &TransactionFilter,
    ) -> StorageResult<Vec<CategoryMonthlySpend>> {
        let expense_filter = TransactionFilter {
            direction: Some(Direction::Expense),
            ..filter.clone()
        };
        let (where_clause, values) = build_where(&expense_filter);
        let sql = format!(
            "SELECT
                 substr(t.booked_on, 1, 7) AS month,
                 t.category_id,
                 COALESCE(c.name, '{UNCATEGORIZED_LABEL}'),
                 COALESCE(c.color, '{UNCATEGORIZED_COLOR}'),
                 COALESCE(SUM(-t.amount), 0),
                 COUNT(*)
             FROM transactions t
             LEFT JOIN categories c ON c.id = t.category_id{where_clause}
             GROUP BY month, t.category_id
             ORDER BY month ASC, 5 DESC"
        );

        let mut statement = self.connection().prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(values.iter()), |row| {
            Ok(CategoryMonthlySpend {
                month: row.get(0)?,
                category_id: row.get::<_, Option<i64>>(1)?.map(CategoryId),
                name: row.get(2)?,
                color: row.get(3)?,
                total: Money::from_minor_units(row.get(4)?),
                transactions: row.get(5)?,
            })
        })?;

        let mut spends = Vec::new();
        for row in rows {
            spends.push(row?);
        }
        Ok(spends)
    }

    /// Junta en una llamada la rejilla banco × mes, la de categoría × mes y la
    /// comparación del último mes cerrado. `as_of` es el día de hoy: el mes en
    /// curso está a medias y compararlo con meses enteros siempre parecería un
    /// ahorro, así que nunca es el mes comparado.
    pub fn monthly_analysis(
        &self,
        filter: &TransactionFilter,
        as_of: NaiveDate,
    ) -> StorageResult<MonthlyAnalysis> {
        let expense_filter = TransactionFilter {
            direction: Some(Direction::Expense),
            ..filter.clone()
        };

        let month_totals = self.monthly_flow(filter)?;
        let category_months = self.category_monthly_spend(filter)?;
        let months = match (month_totals.first(), month_totals.last()) {
            (Some(first), Some(last)) => month_range(&first.month, &last.month),
            _ => Vec::new(),
        };
        let comparison = compare_last_closed_month(&month_totals, &category_months, as_of);

        Ok(MonthlyAnalysis {
            months,
            totals: self.flow_totals(filter)?,
            bank_totals: self.bank_summaries(filter)?,
            bank_months: self.bank_monthly_flow(filter)?,
            expense_categories: self.category_breakdown(&expense_filter)?,
            month_totals,
            category_months,
            comparison,
        })
    }
}

/// Compara el último mes cerrado con hasta [`BASELINE_MONTHS`] meses
/// anteriores.
///
/// Solo cuentan como referencia los meses que tienen algún movimiento: un mes
/// sin nada importado no es un mes sin gastos, es un mes del que no se sabe
/// nada, y meterlo como cero hundiría la media.
pub fn compare_last_closed_month(
    month_totals: &[MonthlyFlow],
    category_months: &[CategoryMonthlySpend],
    as_of: NaiveDate,
) -> Option<MonthComparison> {
    let current_month = format!("{:04}-{:02}", as_of.year(), as_of.month());

    let compared = month_totals
        .iter()
        .rev()
        .find(|flow| flow.month < current_month)?;

    let window_start = shift_month(&compared.month, -(BASELINE_MONTHS as i32))?;
    let baseline: Vec<&MonthlyFlow> = month_totals
        .iter()
        .filter(|flow| flow.month >= window_start && flow.month < compared.month)
        .collect();
    if baseline.is_empty() {
        return None;
    }
    let baseline_count = baseline.len() as i64;
    let baseline_months: Vec<String> = baseline.iter().map(|flow| flow.month.clone()).collect();

    let baseline_expense = average(
        baseline.iter().map(|flow| flow.expense.minor_units()).sum(),
        baseline_count,
    );

    // Por categoría: lo del mes comparado y la suma de los meses de referencia.
    let mut per_category: BTreeMap<Option<CategoryId>, CategoryAccumulator> = BTreeMap::new();
    for spend in category_months {
        let is_current = spend.month == compared.month;
        let is_baseline = baseline_months.contains(&spend.month);
        if !is_current && !is_baseline {
            continue;
        }

        let entry = per_category
            .entry(spend.category_id)
            .or_insert_with(|| CategoryAccumulator {
                name: spend.name.clone(),
                color: spend.color.clone(),
                current: 0,
                baseline_sum: 0,
            });
        if is_current {
            entry.current += spend.total.minor_units();
        } else {
            entry.baseline_sum += spend.total.minor_units();
        }
    }

    let mut changes: Vec<CategoryChange> = per_category
        .into_iter()
        .map(|(category_id, accumulated)| {
            let baseline = average(accumulated.baseline_sum, baseline_count);
            CategoryChange {
                category_id,
                name: accumulated.name,
                color: accumulated.color,
                current: Money::from_minor_units(accumulated.current),
                baseline: Money::from_minor_units(baseline),
                difference: Money::from_minor_units(accumulated.current - baseline),
            }
        })
        .collect();
    // A igual cambio decide el nombre, para que el orden no dependa del id.
    changes.sort_by(|left, right| {
        right
            .difference
            .minor_units()
            .abs()
            .cmp(&left.difference.minor_units().abs())
            .then_with(|| left.name.cmp(&right.name))
    });

    Some(MonthComparison {
        month: compared.month.clone(),
        baseline_months,
        current_expense: compared.expense,
        baseline_expense: Money::from_minor_units(baseline_expense),
        difference: Money::from_minor_units(compared.expense.minor_units() - baseline_expense),
        changes,
    })
}

struct CategoryAccumulator {
    name: String,
    color: String,
    current: i64,
    baseline_sum: i64,
}

/// Media entera redondeada al céntimo más cercano (las mitades se alejan del
/// cero). Los importes de aquí son magnitudes de gasto, no negativos.
fn average(sum: i64, count: i64) -> i64 {
    if count <= 0 {
        return 0;
    }
    if sum >= 0 {
        (sum + count / 2) / count
    } else {
        (sum - count / 2) / count
    }
}

/// Meses de `first` a `last` (ambos `YYYY-MM`), incluidos y sin huecos.
pub fn month_range(first: &str, last: &str) -> Vec<String> {
    let mut months = Vec::new();
    let mut cursor = first.to_string();
    // El tope evita un bucle infinito si llegara un mes mal formado.
    while cursor.as_str() <= last && months.len() < 1200 {
        months.push(cursor.clone());
        match shift_month(&cursor, 1) {
            Some(next) => cursor = next,
            None => break,
        }
    }
    months
}

/// Desplaza un mes `YYYY-MM` tantos meses como diga `delta`.
fn shift_month(month: &str, delta: i32) -> Option<String> {
    let (year, number) = month.split_once('-')?;
    let year: i32 = year.parse().ok()?;
    let number: i32 = number.parse().ok()?;
    if !(1..=12).contains(&number) {
        return None;
    }
    let index = year * 12 + (number - 1) + delta;
    Some(format!(
        "{:04}-{:02}",
        index.div_euclid(12),
        index.rem_euclid(12) + 1
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(month: &str, expense: i64) -> MonthlyFlow {
        MonthlyFlow {
            month: month.into(),
            income: Money::ZERO,
            expense: Money::from_minor_units(expense),
            net: Money::from_minor_units(-expense),
        }
    }

    fn spend(month: &str, category: i64, name: &str, total: i64) -> CategoryMonthlySpend {
        CategoryMonthlySpend {
            month: month.into(),
            category_id: Some(CategoryId(category)),
            name: name.into(),
            color: "#000000".into(),
            total: Money::from_minor_units(total),
            transactions: 1,
        }
    }

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn shift_month_crosses_year_boundaries() {
        assert_eq!(shift_month("2026-01", -1).as_deref(), Some("2025-12"));
        assert_eq!(shift_month("2025-12", 1).as_deref(), Some("2026-01"));
        assert_eq!(shift_month("2026-03", -6).as_deref(), Some("2025-09"));
        assert_eq!(shift_month("2026-13", 1), None);
    }

    #[test]
    fn month_range_fills_the_gaps() {
        assert_eq!(
            month_range("2025-11", "2026-02"),
            vec!["2025-11", "2025-12", "2026-01", "2026-02"]
        );
        assert_eq!(month_range("2026-02", "2026-02"), vec!["2026-02"]);
    }

    #[test]
    fn average_rounds_to_the_nearest_cent() {
        assert_eq!(average(10, 3), 3);
        assert_eq!(average(11, 2), 6);
        assert_eq!(average(0, 4), 0);
        assert_eq!(average(5, 0), 0);
    }

    #[test]
    fn the_month_in_progress_is_never_the_one_compared() {
        let months = [
            flow("2026-01", 100),
            flow("2026-02", 200),
            flow("2026-03", 50),
        ];
        let comparison = compare_last_closed_month(&months, &[], day(2026, 3, 4)).unwrap();

        assert_eq!(comparison.month, "2026-02");
        assert_eq!(comparison.baseline_months, vec!["2026-01"]);
        assert_eq!(comparison.difference, Money::from_minor_units(100));
    }

    #[test]
    fn months_without_data_do_not_drag_the_average_down() {
        // Hueco en diciembre: no se importó nada, no es que no se gastara.
        let months = [
            flow("2025-11", 300),
            flow("2026-01", 100),
            flow("2026-02", 400),
        ];
        let comparison = compare_last_closed_month(&months, &[], day(2026, 3, 1)).unwrap();

        assert_eq!(comparison.baseline_months, vec!["2025-11", "2026-01"]);
        assert_eq!(comparison.baseline_expense, Money::from_minor_units(200));
    }

    #[test]
    fn baseline_stops_at_six_months_back() {
        let months: Vec<MonthlyFlow> = month_range("2025-01", "2025-12")
            .iter()
            .map(|month| flow(month, 100))
            .collect();
        let comparison = compare_last_closed_month(&months, &[], day(2026, 1, 10)).unwrap();

        assert_eq!(comparison.month, "2025-12");
        assert_eq!(comparison.baseline_months.len(), BASELINE_MONTHS);
        assert_eq!(comparison.baseline_months[0], "2025-06");
    }

    #[test]
    fn categories_are_ranked_by_how_much_they_moved() {
        let months = [flow("2026-01", 300), flow("2026-02", 300)];
        let spends = [
            spend("2026-01", 1, "Supermercado", 200),
            spend("2026-01", 2, "Ocio", 100),
            spend("2026-02", 1, "Supermercado", 180),
            spend("2026-02", 3, "Viajes", 120),
        ];
        let comparison = compare_last_closed_month(&months, &spends, day(2026, 3, 1)).unwrap();

        let names: Vec<&str> = comparison.changes.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["Viajes", "Ocio", "Supermercado"]);
        assert_eq!(
            comparison.changes[0].difference,
            Money::from_minor_units(120)
        );
        assert_eq!(
            comparison.changes[1].difference,
            Money::from_minor_units(-100)
        );
        assert_eq!(comparison.changes[2].baseline, Money::from_minor_units(200));
    }

    #[test]
    fn nothing_to_compare_without_an_earlier_month() {
        let months = [flow("2026-02", 300)];
        assert!(compare_last_closed_month(&months, &[], day(2026, 3, 1)).is_none());
        assert!(compare_last_closed_month(&[], &[], day(2026, 3, 1)).is_none());
    }
}
