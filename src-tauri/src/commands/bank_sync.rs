//! Sincronización con los bancos. Estos comandos hablan con la red, así que
//! ninguno retiene la base de datos mientras espera una respuesta y todos los
//! que esperan van fuera del hilo de la ventana (`async`).

use std::path::{Path, PathBuf};

use chrono::{Local, Utc};
use moneywatcher_core::banksync::{
    self, connection_state, consent_expiry, due_jobs, job_for, needs_review, parse_callback,
    random_state, record_failure, settle, AuthorizationRequest, BankClient, BankOption,
    BankSyncError, BankSyncSettings, ConnectionState, Credentials, PendingAuthorization,
    SyncOutcome, SyncPreview, PENDING_KEY, SETTINGS_KEY,
};
use moneywatcher_core::domain::{AccountId, BankConnectionId, BankLinkId};
use moneywatcher_core::rules::{apply_rules, CategorizationSummary};
use moneywatcher_core::storage::{BankConnection, BankLink, Database, NewBankLink};
use moneywatcher_core::transfers::{self, TransferDetection};
use serde::Serialize;
use tauri::State;
use tauri_plugin_opener::OpenerExt;

use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

/// Una clave RSA ocupa unos 3 KB; algo mucho mayor es otro fichero.
const MAX_KEY_BYTES: u64 = 64 * 1024;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BankLinkView {
    #[serde(flatten)]
    pub link: BankLink,
    /// Hay que aceptar una descarga antes de que se sincronice sola.
    pub needs_review: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BankConnectionView {
    #[serde(flatten)]
    pub connection: BankConnection,
    pub state: ConnectionState,
    pub links: Vec<BankLinkView>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BankSyncStatus {
    /// `None` hasta que el usuario carga su clave: nada sale a la red.
    pub settings: Option<BankSyncSettings>,
    /// Banco cuya autorización está a medias.
    pub pending_bank: Option<String>,
    pub connections: Vec<BankConnectionView>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkFailure {
    pub link_id: BankLinkId,
    pub code: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    /// Cuentas que tocaba descargar. Cero en automático es lo normal: ya están
    /// al día.
    pub attempted: usize,
    pub inserted: usize,
    pub failures: Vec<LinkFailure>,
    pub categorization: CategorizationSummary,
    pub transfers: Option<TransferDetection>,
}

fn settings(database: &Database) -> CommandResult<Option<BankSyncSettings>> {
    Ok(database
        .setting(SETTINGS_KEY)?
        .map(|raw| serde_json::from_str(&raw))
        .transpose()?)
}

fn save_settings(database: &Database, settings: &BankSyncSettings) -> CommandResult<()> {
    Ok(database.set_setting(SETTINGS_KEY, &serde_json::to_string(settings)?)?)
}

fn status(database: &Database) -> CommandResult<BankSyncStatus> {
    let now = Local::now();
    let links = database.bank_links()?;
    let pending: Option<PendingAuthorization> = database
        .setting(PENDING_KEY)?
        .map(|raw| serde_json::from_str(&raw))
        .transpose()?;
    Ok(BankSyncStatus {
        settings: settings(database)?,
        pending_bank: pending.map(|pending| pending.bank_name),
        connections: database
            .bank_connections()?
            .into_iter()
            .map(|connection| BankConnectionView {
                state: connection_state(&connection, now.with_timezone(&Utc)),
                links: links
                    .iter()
                    .filter(|link| link.connection_id == connection.id)
                    .map(|link| BankLinkView {
                        needs_review: needs_review(link, now.date_naive()),
                        link: link.clone(),
                    })
                    .collect(),
                connection,
            })
            .collect(),
    })
}

/// Cliente listo para usar, con la clave leída de su fichero.
fn client(state: &AppState) -> CommandResult<(BankClient, BankSyncSettings)> {
    let settings = settings(&*state.database()?)?.ok_or(BankSyncError::NotConfigured)?;
    let pem = std::fs::read(state.bank_key_path()).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => CommandError::from(BankSyncError::NotConfigured),
        _ => error.into(),
    })?;
    let credentials = Credentials::from_pem(&settings.application_id, &pem)?;
    Ok((BankClient::new(credentials), settings))
}

#[tauri::command]
pub fn bank_sync_status(state: State<'_, AppState>) -> CommandResult<BankSyncStatus> {
    status(&*state.database()?)
}

/// Carga la clave descargada de Enable Banking.
///
/// El fichero se llama como la aplicación, así que con elegirlo basta. Antes de
/// guardar nada se comprueba contra Enable Banking que clave y aplicación
/// casan, y de ahí sale también la dirección de vuelta.
#[tauri::command(async)]
pub fn configure_bank_sync(
    state: State<'_, AppState>,
    key_path: String,
) -> CommandResult<BankSyncStatus> {
    let path = PathBuf::from(&key_path);
    if std::fs::metadata(&path)?.len() > MAX_KEY_BYTES {
        return Err(BankSyncError::InvalidKey.into());
    }
    let pem = std::fs::read(&path)?;
    let credentials = Credentials::from_pem(&application_id_from(&path), &pem)?;
    let application_id = credentials.application_id().to_string();
    let application = BankClient::new(credentials).application()?;
    let redirect_url = application
        .redirect_urls
        .into_iter()
        .find(|url| url.starts_with("https://"))
        .ok_or(BankSyncError::NoRedirectUrl)?;

    write_private(&state.bank_key_path(), &pem)?;
    let database = state.database()?;
    save_settings(
        &database,
        &BankSyncSettings {
            application_id,
            redirect_url,
            countries: application.countries,
            active: application.active,
            enabled: true,
        },
    )?;
    status(&database)
}

/// Vuelve a mirar si la aplicación está activa, tras enlazar una cuenta.
#[tauri::command(async)]
pub fn refresh_bank_sync(state: State<'_, AppState>) -> CommandResult<BankSyncStatus> {
    let (client, mut settings) = client(&state)?;
    let application = client.application()?;
    settings.active = application.active;
    settings.countries = application.countries;
    let database = state.database()?;
    save_settings(&database, &settings)?;
    status(&database)
}

#[tauri::command]
pub fn set_bank_sync_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> CommandResult<BankSyncStatus> {
    let database = state.database()?;
    let mut settings = settings(&database)?.ok_or(BankSyncError::NotConfigured)?;
    settings.enabled = enabled;
    save_settings(&database, &settings)?;
    status(&database)
}

#[tauri::command(async)]
pub fn list_sync_banks(
    state: State<'_, AppState>,
    country: String,
) -> CommandResult<Vec<BankOption>> {
    Ok(client(&state)?.0.banks(&country)?)
}

/// Abre la autorización del banco en el navegador del usuario. Las claves del
/// banco se escriben allí; por la app no pasan.
#[tauri::command(async)]
pub fn start_bank_authorization(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    bank_name: String,
    country: String,
    maximum_consent_validity: i64,
) -> CommandResult<BankSyncStatus> {
    let (client, settings) = client(&state)?;
    let pending = PendingAuthorization {
        state: random_state()?,
        bank_name,
        country,
    };
    let url = client.start_authorization(&AuthorizationRequest {
        bank_name: &pending.bank_name,
        country: &pending.country,
        valid_until: consent_expiry(maximum_consent_validity, Utc::now()),
        state: &pending.state,
        redirect_url: &settings.redirect_url,
    })?;

    state
        .database()?
        .set_setting(PENDING_KEY, &serde_json::to_string(&pending)?)?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|_| CommandError::new("browser_failed", "could not open the web browser"))?;
    status(&*state.database()?)
}

