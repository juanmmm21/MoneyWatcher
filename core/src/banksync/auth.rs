//! Identidad de la aplicación ante Enable Banking y vuelta del banco.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use percent_encoding::percent_decode_str;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::PrivateKeyDer;

use super::{BankSyncError, BankSyncResult};

/// Vida de cada token. La API admite hasta 24 horas, pero se firma uno por
/// petición y no hay motivo para que valga más que la propia petición.
const TOKEN_LIFETIME_SECONDS: i64 = 600;

/// Clave de la aplicación. No implementa `Debug` a propósito: así no puede
/// acabar en un registro por descuido.
pub struct Credentials {
    application_id: String,
    key: RsaKeyPair,
}

impl Credentials {
    pub fn from_pem(application_id: &str, pem: &[u8]) -> BankSyncResult<Self> {
        let application_id = application_id.trim().to_lowercase();
        if !is_uuid(&application_id) {
            return Err(BankSyncError::InvalidApplicationId);
        }

        // El navegador genera la clave en PKCS#8 y openssl puede darla en
        // PKCS#1: las dos son claves válidas para el mismo registro.
        let der = PrivateKeyDer::from_pem_slice(pem).map_err(|_| BankSyncError::InvalidKey)?;
        let key = match &der {
            PrivateKeyDer::Pkcs8(der) => RsaKeyPair::from_pkcs8(der.secret_pkcs8_der()),
            PrivateKeyDer::Pkcs1(der) => RsaKeyPair::from_der(der.secret_pkcs1_der()),
            _ => return Err(BankSyncError::InvalidKey),
        }
        .map_err(|_| BankSyncError::InvalidKey)?;

        Ok(Credentials {
            application_id,
            key,
        })
    }

    pub fn application_id(&self) -> &str {
        &self.application_id
    }

    /// Token RS256 con el que se presenta la aplicación.
    pub(super) fn token(&self, now: i64) -> BankSyncResult<String> {
        let header = serde_json::json!({
            "typ": "JWT", "alg": "RS256", "kid": self.application_id,
        });
        let claims = serde_json::json!({
            "iss": "enablebanking.com",
            "aud": "api.enablebanking.com",
            "iat": now,
            "exp": now + TOKEN_LIFETIME_SECONDS,
        });
        let payload = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(claims.to_string())
        );

        let mut signature = vec![0; self.key.public().modulus_len()];
        self.key
            .sign(
                &RSA_PKCS1_SHA256,
                &SystemRandom::new(),
                payload.as_bytes(),
                &mut signature,
            )
            .map_err(|_| BankSyncError::InvalidKey)?;

        Ok(format!("{payload}.{}", URL_SAFE_NO_PAD.encode(signature)))
    }
}

/// Forma de UUID. También protege las rutas de la API, donde estos
/// identificadores se incrustan sin codificar.
pub(super) fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.char_indices().all(|(index, ch)| match index {
            8 | 13 | 18 | 23 => ch == '-',
            _ => ch.is_ascii_hexdigit(),
        })
}

