use crate::storage::StorageError;

/// Fallos de la sincronización, ya clasificados por lo que el usuario puede
/// hacer con cada uno. Los textos nunca incluyen la respuesta del banco: podría
/// llevar datos de la cuenta y acabaría guardada como último error.
#[derive(Debug, thiserror::Error)]
pub enum BankSyncError {
    #[error("bank sync is not configured")]
    NotConfigured,
    #[error("the file is not a usable RSA private key")]
    InvalidKey,
    #[error("the application id is not valid")]
    InvalidApplicationId,
    #[error("the application has no https redirect url")]
    NoRedirectUrl,
    #[error("Enable Banking rejected the application credentials")]
    CredentialsRejected,
    #[error("the address does not come from a bank authorisation")]
    InvalidCallback,
    #[error("that address belongs to a different authorisation")]
    StateMismatch,
    #[error("the authorisation was cancelled or refused")]
    AuthorizationDenied,
    #[error("the authorisation code has expired or was already used")]
    CodeExpired,
    #[error("the redirect url is not registered in the application")]
    RedirectNotAllowed,
    #[error("the account is not linked to the application")]
    AccountNotLinked,
    #[error("the bank no longer accepts this authorisation")]
    SessionEnded,
    #[error("the bank does not allow more queries for now")]
    RateLimited,
    #[error("the bank asks the user to confirm something first")]
    BankNeedsAttention,
    #[error("the bank is not answering properly")]
    BankUnavailable,
    #[error("the bank does not offer that period")]
    PeriodNotAvailable,
    #[error("could not reach Enable Banking")]
    Unreachable,
    #[error("Enable Banking sent an answer that cannot be read")]
    MalformedAnswer,
    #[error("Enable Banking refused the request (status {0})")]
    Refused(u16),
    #[error("this account has to be reviewed before syncing it")]
    NeedsReview,
    #[error(transparent)]
    Storage(#[from] StorageError),
}

pub type BankSyncResult<T> = Result<T, BankSyncError>;

impl BankSyncError {
    /// Código estable: es lo que se guarda como último error y lo que la
    /// interfaz traduce a una frase.
    pub const fn code(&self) -> &'static str {
        match self {
            BankSyncError::NotConfigured => "bank_sync_not_configured",
            BankSyncError::InvalidKey => "bank_sync_invalid_key",
            BankSyncError::InvalidApplicationId => "bank_sync_invalid_application_id",
            BankSyncError::NoRedirectUrl => "bank_sync_no_redirect_url",
            BankSyncError::CredentialsRejected => "bank_sync_credentials_rejected",
            BankSyncError::InvalidCallback => "bank_sync_invalid_callback",
            BankSyncError::StateMismatch => "bank_sync_state_mismatch",
            BankSyncError::AuthorizationDenied => "bank_sync_authorization_denied",
            BankSyncError::CodeExpired => "bank_sync_code_expired",
            BankSyncError::RedirectNotAllowed => "bank_sync_redirect_not_allowed",
            BankSyncError::AccountNotLinked => "bank_sync_account_not_linked",
            BankSyncError::SessionEnded => "bank_sync_session_ended",
            BankSyncError::RateLimited => "bank_sync_rate_limited",
            BankSyncError::BankNeedsAttention => "bank_sync_bank_needs_attention",
            BankSyncError::BankUnavailable => "bank_sync_bank_unavailable",
            BankSyncError::PeriodNotAvailable => "bank_sync_period_not_available",
            BankSyncError::Unreachable => "bank_sync_unreachable",
            BankSyncError::MalformedAnswer => "bank_sync_malformed_answer",
            BankSyncError::Refused(_) => "bank_sync_refused",
            BankSyncError::NeedsReview => "bank_sync_needs_review",
            BankSyncError::Storage(_) => "database_error",
        }
    }

    /// Clasifica una respuesta de error por su código de texto. El HTTP no
    /// basta: un 401 puede ser la clave de la aplicación o la sesión del banco,
    /// y la solución es distinta.
    pub(super) fn from_api(status: u16, error: Option<&str>) -> Self {
        match error.unwrap_or_default() {
            "EXPIRED_SESSION"
            | "CLOSED_SESSION"
            | "REVOKED_SESSION"
            | "SESSION_DOES_NOT_EXIST"
            | "WRONG_SESSION_STATUS" => BankSyncError::SessionEnded,
            "ASPSP_RATE_LIMIT_EXCEEDED" => BankSyncError::RateLimited,
            "ASPSP_PSU_ACTION_REQUIRED" => BankSyncError::BankNeedsAttention,
            "ASPSP_ERROR" | "ASPSP_TIMEOUT" => BankSyncError::BankUnavailable,
            "WRONG_TRANSACTIONS_PERIOD" => BankSyncError::PeriodNotAvailable,
            "EXPIRED_AUTHORIZATION_CODE" | "WRONG_AUTHORIZATION_CODE" | "ALREADY_AUTHORIZED" => {
                BankSyncError::CodeExpired
            }
            "REDIRECT_URI_NOT_ALLOWED" => BankSyncError::RedirectNotAllowed,
            "NO_ACCOUNTS_ADDED" | "ASPSP_ACCOUNT_NOT_ACCESSIBLE" | "ACCOUNT_DOES_NOT_EXIST" => {
                BankSyncError::AccountNotLinked
            }
            "UNAUTHORIZED_ACCESS" | "AUTHORIZATION_NOT_PROVIDED" | "ACCESS_DENIED" => {
                BankSyncError::CredentialsRejected
            }
            _ => match status {
                401 | 403 => BankSyncError::CredentialsRejected,
                429 => BankSyncError::RateLimited,
                408 | 500..=599 => BankSyncError::BankUnavailable,
                other => BankSyncError::Refused(other),
            },
        }
    }
}
