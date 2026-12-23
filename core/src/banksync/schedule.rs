//! Qué toca sincronizar, desde cuándo y hasta cuándo vale el permiso.

use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use serde::Serialize;

use crate::domain::{AccountId, BankLinkId};
use crate::storage::{BankConnection, BankLink, Database};

use super::model::{normalize_pages, FetchStrategy, RemoteStatement};
use super::reconcile::DATE_TOLERANCE_DAYS;
use super::{BankSyncError, BankSyncResult, MovementSource};

/// Con cuánta antelación se avisa de que un permiso caduca.
const EXPIRY_WARNING_DAYS: i64 = 14;

/// Lo que se pide al autorizar. Es el máximo que admiten casi todos los bancos.
const MAX_CONSENT_DAYS: i64 = 180;

/// Días que se vuelven a pedir en cada descarga. Un banco puede asentar hoy un
/// movimiento con fecha de la semana pasada.
const OVERLAP_DAYS: i64 = 14;

/// Días de historia ya importada que se contrastan la primera vez.
const FIRST_OVERLAP_DAYS: i64 = 90;

/// Pasado este tiempo sin sincronizar, el banco puede no llegar tan atrás
/// (muchos solo dan 90 días) y quedaría un hueco sin que nadie se enterase: se
/// pide al usuario que revise la descarga en vez de darla por buena.
const STALE_AFTER_DAYS: i64 = 85;

/// Espera tras un fallo antes de volver a intentarlo sola. Es la que recomienda
/// Enable Banking: los bancos suelen admitir cuatro consultas al día.
const RETRY_AFTER_HOURS: i64 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Active,
    Expiring,
    Ended,
}

pub fn connection_state(connection: &BankConnection, now: DateTime<Utc>) -> ConnectionState {
    if connection.ended || connection.valid_until <= now {
        ConnectionState::Ended
    } else if connection.valid_until - now <= Duration::days(EXPIRY_WARNING_DAYS) {
        ConnectionState::Expiring
    } else {
        ConnectionState::Active
    }
}

/// Hasta cuándo pedir el permiso. El margen evita pasarse del máximo del banco
/// por los segundos que tarda en llegar la petición.
pub fn consent_expiry(maximum_seconds: i64, now: DateTime<Utc>) -> DateTime<Utc> {
    let seconds = maximum_seconds.clamp(3_600, MAX_CONSENT_DAYS * 86_400);
    now + Duration::seconds(seconds) - Duration::minutes(5)
}

/// Periodo que se pide y desde qué día se admiten movimientos nuevos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FetchPlan {
    pub from: Option<NaiveDate>,
    pub insert_from: Option<NaiveDate>,
    pub strategy: FetchStrategy,
}

impl FetchPlan {
    fn since(from: NaiveDate, strategy: FetchStrategy) -> Self {
        FetchPlan {
            from: Some(from),
            // En los primeros días no se puede distinguir un movimiento que
            // falta de uno que el extracto fechó antes del periodo pedido.
            insert_from: Some(from + Duration::days(DATE_TOLERANCE_DAYS)),
            strategy,
        }
    }

    fn new(link: &BankLink, latest_local: Option<NaiveDate>, today: NaiveDate) -> Self {
        match (link.synced_through, latest_local) {
            (Some(through), _) if link.confirmed && !is_stale(through, today) => {
                FetchPlan::since(through - Duration::days(OVERLAP_DAYS), FetchStrategy::Exact)
            }
            (Some(through), _) => FetchPlan::since(
                through - Duration::days(OVERLAP_DAYS),
                FetchStrategy::Longest,
            ),
            (None, Some(latest)) => FetchPlan::since(
                latest.min(today) - Duration::days(FIRST_OVERLAP_DAYS),
                FetchStrategy::Longest,
            ),
            (None, None) => FetchPlan {
                from: None,
                insert_from: None,
                strategy: FetchStrategy::Longest,
            },
        }
    }
}

fn is_stale(through: NaiveDate, today: NaiveDate) -> bool {
    (today - through).num_days() > STALE_AFTER_DAYS
}

/// La cuenta no se sincroniza sola hasta que el usuario acepte una descarga.
pub fn needs_review(link: &BankLink, today: NaiveDate) -> bool {
    !link.confirmed
        || link
            .synced_through
            .is_none_or(|through| is_stale(through, today))
}

/// Una descarga por hacer, con todo lo necesario para no volver a la base de
/// datos mientras el banco contesta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncJob {
    pub link_id: BankLinkId,
    pub account_id: AccountId,
    pub account_uid: String,
    pub plan: FetchPlan,
}

impl SyncJob {
    pub fn download(&self, source: &dyn MovementSource) -> BankSyncResult<RemoteStatement> {
        let FetchPlan { from, strategy, .. } = self.plan;
        let pages = match source.movements(&self.account_uid, from, strategy) {
            Err(BankSyncError::PeriodNotAvailable) if strategy == FetchStrategy::Exact => {
                source.movements(&self.account_uid, from, FetchStrategy::Longest)
            }
            result => result,
        }?;
        Ok(normalize_pages(pages))
    }
}