/// Termina la autorización con la dirección a la que ha vuelto el navegador.
#[tauri::command(async)]
pub fn complete_bank_authorization(
    state: State<'_, AppState>,
    address: String,
) -> CommandResult<BankSyncStatus> {
    let raw = state
        .database()?
        .setting(PENDING_KEY)?
        .ok_or(BankSyncError::InvalidCallback)?;
    let pending: PendingAuthorization = serde_json::from_str(&raw)?;
    let code = parse_callback(&address, &pending.state)?;
    let session = client(&state)?.0.authorize_session(&code)?;

    let links: Vec<NewBankLink> = session
        .accounts
        .iter()
        .filter_map(|account| {
            Some(NewBankLink {
                remote_uid: account.uid.clone()?,
                remote_hash: account.identification_hash.clone(),
                label: account.label(),
                currency: account.currency.clone(),
            })
        })
        .collect();

    let mut database = state.database()?;
    // El código es de un solo uso: haya cuentas o no, este ya no sirve.
    database.delete_setting(PENDING_KEY)?;
    if links.is_empty() {
        return Err(BankSyncError::AccountNotLinked.into());
    }
    database.save_bank_connection(
        &pending.bank_name,
        &pending.country,
        &session.id,
        session.valid_until,
        &links,
    )?;
    status(&database)
}

