//! Cliente de la API de Enable Banking.

use std::collections::HashSet;
use std::time::Duration;

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use ureq::http::Response;
use ureq::Body;

use super::auth::is_uuid;
use super::model::{FetchStrategy, RawTransaction};
use super::{BankSyncError, BankSyncResult, Credentials};

/// Clavado en el código por la misma razón que el de la consulta de marcas: un
/// endpoint configurable sería una forma de mandar la identidad de la
/// aplicación, y con ella los movimientos, a cualquier sitio.
pub const API_ENDPOINT: &str = "https://api.enablebanking.com";

/// Detrás de cada petición está la API de un banco, y las hay muy lentas.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(90);

/// Tope de páginas. Ninguna cuenta personal se acerca; está para que un banco
/// que encadene páginas sin fin no deje la app descargando para siempre.
const MAX_PAGES: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Application {
    pub environment: String,
    pub redirect_urls: Vec<String>,
    pub active: bool,
    pub countries: Vec<String>,
}

/// Banco disponible, tal y como lo elige el usuario.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct BankOption {
    pub name: String,
    pub country: String,
    /// Segundos que el banco deja vivir una autorización.
    pub maximum_consent_validity: i64,
}

#[derive(Debug, Clone, Deserialize)]
struct BankList {
    aspsps: Vec<BankOption>,
}

/// Lo que hace falta para mandar al usuario a su banco.
#[derive(Debug, Clone)]
pub struct AuthorizationRequest<'a> {
    pub bank_name: &'a str,
    pub country: &'a str,
    pub valid_until: DateTime<Utc>,
    pub state: &'a str,
    pub redirect_url: &'a str,
}

#[derive(Debug, Clone, Deserialize)]
struct AuthorizationResponse {
    url: String,
}

#[derive(Debug, Clone, Deserialize)]
struct AccountNumber {
    iban: Option<String>,
}

/// Cuenta que abre una autorización. El titular y su dirección también llegan,
/// pero no se declaran aquí: la app no los necesita.
#[derive(Debug, Clone, Deserialize)]
pub struct RemoteAccount {
    /// Ausente si el banco no deja leerla (cuentas cerradas o bloqueadas).
    pub uid: Option<String>,
    pub identification_hash: String,
    pub currency: String,
    account_id: Option<AccountNumber>,
    details: Option<String>,
    product: Option<String>,
}

impl RemoteAccount {
    /// Nombre para distinguirla: el del producto y los cuatro últimos dígitos.
    /// El IBAN entero no se guarda.
    pub fn label(&self) -> String {
        let name = [&self.details, &self.product]
            .into_iter()
            .flatten()
            .map(|name| name.trim())
            .find(|name| !name.is_empty())
            .unwrap_or("Cuenta");
        let digits: Vec<char> = self
            .account_id
            .iter()
            .filter_map(|number| number.iban.as_deref())
            .flat_map(str::chars)
            .filter(|ch| !ch.is_whitespace())
            .collect();
        if digits.len() < 4 {
            return name.to_string();
        }
        let tail: String = digits[digits.len() - 4..].iter().collect();
        format!("{name} ·{tail}")
    }
}

#[derive(Debug, Clone, Deserialize)]
struct SessionAccess {
    valid_until: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
struct SessionResponse {
    session_id: String,
    accounts: Vec<RemoteAccount>,
    access: SessionAccess,
}

/// Autorización concedida.
#[derive(Debug, Clone)]
pub struct Session {
    pub id: String,
    pub valid_until: DateTime<Utc>,
    pub accounts: Vec<RemoteAccount>,
}

#[derive(Debug, Deserialize)]
struct TransactionsPage {
    transactions: Vec<RawTransaction>,
    continuation_key: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ErrorBody {
    error: Option<String>,
}

/// De dónde salen los movimientos. Es una interfaz para poder probar toda la
/// sincronización sin red ni claves.
pub trait MovementSource {
    /// Todas las páginas del periodo, o un error: nunca una descarga a medias,
    /// que se guardaría como si fuera completa.
    fn movements(
        &self,
        account_uid: &str,
        from: Option<NaiveDate>,
        strategy: FetchStrategy,
    ) -> BankSyncResult<Vec<Vec<RawTransaction>>>;
}

pub struct BankClient {
    agent: ureq::Agent,
    base_url: String,
    credentials: Credentials,
}

impl BankClient {
    pub fn new(credentials: Credentials) -> Self {
        BankClient::with_base_url(credentials, API_ENDPOINT, true)
    }