/// Valor impredecible que ata la vuelta del banco a la autorización que se
/// empezó aquí.
pub fn random_state() -> BankSyncResult<String> {
    let mut bytes = [0_u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| BankSyncError::InvalidKey)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Saca el código de la dirección a la que el banco devuelve al usuario.
///
/// Se exige el `state`: sin él, pegar una dirección ajena enlazaría la app con
/// las cuentas de otra persona.
pub fn parse_callback(address: &str, expected_state: &str) -> BankSyncResult<String> {
    let query = address
        .trim()
        .split_once('?')
        .map(|(_, query)| query.split('#').next().unwrap_or_default())
        .ok_or(BankSyncError::InvalidCallback)?;

    let mut code = None;
    let mut state = None;
    let mut denied = false;

    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = percent_decode_str(value)
            .decode_utf8()
            .map_err(|_| BankSyncError::InvalidCallback)?
            .into_owned();
        match name {
            "code" if !value.is_empty() => code = Some(value),
            "state" => state = Some(value),
            "error" => denied = true,
            _ => {}
        }
    }

    match state {
        None => return Err(BankSyncError::InvalidCallback),
        Some(state) if state != expected_state => return Err(BankSyncError::StateMismatch),
        Some(_) => {}
    }
    if denied {
        return Err(BankSyncError::AuthorizationDenied);
    }
    code.ok_or(BankSyncError::InvalidCallback)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use ring::signature::{UnparsedPublicKey, RSA_PKCS1_2048_8192_SHA256};
    use std::process::Command;

    pub const APPLICATION_ID: &str = "00000000-0000-4000-8000-000000000001";

    /// Clave de usar y tirar. Se genera en cada ejecución para que en el
    /// repositorio no haya ninguna clave privada, ni siquiera de mentira.
    pub fn throwaway_key(traditional: bool) -> Vec<u8> {
        let mut command = Command::new("openssl");
        command.arg("genrsa");
        if traditional {
            command.arg("-traditional");
        }
        let output = command.arg("2048").output().expect("openssl disponible");
        assert!(output.status.success(), "openssl no pudo generar la clave");
        output.stdout
    }

    #[test]
    fn signs_a_token_the_public_key_verifies() {
        let credentials = Credentials::from_pem(APPLICATION_ID, &throwaway_key(false)).unwrap();
        let token = credentials.token(1_700_000_000).unwrap();
        let parts: Vec<&str> = token.split('.').collect();
        assert_eq!(parts.len(), 3);

        let decode = |part: &str| -> serde_json::Value {
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).unwrap()).unwrap()
        };
        assert_eq!(decode(parts[0])["kid"], APPLICATION_ID);
        assert_eq!(decode(parts[0])["alg"], "RS256");
        assert_eq!(decode(parts[1])["aud"], "api.enablebanking.com");
        assert_eq!(decode(parts[1])["exp"], 1_700_000_600);

        UnparsedPublicKey::new(
            &RSA_PKCS1_2048_8192_SHA256,
            credentials.key.public().as_ref(),
        )
        .verify(
            format!("{}.{}", parts[0], parts[1]).as_bytes(),
            &URL_SAFE_NO_PAD.decode(parts[2]).unwrap(),
        )
        .expect("la firma corresponde a la clave");
    }

    #[test]
    fn accepts_the_traditional_key_format_too() {
        assert!(Credentials::from_pem(APPLICATION_ID, &throwaway_key(true)).is_ok());
    }

    #[test]
    fn rejects_what_is_not_a_key_or_an_application() {
        assert!(matches!(
            Credentials::from_pem(APPLICATION_ID, b"esto no es una clave"),
            Err(BankSyncError::InvalidKey)
        ));
        assert!(matches!(
            Credentials::from_pem("mi-app", b""),
            Err(BankSyncError::InvalidApplicationId)
        ));
    }

    #[test]
    fn reads_the_code_only_from_the_expected_authorisation() {
        let address = "https://localhost/moneywatcher?state=abc&code=a%2Bb#fin";
        assert_eq!(parse_callback(address, "abc").unwrap(), "a+b");
        assert!(matches!(
            parse_callback(address, "otro"),
            Err(BankSyncError::StateMismatch)
        ));
        assert!(matches!(
            parse_callback("https://localhost/?code=1", "abc"),
            Err(BankSyncError::InvalidCallback)
        ));
        assert!(matches!(
            parse_callback("hola", "abc"),
            Err(BankSyncError::InvalidCallback)
        ));
        assert!(matches!(
            parse_callback("https://localhost/?error=access_denied&state=abc", "abc"),
            Err(BankSyncError::AuthorizationDenied)
        ));
    }

    #[test]
    fn states_do_not_repeat() {
        let first = random_state().unwrap();
        assert_eq!(first.len(), 32);
        assert_ne!(first, random_state().unwrap());
    }
}