#[tauri::command]
pub fn cancel_bank_authorization(state: State<'_, AppState>) -> CommandResult<BankSyncStatus> {
    let database = state.database()?;
    database.delete_setting(PENDING_KEY)?;
    status(&database)
}

#[tauri::command]
pub fn assign_bank_link(
    state: State<'_, AppState>,
    link_id: BankLinkId,
    account_id: Option<AccountId>,
) -> CommandResult<BankSyncStatus> {
    let database = state.database()?;
    database.assign_bank_link(link_id, account_id)?;
    status(&database)
}

/// Descarga una cuenta y enseña qué pasaría al guardarla.
#[tauri::command(async)]
pub fn preview_bank_link(
    state: State<'_, AppState>,
    link_id: BankLinkId,
) -> CommandResult<SyncPreview> {
    let _running = state.start_bank_sync()?;
    let job = job_for(&*state.database()?, link_id, Local::now())?;
    let (client, _) = client(&state)?;
    let statement = match job.download(&client) {
        Ok(statement) => statement,
        Err(error) => {
            record_failure(&*state.database()?, link_id, &error, Utc::now())?;
            return Err(error.into());
        }
    };
    let preview = banksync::preview(&*state.database()?, &job, &statement)?;
    state.keep_bank_download(job, statement)?;
    Ok(preview)
}

/// Guarda exactamente la descarga que el usuario acaba de revisar. No se vuelve
/// a pedir: pasada una hora de la autorización, muchos bancos dan menos historia.
#[tauri::command(async)]
pub fn confirm_bank_link(
    state: State<'_, AppState>,
    link_id: BankLinkId,
) -> CommandResult<SyncReport> {
    let (job, statement) = state
        .take_bank_download(link_id)?
        .ok_or(BankSyncError::NeedsReview)?;
    let mut database = state.database()?;
    let outcome = settle(&mut database, &job, &statement, Local::now())?;
    finish(&mut database, 1, &[outcome], Vec::new())
}

/// Descarga lo nuevo de todas las cuentas confirmadas.
///
/// En automático respeta la pausa y el ritmo de una vez al día; a mano, no. Que
/// falle un banco no impide seguir con los demás.
#[tauri::command(async)]
pub fn sync_banks(state: State<'_, AppState>, automatic: bool) -> CommandResult<SyncReport> {
    let _running = state.start_bank_sync()?;
    let jobs = {
        let database = state.database()?;
        match settings(&database)? {
            Some(settings) if settings.enabled || !automatic => {
                due_jobs(&database, automatic, Local::now())?
            }
            _ => Vec::new(),
        }
    };
    if jobs.is_empty() {
        return Ok(SyncReport {
            attempted: 0,
            inserted: 0,
            failures: Vec::new(),
            categorization: CategorizationSummary::default(),
            transfers: None,
        });
    }

    let (client, _) = client(&state)?;
    let mut outcomes = Vec::new();
    let mut failures = Vec::new();
    for job in &jobs {
        let downloaded = job.download(&client);
        let mut database = state.database()?;
        let result =
            downloaded.and_then(|statement| settle(&mut database, job, &statement, Local::now()));
        match result {
            Ok(outcome) => outcomes.push(outcome),
            Err(error) => {
                record_failure(&database, job.link_id, &error, Utc::now())?;
                failures.push(LinkFailure {
                    link_id: job.link_id,
                    code: error.code(),
                });
            }
        }
    }
    finish(&mut *state.database()?, jobs.len(), &outcomes, failures)
}

