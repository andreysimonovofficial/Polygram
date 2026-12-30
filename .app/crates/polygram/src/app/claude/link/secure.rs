//! Ключ двух устройств и шифрование между ними.
//!
//! Ключ создаётся на самих устройствах обменом X25519. Сервис аккаунта доставляет сообщения,
//! но не читает их. Решение: `docs/DECISIONS/ADR-015-account-and-devices.md`.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN},
    agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, X25519},
    hkdf::{Salt, HKDF_SHA256},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};

type Bytes = [u8; 32];

pub(super) fn random_id() -> Result<String, String> {
    random::<16>().map(|bytes| hex(&bytes))
}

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

fn unhex(text: &str) -> Option<Bytes> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut bytes = [0; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

/// Общий ключ двух устройств.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Secret(Bytes);

/// Кто написал сообщение: ответ сервера нельзя выдать за просьбу к нему.
#[derive(Clone, Copy)]
pub(super) enum Side {
    Asking,
    Server,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct Envelope {
    pub(super) id: String,
    data: String,
}

impl Secret {
    /// Вид для Диспетчера учётных данных Windows.
    pub(super) fn stored(&self) -> String {
        hex(&self.0)
    }

    pub(super) fn from_stored(text: &str) -> Option<Self> {
        unhex(text).map(Self)
    }

    fn key(&self, side: Side) -> Bytes {
        derive(
            &self.0,
            match side {
                Side::Asking => b"asking",
                Side::Server => b"server",
            },
        )
    }

    pub(super) fn seal(&self, side: Side, id: &str, value: &JsonValue) -> Result<Envelope, String> {
        let nonce: [u8; NONCE_LEN] = random()?;
        let mut data = serde_json::to_vec(value).map_err(|error| error.to_string())?;
        cipher(&self.key(side))
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(id),
                &mut data,
            )
            .map_err(|_| "Сообщение не зашифровано".to_owned())?;
        Ok(Envelope {
            id: id.to_owned(),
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
        let plain = cipher(&self.key(side))
            .open_in_place(nonce, Aad::from(envelope.id.as_str()), &mut sealed)
            .ok()?;
        serde_json::from_slice(plain).ok()
    }
}

fn derive(secret: &[u8], label: &[u8]) -> Bytes {
    let mut key = [0; 32];
    let label = [label];
    let filled = Salt::new(HKDF_SHA256, b"polygram devices v2")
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

/// Половина обмена ключами: закрытая часть не покидает устройство.
struct Half {
    private: EphemeralPrivateKey,
    public: Bytes,
}

impl Half {
    fn new() -> Result<Self, String> {
        let failed = |_| "Windows не создала ключ связи".to_owned();
        let private =
            EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).map_err(failed)?;
        let public = private.compute_public_key().map_err(failed)?;
        let public = public
            .as_ref()
            .try_into()
            .map_err(|_| "Ключ связи неверной длины".to_owned())?;
        Ok(Self { private, public })
    }

    fn finish(self, asking: &Bytes, server: &Bytes, other: &Bytes) -> Result<Secret, String> {
        agree_ephemeral(
            self.private,
            &UnparsedPublicKey::new(&X25519, other),
            |shared| Secret(derive(shared, &[&asking[..], &server[..]].concat())),
        )
        .map_err(|_| "Другой компьютер прислал неверный ключ".to_owned())
    }
}

fn public_key(message: &JsonValue) -> Result<Bytes, String> {
    message["key"]
        .as_str()
        .and_then(unhex)
        .ok_or_else(|| "Обновите Polygram на обоих компьютерах.".to_owned())
}

/// Просит у сервера общий ключ. `send` доставляет сообщение и возвращает ответ.
pub(super) fn ask_key(
    send: impl FnOnce(&JsonValue) -> Result<JsonValue, String>,
) -> Result<Secret, String> {
    let half = Half::new()?;
    let mine = half.public;
    let server = public_key(&send(&json!({ "step": "hello", "key": hex(&mine) }))?)?;
    half.finish(&mine, &server, &server)
}

/// Сторона сервера: общий ключ и ответ для устройства.
pub(super) fn give_key(message: &JsonValue) -> Result<(Secret, JsonValue), String> {
    let asking = public_key(message)?;
    let half = Half::new()?;
    let mine = half.public;
    Ok((
        half.finish(&asking, &mine, &asking)?,
        json!({ "key": hex(&mine) }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_get_one_key_that_the_service_cannot_read() {
        let (mut server, mut seen) = (None, String::new());
        let asking = ask_key(|message| {
            let (secret, reply) = give_key(message)?;
            server = Some(secret);
            seen = format!("{message}{reply}");
            Ok(reply)
        })
        .unwrap();
        assert_eq!(Some(&asking), server.as_ref());
        assert!(!seen.contains(&asking.stored()));
        assert_eq!(Secret::from_stored(&asking.stored()), Some(asking));
        // Ключ из нулей дал бы всем известный секрет.
        assert!(give_key(&json!({ "key": hex(&[0; 32]) })).is_err());
        assert!(give_key(&json!({ "key": "мусор" })).is_err() && give_key(&json!({})).is_err());
    }

    #[test]
    fn a_changed_or_foreign_message_is_dropped() {
        let secret = Secret([7; 32]);
        let sent = secret
            .seal(Side::Asking, "1", &json!({ "op": "info" }))
            .unwrap();
        assert_eq!(
            secret.open(Side::Asking, &sent),
            Some(json!({ "op": "info" }))
        );
        assert!(
            secret.open(Side::Server, &sent).is_none(),
            "свой же ответ не принимается"
        );
        assert!(Secret([8; 32]).open(Side::Asking, &sent).is_none());
        assert!(secret
            .open(
                Side::Asking,
                &Envelope {
                    id: "2".to_owned(),
                    ..sent.clone()
                }
            )
            .is_none());
        assert!(secret
            .open(
                Side::Asking,
                &Envelope {
                    data: "AAAA".to_owned(),
                    ..sent
                }
            )
            .is_none());
    }
}
