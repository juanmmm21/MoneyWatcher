//! La sincronización entera contra un banco inventado: sin red, sin claves y
//! sin un solo dato real.

use std::cell::RefCell;

use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use moneywatcher_core::banksync::{
    due_jobs, job_for, needs_review, preview, record_failure, settle, BankSyncError,
    BankSyncResult, FetchStrategy, MovementSource, RawTransaction, SyncOutcome, SyncPreview,
};
use moneywatcher_core::domain::{
    AccountId, AccountKind, BankLinkId, Money, NewAccount, NewTransaction, TransactionSource,
};
use moneywatcher_core::rules::apply_rules;
use moneywatcher_core::storage::{Database, InsertSummary, NewBankLink, TransactionFilter};

const UID: &str = "07cc67f4-45d6-494b-adac-09b5cbc7e2b5";

/// Banco de mentira que respeta la fecha pedida, como uno de verdad.
#[derive(Default)]
struct FakeBank {
    transactions: RefCell<Vec<RawTransaction>>,
    reach: Option<NaiveDate>,
}

impl FakeBank {
    fn add(&self, transaction: RawTransaction) {
        self.transactions.borrow_mut().push(transaction);
    }
}

impl MovementSource for FakeBank {
    fn movements(
        &self,
        _account_uid: &str,
        from: Option<NaiveDate>,
        strategy: FetchStrategy,
    ) -> BankSyncResult<Vec<Vec<RawTransaction>>> {
        if strategy == FetchStrategy::Exact && self.reach > from {
            return Err(BankSyncError::PeriodNotAvailable);
        }
        let from = from.max(self.reach);
        let mut visible: Vec<RawTransaction> = self
            .transactions
            .borrow()
            .iter()
            .filter(|transaction| from.is_none() || transaction.booking_date >= from)
            .cloned()
            .collect();
        visible.sort_by_key(|transaction| std::cmp::Reverse(transaction.booking_date));
        Ok(visible.chunks(3).map(<[_]>::to_vec).collect())
    }
}

fn day(offset: i64) -> NaiveDate {
    Local::now().date_naive() + Duration::days(offset)
}

fn minor(raw: &str) -> i64 {
    Money::parse_flexible(raw).unwrap().minor_units()
}

fn entry(reference: Option<&str>, date: NaiveDate, amount: &str, text: &str) -> RawTransaction {
    serde_json::from_value(serde_json::json!({
        "entry_reference": reference,
        "transaction_amount": { "currency": "EUR", "amount": amount.trim_start_matches('-') },
        "credit_debit_indicator": if amount.starts_with('-') { "DBIT" } else { "CRDT" },
        "status": "BOOK",
        "booking_date": date,
        "remittance_information": [text]
    }))
    .unwrap()
}

fn row(account_id: AccountId, date: NaiveDate, amount: &str, text: &str) -> NewTransaction {
    NewTransaction {
        account_id,
        booked_on: date,
        value_on: None,
        description: text.into(),
        counterparty: None,
        amount: Money::from_minor_units(minor(amount)),
        balance_after: None,
        category_id: None,
        notes: None,
        source: TransactionSource::Imported,
        import_id: None,
    }
}

struct World {
    db: Database,
    bank: FakeBank,
    account: AccountId,
    link: BankLinkId,
}

impl World {
    fn new() -> Self {
        let mut db = Database::open_in_memory().unwrap();
        let account = db
            .create_account(&NewAccount {
                name: "Nómina".into(),
                bank: "Banco Ejemplo".into(),
                kind: AccountKind::Checking,
            })
            .unwrap()
            .id;
        authorize(&mut db, UID, 180);
        let link = db.bank_links().unwrap()[0].id;
        db.assign_bank_link(link, Some(account)).unwrap();
        World {
            db,
            bank: FakeBank::default(),
            account,
            link,
        }
    }

    fn preview(&self) -> SyncPreview {
        let job = job_for(&self.db, self.link, Local::now()).unwrap();
        let statement = job.download(&self.bank).unwrap();
        preview(&self.db, &job, &statement).unwrap()
    }

    fn sync(&mut self) -> SyncOutcome {
        let job = job_for(&self.db, self.link, Local::now()).unwrap();
        let statement = job.download(&self.bank).unwrap();
        settle(&mut self.db, &job, &statement, Local::now()).unwrap()
    }