/// Lo mismo que tras importar un extracto: reglas y traspasos.
fn finish(
    database: &mut Database,
    attempted: usize,
    outcomes: &[SyncOutcome],
    failures: Vec<LinkFailure>,
) -> CommandResult<SyncReport> {
    let inserted = outcomes.iter().map(|outcome| outcome.inserted).sum();
    let categorization = apply_rules(database)?;
    let transfers = if transfers::detection_enabled(database)? {
        Some(transfers::detect_transfers(database)?)
    } else {
        None
    };
    Ok(SyncReport {
        attempted,
        inserted,
        failures,
        categorization,
        transfers,
    })
}

/// Olvida un banco y retira el permiso. Los movimientos se quedan.
///
/// Si no hay red, se olvida igual: el permiso caduca solo y lo contrario sería
/// no dejar desconectar un banco. La respuesta dice si se llegó a retirar.
#[tauri::command(async)]
pub fn disconnect_bank(
    state: State<'_, AppState>,
    connection_id: BankConnectionId,
) -> CommandResult<bool> {
    let connection = state.database()?.bank_connection(connection_id)?;
    let revoked = connection.ended || revoke(&state, &[connection]);
    state.database()?.delete_bank_connection(connection_id)?;
    Ok(revoked)
}

/// Borra la clave y todos los permisos. Los movimientos se quedan.
#[tauri::command(async)]
pub fn forget_bank_sync(state: State<'_, AppState>) -> CommandResult<bool> {
    let connections = state.database()?.bank_connections()?;
    let revoked = revoke(&state, &connections);
    match std::fs::remove_file(state.bank_key_path()) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    let database = state.database()?;
    for connection in connections {
        database.delete_bank_connection(connection.id)?;
    }
    database.delete_setting(PENDING_KEY)?;
    database.delete_setting(SETTINGS_KEY)?;
    Ok(revoked)
}

fn revoke(state: &AppState, connections: &[BankConnection]) -> bool {
    let Ok((client, _)) = client(state) else {
        return connections.is_empty();
    };
    // Se recorren todos aunque falle uno: cada permiso retirado cuenta.
    let failed = connections
        .iter()
        .filter(|connection| !connection.ended)
        .map(|connection| client.close_session(&connection.session_id))
        // Una sesión que el banco ya dio por cerrada también está retirada.
        .filter(|result| !matches!(result, Ok(()) | Err(BankSyncError::SessionEnded)))
        .count();
    failed == 0
}

/// El navegador añade « (1)» al nombre si el fichero ya existía.
fn application_id_from(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().chars().take(36).collect())
        .unwrap_or_default()
}

/// Escribe la clave de forma que solo la pueda leer su dueño, desde el primer
/// momento: crearla y cambiarle los permisos después dejaría un hueco.
fn write_private(path: &Path, contents: &[u8]) -> CommandResult<()> {
    use std::io::Write;

    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(contents)?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_application_id_comes_from_the_file_name() {
        let id = "00000000-0000-4000-8000-000000000001";
        for name in [format!("{id}.pem"), format!("{id} (1).pem")] {
            assert_eq!(application_id_from(Path::new(&name)), id);
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_key_is_readable_only_by_its_owner() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("moneywatcher-key-{}", std::process::id()));
        write_private(&path, b"uno").unwrap();
        write_private(&path, b"dos").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(std::fs::read(&path).unwrap(), b"dos");
        std::fs::remove_file(&path).unwrap();
    }
}
