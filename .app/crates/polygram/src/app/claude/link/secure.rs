//! Секрет ноутбука и сервера и шифрование между ними.
//!
//! Ретранслятор узнаёт только адрес, выведенный из кода в одну сторону. Прочитать, подделать
//! или переадресовать сообщение он не может.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN},
    hkdf::{Salt, HKDF_SHA256},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

const PREFIX: &str = "pgc_";

pub(super) type Bytes = [u8; 32];

pub(super) fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "Windows не выдала случайное число для ключа".to_owned())?;
    Ok(bytes)
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn unhex(text: &str) -> Option<Bytes> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut bytes = [0; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

/// Код с сервера и ключ закреплённого ноутбука. Без второго один код бесполезен.
#[derive(Clone, PartialEq)]
pub(super) struct Secret {
    code: Bytes,
    pub(super) device: Option<Bytes>,
}

impl Secret {
    pub(super) fn new() -> Result<Self, String> {
        Ok(Self { code: random()?, device: None })
    }

    /// Секрет, полученный двумя компьютерами без кода.
    pub(super) fn linked(code: Bytes, device: Bytes) -> Self {
        Self { code, device: Some(device) }
    }

    pub(super) fn with_device(&self, device: Bytes) -> Self {
        Self { code: self.code, device: Some(device) }
    }

    /// Код, который пользователь переносит на ноутбук.
    pub(super) fn code_text(&self) -> String {
        format!("{PREFIX}{}", hex(&self.code))
    }

    pub(super) fn from_code(text: &str) -> Option<Self> {
        Some(Self { code: unhex(text.trim().strip_prefix(PREFIX)?)?, device: None })
    }

    /// Вид для Диспетчера учётных данных Windows.
    pub(super) fn stored(&self) -> String {
        let device = self.device.map(|device| hex(&device)).unwrap_or_default();
        format!("{}.{device}", hex(&self.code))
    }

    pub(super) fn from_stored(text: &str) -> Option<Self> {
        let (code, device) = text.split_once('.')?;
        let device = if device.is_empty() { None } else { Some(unhex(device)?) };
        Some(Self { code: unhex(code)?, device })
    }

    /// Адрес на ретрансляторе. Обратно из него код не получить.
    pub(super) fn route(&self) -> String {
        format!("pg_{}", hex(&derive(&self.code, "route")))
    }

    fn key(&self, kind: Kind, side: Side) -> Option<Bytes> {
        let mut secret = self.code.to_vec();
        if kind == Kind::Work {
            secret.extend(self.device?);
        }
        Some(derive(&secret, &format!("{kind:?} {side:?}")))
    }

    pub(super) fn seal(&self, kind: Kind, side: Side, id: &str, value: &JsonValue) -> Result<Envelope, String> {
        let failed = || "Сообщение не зашифровано".to_owned();
        let nonce: [u8; NONCE_LEN] = random()?;
        let mut data = serde_json::to_vec(value).map_err(|error| error.to_string())?;
        cipher(&self.key(kind, side).ok_or_else(failed)?)
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(id), &mut data)
            .map_err(|_| failed())?;
        Ok(Envelope {
            id: id.to_owned(),
            kind,
            data: STANDARD.encode([&nonce[..], &data].concat()),
        })
    }

    /// `None` — чужой ключ, изменённое или подставленное сообщение.
    pub(super) fn open(&self, side: Side, envelope: &Envelope) -> Option<JsonValue> {
        let mut data = STANDARD.decode(&envelope.data).ok()?;
        if data.len() < NONCE_LEN {
            return None;
        }
        let mut sealed = data.split_off(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(&data).ok()?;
        let plain = cipher(&self.key(envelope.kind, side)?)
            .open_in_place(nonce, Aad::from(envelope.id.as_str()), &mut sealed)
            .ok()?;
        serde_json::from_slice(plain).ok()
    }
}

fn derive(secret: &[u8], label: &str) -> Bytes {
    let mut key = [0; 32];
    let label = [label.as_bytes()];
    let filled = Salt::new(HKDF_SHA256, b"polygram claude code link v1")
        .extract(secret)
        .expand(&label, HKDF_SHA256)
        .and_then(|output| output.fill(&mut key));
    // 32 байта всегда меньше предела HKDF; нулевой ключ использовать нельзя.
    assert!(filled.is_ok(), "HKDF output length");
    key
}

fn cipher(key: &Bytes) -> LessSafeKey {
    LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).expect("key is 32 bytes"))
}

/// Закрепление ноутбука или обычная работа: у каждого вида свои ключи.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(super) enum Kind {
    Pair,
    Work,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Side {
    Laptop,
    Server,
}

/// То, что видит ретранслятор.
#[derive(Deserialize, Serialize)]
pub(super) struct Envelope {
    pub(super) id: String,
    pub(super) kind: Kind,
    pub(super) data: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_same_secret_reads_the_message_and_changes_are_noticed() {
        let mut secret = Secret::new().unwrap();
        let value = json!({"prompt": "Секретный план"});
        assert!(secret.seal(Kind::Work, Side::Laptop, "1", &value).is_err());
        secret.device = Some(random().unwrap());
        let mut sent = secret.seal(Kind::Work, Side::Laptop, "1", &value).unwrap();
        assert!(!serde_json::to_string(&sent).unwrap().contains("Секретный"));
        assert_eq!(secret.open(Side::Laptop, &sent), Some(value));
        // Ответ нельзя выдать за запрос, а запрос — за другой запрос.
        assert!(secret.open(Side::Server, &sent).is_none());
        sent.id = "2".to_owned();
        assert!(secret.open(Side::Laptop, &sent).is_none());
        sent.id = "1".to_owned();
        let stolen = Secret { device: Some(random().unwrap()), ..secret.clone() };
        assert!(stolen.open(Side::Laptop, &sent).is_none());
        sent.data.replace_range(20..21, if &sent.data[20..21] == "A" { "B" } else { "A" });
        assert!(secret.open(Side::Laptop, &sent).is_none());
    }

    #[test]
    fn secret_survives_storage_and_the_address_does_not_reveal_it() {
        let mut secret = Secret::new().unwrap();
        assert!(Secret::from_code(&format!(" {} ", secret.code_text())).unwrap() == secret);
        secret.device = Some(random().unwrap());
        assert!(Secret::from_stored(&secret.stored()).unwrap() == secret);
        assert_eq!(secret.route().len(), 67);
        assert!(!secret.route().contains(&hex(&secret.code)));
        assert!(Secret::from_code("pgc_я").is_none());
    }
}