    fn import(&mut self, rows: &[NewTransaction]) -> InsertSummary {
        self.db.insert_transactions(rows).unwrap()
    }

    fn net(&self) -> i64 {
        self.movements().iter().map(|(_, amount)| amount).sum()
    }

    fn movements(&self) -> Vec<(String, i64)> {
        self.db
            .transactions(&TransactionFilter::default())
            .unwrap()
            .into_iter()
            .map(|movement| (movement.description, movement.amount.minor_units()))
            .collect()
    }
}

fn authorize(db: &mut Database, uid: &str, days: i64) {
    db.save_bank_connection(
        "Banco Ejemplo",
        "ES",
        UID,
        Utc::now() + Duration::days(days),
        &[NewBankLink {
            remote_uid: uid.into(),
            remote_hash: "hash-estable".into(),
            label: "Cuenta ·1234".into(),
            currency: "EUR".into(),
        }],
    )
    .unwrap();
}

#[test]
fn nothing_syncs_until_the_first_download_is_accepted() {
    let mut world = World::new();
    world.bank.add(entry(Some("a"), day(-1), "-4.50", "CAFE"));
    assert!(due_jobs(&world.db, false, Local::now()).unwrap().is_empty());

    let preview = world.preview();
    assert_eq!(preview.new, 1);
    assert!(
        world.movements().is_empty(),
        "la vista previa no guarda nada"
    );

    world.sync();
    assert_eq!(world.movements().len(), 1);
    assert_eq!(due_jobs(&world.db, false, Local::now()).unwrap().len(), 1);
    assert!(
        due_jobs(&world.db, true, Local::now()).unwrap().is_empty(),
        "hoy ya se ha sincronizado"
    );
    let tomorrow = Local::now() + Duration::days(1);
    assert_eq!(due_jobs(&world.db, true, tomorrow).unwrap().len(), 1);
}

#[test]
fn an_account_with_history_only_receives_what_is_missing() {
    let mut world = World::new();
    let account = world.account;
    // El extracto llega hasta hace diez días y redacta a su manera.
    world.import(&[
        row(account, day(-40), "1850.00", "NOMINA EMPRESA INVENTADA SL"),
        row(
            account,
            day(-20),
            "-45.12",
            "COMPRA TARJ. *0000 TIENDA NORTE",
        ),
        row(account, day(-12), "-1.20", "PAGO BAR SOL"),
        row(account, day(-10), "-1.20", "PAGO BAR SOL"),
    ]);
    for (reference, offset, amount, text) in [
        ("n", -40, "1850.00", "Nomina"),
        // Asentado dos días después de la fecha del extracto.
        ("t", -18, "-45.12", "Tienda Norte"),
        ("b1", -12, "-1.20", "Bar Sol"),
        ("b2", -10, "-1.20", "Bar Sol"),
        ("b3", -9, "-1.20", "Bar Sol"),
        ("l", -3, "-60.00", "Luz"),
    ] {
        world
            .bank
            .add(entry(Some(reference), day(offset), amount, text));
    }

    let preview = world.preview();
    assert_eq!(
        (preview.downloaded, preview.already_there, preview.new),
        (6, 4, 2)
    );
    assert_eq!(preview.new_expenses.minor_units(), -6_120);
    assert_eq!(preview.new_in_covered_period, 0);
    assert_eq!(preview.missing_in_bank, 0);
    assert_eq!(preview.gap_after, None);

    world.sync();
    // La suma de la app es, al céntimo, la de los apuntes del banco.
    assert_eq!(world.net(), 185_000 - 4_512 - 3 * 120 - 6_000);
}

#[test]
fn syncing_again_adds_nothing() {
    let mut world = World::new();
    for reference in [Some("a"), None, None] {
        world.bank.add(entry(reference, day(-2), "-1.00", "CAFE"));
    }
    assert_eq!(world.sync().inserted, 3);
    for _ in 0..3 {
        let again = world.sync();
        assert_eq!((again.inserted, again.already_there), (0, 3));
        assert!(again.import.is_none(), "sin novedades no hay importación");
    }
    assert_eq!(world.db.imports(10).unwrap().len(), 1);
}

