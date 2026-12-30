//! Описание выпуска: проверка подписи и сравнение номеров версий.

use base64::Engine as _;
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::Deserialize;

const PUBLIC_KEY: &str = include_str!("../../../../../installer/update-public-key.txt");

/// Подписанный конверт: подпись относится к точному тексту `payload`.
#[derive(Deserialize)]
struct Envelope {
    payload: String,
    signature: String,
}

/// Выпуск, который можно установить.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Release {
    /// Номер вида `0.1.5`.
    pub version: String,
    /// Прямая ссылка на установщик.
    pub url: String,
    /// Размер установщика в байтах.
    pub size: u64,
    /// Контрольная сумма установщика.
    pub sha256: String,
}

/// Открытый ключ выпуска, вшитый в приложение.
pub fn public_key() -> Result<Vec<u8>, String> {
    base64::engine::general_purpose::STANDARD
        .decode(PUBLIC_KEY.trim())
        .map_err(|error| format!("ключ выпуска повреждён: {error}"))
}

/// Возвращает выпуск, только если он подписан ключом выпуска.
pub fn verify(data: &[u8], key: &[u8]) -> Result<Release, String> {
    let envelope: Envelope =
        serde_json::from_slice(data).map_err(|error| format!("описание выпуска: {error}"))?;
    let signature = base64::engine::general_purpose::STANDARD
        .decode(envelope.signature.trim())
        .map_err(|error| format!("подпись выпуска: {error}"))?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(envelope.payload.as_bytes(), &signature)
        .map_err(|_| "подпись выпуска не прошла проверку".to_owned())?;
    let release: Release = serde_json::from_str(&envelope.payload)
        .map_err(|error| format!("описание выпуска: {error}"))?;
    if parse_version(&release.version).is_none() {
        return Err(format!("непонятный номер версии «{}»", release.version));
    }
    if !release.url.starts_with("https://") && !release.url.starts_with("http://127.0.0.1:") {
        return Err("установщик должен скачиваться по https".to_owned());
    }
    Ok(release)
}

/// Разбирает только номера вида `1.2.3`.
pub fn parse_version(text: &str) -> Option<[u64; 3]> {
    let mut parts = text.split('.').map(|part| {
        (!part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| part.parse::<u64>().ok())
            .flatten()
    });
    let version = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(version)
}

/// `candidate` новее `current`. Непонятные номера новыми не считаются.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!(
        (parse_version(candidate), parse_version(current)),
        (Some(candidate), Some(current)) if candidate > current
    )
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    pub(crate) fn signed(release: &serde_json::Value) -> (Vec<u8>, Vec<u8>) {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let payload = release.to_string();
        let signature =
            base64::engine::general_purpose::STANDARD.encode(pair.sign(payload.as_bytes()));
        let data = serde_json::json!({"payload": payload, "signature": signature});
        (
            data.to_string().into_bytes(),
            pair.public_key().as_ref().to_vec(),
        )
    }

    fn release() -> serde_json::Value {
        serde_json::json!({"version": "0.1.6", "url": "https://example.com/a.exe", "size": 3, "sha256": "ab"})
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.5", "0.1.5"));
        assert!(!is_newer("0.1.4", "0.1.5"));
        for bad in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "0.1.5-alpha",
            "v0.1.5",
            "1..2",
            "../1.2.3",
        ] {
            assert!(parse_version(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn signed_release_is_accepted_and_tampered_is_rejected() {
        let (data, key) = signed(&release());
        assert_eq!(verify(&data, &key).unwrap().version, "0.1.6");
        let tampered = String::from_utf8(data.clone())
            .unwrap()
            .replace("0.1.6", "9.9.9");
        assert!(verify(tampered.as_bytes(), &key).is_err());
        assert!(verify(&data, &public_key().unwrap()).is_err(), "чужой ключ");
        assert!(verify(b"<html>404</html>", &key).is_err());
    }

    #[test]
    fn insecure_link_is_rejected_even_when_signed() {
        let mut value = release();
        value["url"] = "http://example.com/a.exe".into();
        let (data, key) = signed(&value);
        assert!(verify(&data, &key).is_err());
    }

    #[test]
    fn embedded_key_has_ed25519_length() {
        assert_eq!(public_key().unwrap().len(), 32);
    }
}