/// Descarga de una cuenta concreta, esté o no confirmada.
pub fn job_for(
    database: &Database,
    link_id: BankLinkId,
    now: DateTime<Local>,
) -> BankSyncResult<SyncJob> {
    let link = database.bank_link(link_id)?;
    let connection = database.bank_connection(link.connection_id)?;
    if connection_state(&connection, now.with_timezone(&Utc)) == ConnectionState::Ended {
        return Err(BankSyncError::SessionEnded);
    }
    let account_id = link.account_id.ok_or(BankSyncError::NeedsReview)?;
    let latest = database.latest_imported_date(account_id)?;
    Ok(SyncJob {
        link_id,
        account_id,
        plan: FetchPlan::new(&link, latest, now.date_naive()),
        account_uid: link.remote_uid,
    })
}

/// Cuentas que toca descargar. En automático, cada una como mucho una vez al
/// día, y tras un fallo no se insiste hasta pasadas unas horas.
pub fn due_jobs(
    database: &Database,
    automatic: bool,
    now: DateTime<Local>,
) -> BankSyncResult<Vec<SyncJob>> {
    let mut jobs = Vec::new();
    for link in database.bank_links()? {
        if link.account_id.is_none() || needs_review(&link, now.date_naive()) {
            continue;
        }
        if automatic && !is_due(&link, now) {
            continue;
        }
        match job_for(database, link.id, now) {
            Ok(job) => jobs.push(job),
            // La interfaz ya enseña la conexión como caducada.
            Err(BankSyncError::SessionEnded) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(jobs)
}

fn is_due(link: &BankLink, now: DateTime<Local>) -> bool {
    let synced_today = link
        .last_success_at
        .is_some_and(|at| at.with_timezone(&Local).date_naive() >= now.date_naive());
    let failed_recently = link.last_error.is_some()
        && link
            .last_attempt_at
            .is_some_and(|at| now.with_timezone(&Utc) - at < Duration::hours(RETRY_AFTER_HOURS));
    !synced_today && !failed_recently
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::BankConnectionId;

    fn date(month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, month, day).unwrap()
    }

    fn link() -> BankLink {
        BankLink {
            id: BankLinkId(1),
            connection_id: BankConnectionId(1),
            remote_uid: String::new(),
            label: "Cuenta".into(),
            currency: "EUR".into(),
            account_id: Some(AccountId(1)),
            confirmed: true,
            synced_through: Some(date(3, 20)),
            last_success_at: None,
            last_attempt_at: None,
            last_error: None,
        }
    }

    #[test]
    fn a_daily_download_overlaps_the_previous_one() {
        let plan = FetchPlan::new(&link(), Some(date(3, 20)), date(3, 21));
        assert_eq!(plan.from, Some(date(3, 6)));
        assert_eq!(plan.insert_from, Some(date(3, 9)));
        assert_eq!(plan.strategy, FetchStrategy::Exact);
    }

    #[test]
    fn the_first_download_overlaps_what_was_imported() {
        let mut first = link();
        first.confirmed = false;
        first.synced_through = None;
        let plan = FetchPlan::new(&first, Some(date(6, 30)), date(7, 10));
        assert_eq!(plan.from, Some(date(4, 1)));

        let empty = FetchPlan::new(&first, None, date(7, 10));
        assert_eq!(empty.from, None);
        assert_eq!(empty.insert_from, None);
    }

    #[test]
    fn months_without_syncing_ask_for_a_review() {
        assert!(!needs_review(&link(), date(6, 13)));
        assert!(needs_review(&link(), date(6, 14)));
    }

    #[test]
    fn once_a_day_and_without_insisting_after_a_failure() {
        let now = Local::now();
        let utc = now.with_timezone(&Utc);
        let mut link = link();
        assert!(is_due(&link, now));

        link.last_success_at = Some(utc);
        link.last_attempt_at = Some(utc);
        assert!(!is_due(&link, now));

        link.last_success_at = Some(utc - Duration::days(1));
        link.last_error = Some("bank_sync_rate_limited".into());
        link.last_attempt_at = Some(utc - Duration::hours(5));
        assert!(!is_due(&link, now));
        link.last_attempt_at = Some(utc - Duration::hours(6));
        assert!(is_due(&link, now));
    }

    #[test]
    fn warns_before_the_permission_ends() {
        let now = Utc::now();
        let mut connection = BankConnection {
            id: BankConnectionId(1),
            bank_name: "Banco Ejemplo".into(),
            country: "ES".into(),
            session_id: String::new(),
            valid_until: now + Duration::days(30),
            ended: false,
        };
        assert_eq!(connection_state(&connection, now), ConnectionState::Active);
        connection.valid_until = now + Duration::days(14);
        assert_eq!(
            connection_state(&connection, now),
            ConnectionState::Expiring
        );
        connection.valid_until = now;
        assert_eq!(connection_state(&connection, now), ConnectionState::Ended);
    }

    #[test]
    fn never_asks_for_more_than_the_bank_allows() {
        let now = Utc::now();
        assert!(consent_expiry(90 * 86_400, now) < now + Duration::days(90));
        assert!(consent_expiry(730 * 86_400, now) < now + Duration::days(180));
    }
}