#[test]
fn a_pending_charge_enters_once_with_its_final_amount() {
    let mut world = World::new();
    let mut hold = entry(None, day(-1), "-100.00", "GASOLINERA RETENCION");
    hold.status = "PDNG".into();
    world.bank.add(hold);
    assert_eq!(world.preview().left_out.pending, 1);
    world.sync();
    assert!(world.movements().is_empty());

    world.bank.transactions.borrow_mut().clear();
    world
        .bank
        .add(entry(Some("g"), day(0), "-43.27", "GASOLINERA"));
    world.sync();
    assert_eq!(world.movements(), vec![("GASOLINERA".to_string(), -4_327)]);
}

#[test]
fn a_bank_that_renames_its_entries_does_not_duplicate_them() {
    let mut world = World::new();
    world
        .bank
        .add(entry(Some("v1"), day(-3), "-9.99", "SUSCRIPCION"));
    world.bank.add(entry(Some("v2"), day(-3), "-1.20", "BAR"));
    world.sync();

    world.bank.transactions.borrow_mut().clear();
    world
        .bank
        .add(entry(Some("w1"), day(-3), "-9.99", "SUSCRIPCION"));
    world.bank.add(entry(Some("w2"), day(-3), "-1.20", "BAR"));
    world.bank.add(entry(Some("w3"), day(-2), "-1.20", "BAR"));
    assert_eq!(world.sync().inserted, 1, "solo el café del día siguiente");
    assert_eq!(world.net(), -999 - 240);
}

#[test]
fn importing_a_statement_afterwards_does_not_duplicate() {
    let mut world = World::new();
    let account = world.account;
    world
        .bank
        .add(entry(Some("a"), day(-6), "-45.12", "Tienda Norte"));
    world
        .bank
        .add(entry(Some("b"), day(-5), "-1.20", "Bar Sol"));
    world.sync();

    let statement = [
        // Anterior a lo que dio el banco: falta de verdad, aunque el importe
        // sea el mismo que el del día siguiente.
        row(account, day(-7), "-45.12", "COMPRA TARJ. TIENDA NORTE"),
        row(account, day(-6), "-45.12", "COMPRA TARJ. TIENDA NORTE"),
        row(account, day(-5), "-1.20", "PAGO BAR SOL"),
        // Dos iguales: una ya estaba, la otra no.
        row(account, day(-5), "-1.20", "PAGO BAR SOL"),
    ];
    let first = world.import(&statement);
    assert_eq!((first.inserted, first.duplicates), (2, 2));
    let second = world.import(&statement);
    assert_eq!((second.inserted, second.duplicates), (0, 4));
    assert_eq!(world.net(), -2 * 4_512 - 2 * 120);
}

#[test]
fn a_deleted_movement_does_not_come_back() {
    let mut world = World::new();
    world.bank.add(entry(Some("a"), day(-2), "-5.00", "CAFE"));
    world.sync();
    let id = world
        .db
        .transactions(&TransactionFilter::default())
        .unwrap()[0]
        .id;
    world.db.delete_transaction(id).unwrap();
    assert_eq!(world.sync().inserted, 0);
    assert!(world.movements().is_empty());
}

#[test]
fn undoing_a_download_waits_for_the_user_and_can_be_redone() {
    let mut world = World::new();
    world.bank.add(entry(Some("a"), day(-2), "-5.00", "CAFE"));
    let import = world.sync().import.unwrap();
    world.db.revert_import(import.id).unwrap();

    assert!(due_jobs(&world.db, false, Local::now()).unwrap().is_empty());
    let link = world.db.bank_link(world.link).unwrap();
    assert!(needs_review(&link, day(0)));
    assert_eq!(world.sync().inserted, 1);
}

