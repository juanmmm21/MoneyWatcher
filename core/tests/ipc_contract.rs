//! El frontend consume estos tipos tal cual salen de los comandos Tauri, y su
//! contrato TypeScript (`src/types/ipc.ts`) está escrito en camelCase. Un
//! struct del dominio sin `rename_all = "camelCase"` rompe la IPC en silencio
//! al leer y con un error duro al escribir, así que aquí se fija la convención.

use chrono::NaiveDate;
use moneywatcher_core::analytics::BankSummary;
use moneywatcher_core::domain::{
    Account, AccountId, AccountKind, Category, CategoryId, CategoryKind, Money, NewAccount,
    NewTransaction, Transaction, TransactionSource,
};
use moneywatcher_core::importer::StatementSource;
use moneywatcher_core::storage::TransactionFilter;

fn keys(value: &serde_json::Value) -> Vec<String> {
    value
        .as_object()
        .expect("el tipo serializa como objeto JSON")
        .keys()
        .cloned()
        .collect()
}

fn assert_camel_case(value: &serde_json::Value, context: &str) {
    for key in keys(value) {
        assert!(
            !key.contains('_'),
            "{context} expone `{key}` en snake_case; el contrato de la IPC es camelCase"
        );
    }
}

fn sample_account() -> Account {
    Account {
        id: AccountId(1),
        name: "Cuenta nómina".into(),
        bank: "BBVA".into(),
        kind: AccountKind::Checking,
        archived: false,
    }
}

fn sample_transaction() -> Transaction {
    Transaction {
        id: moneywatcher_core::domain::TransactionId(7),
        account_id: AccountId(1),
        booked_on: NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
        value_on: None,
        description: "NOMINA MENSUAL DATAFORGE SL".into(),
        counterparty: None,
        amount: Money::from_minor_units(235_000),
        balance_after: Some(Money::from_minor_units(445_045)),
        category_id: Some(CategoryId(1)),
        notes: None,
        source: TransactionSource::Imported,
        import_id: None,
        fingerprint: "abc123".into(),
    }
}

#[test]
fn account_types_serialize_in_camel_case() {
    let account = serde_json::to_value(sample_account()).unwrap();
    assert_camel_case(&account, "Account");

    let new_account = serde_json::to_value(NewAccount {
        name: "Cuenta nómina".into(),
        bank: "BBVA".into(),
        kind: AccountKind::Checking,
    })
    .unwrap();
    assert_camel_case(&new_account, "NewAccount");
}

#[test]
fn transaction_types_serialize_in_camel_case() {
    let transaction = serde_json::to_value(sample_transaction()).unwrap();
    assert_camel_case(&transaction, "Transaction");
    assert_eq!(transaction["accountId"], serde_json::json!(1));
    assert_eq!(transaction["bookedOn"], serde_json::json!("2026-03-01"));

    let new_transaction = serde_json::to_value(NewTransaction {
        account_id: AccountId(1),
        booked_on: NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
        value_on: None,
        description: "NOMINA MENSUAL DATAFORGE SL".into(),
        counterparty: None,
        amount: Money::from_minor_units(235_000),
        balance_after: None,
        category_id: None,
        notes: None,
        source: TransactionSource::Imported,
        import_id: None,
    })
    .unwrap();
    assert_camel_case(&new_transaction, "NewTransaction");
}

#[test]
fn category_serializes_in_camel_case() {
    let category = serde_json::to_value(Category {
        id: CategoryId(1),
        name: "Groceries".into(),
        kind: CategoryKind::Expense,
        color: "#d4694a".into(),
        is_system: true,
    })
    .unwrap();
    assert_camel_case(&category, "Category");
    assert_eq!(category["isSystem"], serde_json::json!(true));
}

/// Los comandos que crean entidades deserializan lo que manda el frontend, así
/// que la convención tiene que valer también en sentido contrario.
#[test]
fn new_account_deserializes_from_the_frontend_payload() {
    let payload = serde_json::json!({
        "name": "Cuenta nómina",
        "bank": "BBVA",
        "kind": "checking",
    });

    let account: NewAccount = serde_json::from_value(payload).expect("payload del frontend válido");
    assert_eq!(account.kind, AccountKind::Checking);
}

