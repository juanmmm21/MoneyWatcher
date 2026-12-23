//! Sincronización opcional con los bancos a través de Enable Banking (PSD2).
//!
//! Es una de las tres salidas a la red del producto y va con las condiciones de
//! las otras dos (ADR 0009): **apagada mientras el usuario no la configure**,
//! con el endpoint clavado en el código y avisando antes de lo que implica.
//! Solo pide permiso de lectura de movimientos: ni saldos ni pagos.
//!
//! El trabajo se parte en tres pasos para no tener la base bloqueada mientras
//! un banco contesta, que puede tardar un minuto: [`due_jobs`] decide qué toca,
//! [`SyncJob::download`] habla con la red y [`settle`] guarda el resultado.

mod auth;
mod client;
mod error;
mod model;
mod reconcile;
mod schedule;
mod sync;

pub use auth::{parse_callback, random_state, Credentials};
pub use client::{
    Application, AuthorizationRequest, BankClient, BankOption, MovementSource, RemoteAccount,
    Session, API_ENDPOINT,
};
pub use error::{BankSyncError, BankSyncResult};
pub use model::{normalize_pages, FetchStrategy, RawTransaction, RemoteEntry, RemoteStatement};
pub use reconcile::{reconcile, Decision, IncomingMovement, LocalMovement, DATE_TOLERANCE_DAYS};
pub use schedule::{
    connection_state, consent_expiry, due_jobs, job_for, needs_review, ConnectionState, FetchPlan,
    SyncJob,
};
pub(crate) use sync::EntryMap;
pub use sync::{preview, record_failure, settle, LeftOut, PreviewRow, SyncOutcome, SyncPreview};

use serde::{Deserialize, Serialize};

/// Clave del ajuste con la configuración de la sincronización.
pub const SETTINGS_KEY: &str = "bank_sync.settings";

/// Clave de la autorización a medias: el usuario está en la web de su banco.
pub const PENDING_KEY: &str = "bank_sync.pending";

/// Lo que se sabe de la aplicación que el usuario registró a su nombre. No
/// incluye la clave privada, que vive en su propio fichero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BankSyncSettings {
    pub application_id: String,
    pub redirect_url: String,
    /// Países en los que esa aplicación puede buscar bancos.
    pub countries: Vec<String>,
    /// Enable Banking no deja leer nada hasta que se enlaza una cuenta propia.
    pub active: bool,
    /// Sincronización automática encendida.
    pub enabled: bool,
}

/// Autorización empezada y pendiente de que el banco devuelva al usuario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingAuthorization {
    pub state: String,
    pub bank_name: String,
    pub country: String,
}