#[test]
fn renewing_the_permission_keeps_everything_in_place() {
    let mut world = World::new();
    world.bank.add(entry(Some("a"), day(-2), "-5.00", "CAFE"));
    world.sync();
    record_failure(
        &world.db,
        world.link,
        &BankSyncError::SessionEnded,
        Utc::now(),
    )
    .unwrap();
    assert!(matches!(
        job_for(&world.db, world.link, Local::now()),
        Err(BankSyncError::SessionEnded)
    ));
    assert!(due_jobs(&world.db, false, Local::now()).unwrap().is_empty());

    let renewed = "11111111-1111-4111-8111-111111111111";
    authorize(&mut world.db, renewed, 180);
    assert_eq!(world.db.bank_connections().unwrap().len(), 1);
    let link = world.db.bank_link(world.link).unwrap();
    assert_eq!(link.account_id, Some(world.account));
    assert_eq!(link.remote_uid, renewed);
    assert!(link.confirmed);
    assert_eq!(world.sync().inserted, 0);
}

#[test]
fn changing_the_destination_midway_saves_nothing() {
    let mut world = World::new();
    world.bank.add(entry(Some("a"), day(-2), "-5.00", "CAFE"));
    let job = job_for(&world.db, world.link, Local::now()).unwrap();
    let statement = job.download(&world.bank).unwrap();
    world.db.assign_bank_link(world.link, None).unwrap();
    assert!(matches!(
        settle(&mut world.db, &job, &statement, Local::now()),
        Err(BankSyncError::NeedsReview)
    ));
    assert!(world.movements().is_empty());
}

#[test]
fn a_bank_with_a_short_memory_is_asked_for_what_it_has() {
    let mut world = World::new();
    world.bank.add(entry(Some("a"), day(-2), "-5.00", "CAFE"));
    world.sync();
    world.bank.reach = Some(day(-5));
    world.bank.add(entry(Some("b"), day(-1), "-6.00", "PAN"));
    assert_eq!(world.sync().inserted, 1);
}

#[test]
fn the_preview_points_out_what_does_not_add_up() {
    let mut world = World::new();
    let account = world.account;
    world.import(&[row(account, day(-30), "-10.00", "ALGO")]);
    let with_balance = |reference, offset, amount, balance: &str| {
        let mut entry = entry(Some(reference), day(offset), amount, "X");
        entry.balance_after_transaction = serde_json::from_value(serde_json::json!(
            { "currency": "EUR", "amount": balance }
        ))
        .unwrap();
        entry
    };
    world.bank.add(with_balance("a", -6, "-5.00", "95.00"));
    world.bank.add(with_balance("b", -5, "-5.00", "90.00"));
    world.bank.add(with_balance("c", -4, "-5.00", "84.99"));

    let preview = world.preview();
    assert_eq!(preview.balance_checked, Some(2));
    assert_eq!(preview.balance_mismatches, 1);
    assert_eq!(preview.gap_after, Some(day(-30)), "falta de -30 a -6");

    // Un movimiento importado que el banco no menciona.
    world.bank.add(entry(Some("z"), day(-40), "-7.00", "Z"));
    assert_eq!(world.preview().missing_in_bank, 1);
}

#[test]
fn what_arrives_goes_through_the_rules() {
    let mut world = World::new();
    let groceries = world.db.category_by_name("Supermercado").unwrap().unwrap();
    world
        .db
        .create_rule(&moneywatcher_core::domain::NewRule {
            matcher: moneywatcher_core::domain::RuleMatcher::Contains,
            pattern: "tienda norte".into(),
            account_id: None,
            direction: None,
            min_amount: None,
            max_amount: None,
            category_id: groceries.id,
            priority: 100,
            origin: moneywatcher_core::domain::RuleOrigin::User,
        })
        .unwrap();
    world
        .bank
        .add(entry(Some("a"), day(-2), "-5.00", "Tienda Norte"));
    world.sync();
    assert_eq!(apply_rules(&mut world.db).unwrap().categorized, 1);
}

#[test]
fn a_failure_is_remembered_and_waits() {
    let mut world = World::new();
    world.sync();
    let now: DateTime<Local> = Local::now() + Duration::days(1);
    record_failure(
        &world.db,
        world.link,
        &BankSyncError::RateLimited,
        now.with_timezone(&Utc),
    )
    .unwrap();
    let link = world.db.bank_link(world.link).unwrap();
    assert_eq!(link.last_error.as_deref(), Some("bank_sync_rate_limited"));
    let later = |hours| due_jobs(&world.db, true, now + Duration::hours(hours)).unwrap();
    assert!(later(1).is_empty());
    assert_eq!(later(7).len(), 1);
}