#[test]
fn bank_summary_serializes_in_camel_case() {
    let summary = serde_json::to_value(BankSummary {
        bank: "Revolut".into(),
        accounts: 2,
        income: Money::from_minor_units(50_000),
        expense: Money::from_minor_units(1_500),
        net: Money::from_minor_units(48_500),
    })
    .unwrap();
    assert_camel_case(&summary, "BankSummary");
}

/// El filtro viaja del frontend al núcleo en cada consulta del dashboard y de
/// la tabla de movimientos: si un campo no se deserializa, la vista enseña
/// datos de otro periodo sin decirlo.
#[test]
fn transaction_filter_reads_the_payload_sent_by_the_frontend() {
    let payload = serde_json::json!({
        "accountIds": [1, 2],
        "from": "2026-01-01",
        "to": "2026-03-31",
        "uncategorizedOnly": true,
    });
    let filter: TransactionFilter = serde_json::from_value(payload).expect("filtro válido");
    assert_eq!(filter.account_ids.len(), 2);
    assert!(filter.uncategorized_only);
    assert_eq!(
        filter.to.map(|date| date.to_string()).as_deref(),
        Some("2026-03-31")
    );
}

/// La vista previa de la importación se ramifica por `kind`: si la etiqueta no
/// sale como el frontend la espera, el diálogo deja de decir de dónde ha leído
/// los movimientos.
#[test]
fn statement_source_tags_the_format_the_frontend_expects() {
    let csv = serde_json::to_value(StatementSource::Csv { delimiter: ';' }).unwrap();
    assert_eq!(csv["kind"], serde_json::json!("csv"));
    assert_eq!(csv["delimiter"], serde_json::json!(";"));

    let excel = serde_json::to_value(StatementSource::Excel {
        sheet: "Movimientos".into(),
    })
    .unwrap();
    assert_eq!(excel["kind"], serde_json::json!("excel"));
    assert_eq!(excel["sheet"], serde_json::json!("Movimientos"));
}

/// La vista «Mes a mes» recibe objetos anidados: se comprueba cada nivel, no
/// solo el de fuera.
#[test]
fn monthly_analysis_serializes_in_camel_case_at_every_level() {
    use moneywatcher_core::analytics::{
        BankMonthlyFlow, CategoryChange, CategoryMonthlySpend, MonthComparison, MonthlyAnalysis,
    };

    let analysis = MonthlyAnalysis {
        months: vec!["2026-02".into()],
        totals: moneywatcher_core::analytics::FlowTotals {
            income: Money::ZERO,
            expense: Money::from_minor_units(1_000),
            net: Money::from_minor_units(-1_000),
            savings_rate_bps: 0,
        },
        month_totals: Vec::new(),
        bank_totals: Vec::new(),
        bank_months: vec![BankMonthlyFlow {
            month: "2026-02".into(),
            bank: "BBVA".into(),
            income: Money::ZERO,
            expense: Money::from_minor_units(1_000),
            net: Money::from_minor_units(-1_000),
        }],
        expense_categories: Vec::new(),
        category_months: vec![CategoryMonthlySpend {
            month: "2026-02".into(),
            category_id: Some(CategoryId(1)),
            name: "Supermercado".into(),
            color: "#000000".into(),
            total: Money::from_minor_units(1_000),
            transactions: 1,
        }],
        comparison: Some(MonthComparison {
            month: "2026-02".into(),
            baseline_months: vec!["2026-01".into()],
            current_expense: Money::from_minor_units(1_000),
            baseline_expense: Money::from_minor_units(800),
            difference: Money::from_minor_units(200),
            changes: vec![CategoryChange {
                category_id: None,
                name: "Sin categoría".into(),
                color: "#8a8a8a".into(),
                current: Money::from_minor_units(1_000),
                baseline: Money::from_minor_units(800),
                difference: Money::from_minor_units(200),
            }],
        }),
    };

    let json = serde_json::to_value(&analysis).unwrap();
    assert_camel_case(&json, "MonthlyAnalysis");
    assert_camel_case(&json["totals"], "FlowTotals");
    assert_camel_case(&json["bankMonths"][0], "BankMonthlyFlow");
    assert_camel_case(&json["categoryMonths"][0], "CategoryMonthlySpend");
    assert_camel_case(&json["comparison"], "MonthComparison");
    assert_camel_case(&json["comparison"]["changes"][0], "CategoryChange");
    assert_eq!(json["bankMonths"][0]["expense"], "10.00");
}