    fn with_base_url(credentials: Credentials, base_url: &str, https_only: bool) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(REQUEST_TIMEOUT))
            .https_only(https_only)
            // Una redirección podría llevarse el token a otro servidor.
            .max_redirects(0)
            .max_redirects_will_error(false)
            // El motivo del rechazo viene en el cuerpo y hay que leerlo.
            .http_status_as_error(false)
            .build()
            .new_agent();
        BankClient {
            agent,
            base_url: base_url.to_string(),
            credentials,
        }
    }

    /// Datos de la aplicación registrada. Sirve además para comprobar que la
    /// clave es la suya.
    pub fn application(&self) -> BankSyncResult<Application> {
        self.get("/application", &[])
    }

    /// Bancos del país que admiten leer cuentas personales.
    pub fn banks(&self, country: &str) -> BankSyncResult<Vec<BankOption>> {
        let list: BankList = self.get(
            "/aspsps",
            &[
                ("country", country),
                ("psu_type", "personal"),
                ("service", "AIS"),
            ],
        )?;
        Ok(list.aspsps)
    }

    /// Pide la dirección en la que el usuario autoriza el acceso en su banco.
    pub fn start_authorization(&self, request: &AuthorizationRequest) -> BankSyncResult<String> {
        let body = serde_json::json!({
            "access": {
                "valid_until": request.valid_until.to_rfc3339_opts(SecondsFormat::Secs, false),
                // Lo mínimo: ni saldos ni, por supuesto, pagos.
                "balances": false,
                "transactions": true,
            },
            "aspsp": { "name": request.bank_name, "country": request.country },
            "state": request.state,
            "redirect_url": request.redirect_url,
            "psu_type": "personal",
            "language": "es",
        });
        let response: AuthorizationResponse = self.post("/auth", &body)?;
        // Esta dirección se abre en el navegador del usuario, que va a meter
        // ahí sus claves del banco.
        if !response.url.starts_with("https://") {
            return Err(BankSyncError::MalformedAnswer);
        }
        Ok(response.url)
    }

    /// Cambia el código de la vuelta del banco por la autorización.
    pub fn authorize_session(&self, code: &str) -> BankSyncResult<Session> {
        let response: SessionResponse =
            self.post("/sessions", &serde_json::json!({ "code": code }))?;
        Ok(Session {
            id: response.session_id,
            valid_until: response.access.valid_until,
            accounts: response.accounts,
        })
    }

    /// Retira el permiso, también en el banco si este lo admite.
    pub fn close_session(&self, session_id: &str) -> BankSyncResult<()> {
        if !is_uuid(session_id) {
            return Err(BankSyncError::MalformedAnswer);
        }
        let response = self
            .agent
            .delete(self.url(&format!("/sessions/{session_id}")))
            .header("Authorization", self.bearer()?)
            .call()
            .map_err(|_| BankSyncError::Unreachable)?;
        read::<serde_json::Value>(response).map(|_| ())
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }

    fn bearer(&self) -> BankSyncResult<String> {
        Ok(format!(
            "Bearer {}",
            self.credentials.token(Utc::now().timestamp())?
        ))
    }

    fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> BankSyncResult<T> {
        let mut request = self
            .agent
            .get(self.url(path))
            .header("Authorization", self.bearer()?);
        for (name, value) in query {
            request = request.query(*name, *value);
        }
        read(request.call().map_err(|_| BankSyncError::Unreachable)?)
    }

    fn post<T: DeserializeOwned>(&self, path: &str, body: &serde_json::Value) -> BankSyncResult<T> {
        let response = self
            .agent
            .post(self.url(path))
            .header("Authorization", self.bearer()?)
            .content_type("application/json")
            .send(body.to_string())
            .map_err(|_| BankSyncError::Unreachable)?;
        read(response)
    }
}

fn read<T: DeserializeOwned>(mut response: Response<Body>) -> BankSyncResult<T> {
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        // Un proxy puede contestar HTML: sin código de texto decide el estado.
        let error = response
            .body_mut()
            .read_json::<ErrorBody>()
            .ok()
            .and_then(|body| body.error);
        return Err(BankSyncError::from_api(status, error.as_deref()));
    }
    response
        .body_mut()
        .read_json()
        .map_err(|_| BankSyncError::MalformedAnswer)
}

impl MovementSource for BankClient {
    fn movements(
        &self,
        account_uid: &str,
        from: Option<NaiveDate>,
        strategy: FetchStrategy,
    ) -> BankSyncResult<Vec<Vec<RawTransaction>>> {
        if !is_uuid(account_uid) {
            return Err(BankSyncError::MalformedAnswer);
        }
        // No se mandan las cabeceras `Psu-*`, que declaran que el usuario está
        // delante y levantan el límite de consultas: exigen su IP pública, y
        // averiguarla sería otra llamada de red. Con una descarga al día sobra.
        let path = format!("/accounts/{account_uid}/transactions");
        let from = from.map(|date| date.to_string());
        let mut pages = Vec::new();
        let mut continuation: Option<String> = None;
        let mut visited = HashSet::new();

        loop {
            let mut query = vec![("strategy", strategy.as_str())];
            if let Some(from) = &from {
                query.push(("date_from", from));
            }
            if let Some(key) = &continuation {
                query.push(("continuation_key", key));
            }
            let page: TransactionsPage = self.get(&path, &query)?;
            pages.push(page.transactions);

            // Una página vacía no es el final; lo es la falta de clave.
            match page.continuation_key.filter(|key| !key.is_empty()) {
                None => return Ok(pages),
                Some(key) => {
                    if pages.len() >= MAX_PAGES || !visited.insert(key.clone()) {
                        return Err(BankSyncError::MalformedAnswer);
                    }
                    continuation = Some(key);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::auth::tests::{throwaway_key, APPLICATION_ID};
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread::JoinHandle;

    const UID: &str = "07cc67f4-45d6-494b-adac-09b5cbc7e2b5";

    /// Servidor de una sola conversación: contesta lo que se le da, en orden, y
    /// devuelve las peticiones que recibió.
    fn serve(answers: Vec<(u16, serde_json::Value)>) -> (BankClient, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for (status, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut chunk = [0_u8; 4096];
                loop {
                    let read = stream.read(&mut chunk).unwrap();
                    request.extend_from_slice(&chunk[..read]);
                    let text = String::from_utf8_lossy(&request).to_string();
                    let Some((head, sent)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length = head
                        .lines()
                        .find_map(|line| {
                            line.to_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if sent.len() >= length {
                        break;
                    }
                }
                requests.push(String::from_utf8_lossy(&request).to_string());
                let body = body.to_string();
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            requests
        });
        let credentials = Credentials::from_pem(APPLICATION_ID, &throwaway_key(false)).unwrap();
        (
            BankClient::with_base_url(credentials, &base_url, false),
            server,
        )
    }

    fn transaction(reference: &str) -> serde_json::Value {
        serde_json::json!({
            "entry_reference": reference,
            "transaction_amount": { "currency": "EUR", "amount": "1.23" },
            "credit_debit_indicator": "DBIT",
            "status": "BOOK",
            "booking_date": "2026-03-01"
        })
    }

    #[test]
    fn follows_every_page_even_after_an_empty_one() {
        let (client, server) = serve(vec![
            (
                200,
                serde_json::json!({ "transactions": [transaction("a")], "continuation_key": "k/1" }),
            ),
            (
                200,
                serde_json::json!({ "transactions": [], "continuation_key": "k2" }),
            ),
            (
                200,
                serde_json::json!({ "transactions": [transaction("b")], "continuation_key": null }),
            ),
        ]);
        let pages = client
            .movements(
                UID,
                NaiveDate::from_ymd_opt(2026, 1, 2),
                FetchStrategy::Longest,
            )
            .unwrap();
        assert_eq!(pages.iter().map(Vec::len).sum::<usize>(), 2);

        let requests = server.join().unwrap();
        assert!(requests[0].contains("strategy=longest&date_from=2026-01-02"));
        assert!(requests[1].contains("continuation_key=k%2F1"));
        assert!(requests[2].contains("date_from=2026-01-02"));
        for request in &requests {
            let request = request.to_lowercase();
            assert!(request.contains("authorization: bearer ey"));
            assert!(!request.contains("psu-"), "no se finge que el usuario está");
        }
    }

    #[test]
    fn a_failure_midway_does_not_return_half_a_download() {
        let (client, server) = serve(vec![
            (
                200,
                serde_json::json!({ "transactions": [transaction("a")], "continuation_key": "k" }),
            ),
            (
                429,
                serde_json::json!({ "message": "x", "code": 429, "error": "ASPSP_RATE_LIMIT_EXCEEDED" }),
            ),
        ]);
        assert!(matches!(
            client.movements(UID, None, FetchStrategy::Exact),
            Err(BankSyncError::RateLimited)
        ));
        server.join().unwrap();
    }

    #[test]
    fn a_repeated_continuation_key_is_not_followed_forever() {
        let page = || {
            (
                200,
                serde_json::json!({ "transactions": [], "continuation_key": "k" }),
            )
        };
        let (client, server) = serve(vec![page(), page()]);
        assert!(matches!(
            client.movements(UID, None, FetchStrategy::Exact),
            Err(BankSyncError::MalformedAnswer)
        ));
        server.join().unwrap();
    }

    #[test]
    fn a_401_tells_an_ended_session_from_bad_credentials() {
        for (error, expected) in [
            ("EXPIRED_SESSION", "bank_sync_session_ended"),
            ("UNAUTHORIZED_ACCESS", "bank_sync_credentials_rejected"),
        ] {
            let (client, server) = serve(vec![(
                401,
                serde_json::json!({ "message": "x", "code": 401, "error": error }),
            )]);
            assert_eq!(client.application().unwrap_err().code(), expected);
            server.join().unwrap();
        }
    }

    #[test]
    fn asks_only_for_movements_and_reads_the_session() {
        let (client, server) = serve(vec![
            (
                200,
                serde_json::json!({ "url": "https://auth.example/ais", "authorization_id": UID }),
            ),
            (
                200,
                serde_json::json!({
                    "session_id": UID,
                    "accounts": [{
                        "account_id": { "iban": "ES00 0000 0000 0000 0000 1234" },
                        "name": "TITULAR INVENTADO",
                        "product": "Cuenta Ejemplo",
                        "cash_account_type": "CACC",
                        "currency": "EUR",
                        "uid": UID,
                        "identification_hash": "hash-1",
                        "identification_hashes": ["hash-1"]
                    }],
                    "aspsp": { "name": "Banco Ejemplo", "country": "ES" },
                    "psu_type": "personal",
                    "access": { "valid_until": "2026-12-01T12:00:00.000000+00:00" }
                }),
            ),
        ]);
        let url = client
            .start_authorization(&AuthorizationRequest {
                bank_name: "Banco Ejemplo",
                country: "ES",
                valid_until: Utc::now(),
                state: "abc",
                redirect_url: "https://localhost/moneywatcher",
            })
            .unwrap();
        assert_eq!(url, "https://auth.example/ais");
        let session = client.authorize_session("codigo").unwrap();
        assert_eq!(session.accounts[0].label(), "Cuenta Ejemplo ·1234");

        let requests = server.join().unwrap();
        assert!(requests[0].contains(r#""balances":false"#));
        assert!(requests[0].contains(r#""transactions":true"#));
        assert!(!requests[0].contains("payment"));
    }

    #[test]
    fn never_opens_an_insecure_authorisation_page() {
        let (client, server) = serve(vec![(
            200,
            serde_json::json!({ "url": "http://auth.example/ais" }),
        )]);
        let request = AuthorizationRequest {
            bank_name: "Banco Ejemplo",
            country: "ES",
            valid_until: Utc::now(),
            state: "abc",
            redirect_url: "https://localhost/",
        };
        assert!(client.start_authorization(&request).is_err());
        server.join().unwrap();
    }
}
