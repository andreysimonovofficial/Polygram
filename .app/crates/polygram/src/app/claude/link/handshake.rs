//! Общий секрет ноутбука и сервера без кода: ключи создаются на самих компьютерах.
//!
//! Сообщения идут через сервис аккаунта, поэтому он мог бы подставить свои ключи. Ноутбук
//! сначала присылает отпечаток своего ключа и раскрывает ключ только после ответа сервера:
//! подобрать ключи под одинаковое число сверки заранее нельзя. Решение: ADR-015.

use ring::{
    agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, X25519},
    digest::{digest, SHA256},
    hkdf::{Salt, HKDF_SHA256},
    rand::SystemRandom,
};
use serde_json::{json, Value as JsonValue};

use super::secure::{hex, unhex, Bytes, Envelope, Kind, Secret, Side};

/// Секрет связи и число, которое человек сравнивает на двух экранах.
pub(super) struct Linked {
    pub(super) secret: Secret,
    pub(super) number: String,
}

struct Keys {
    private: EphemeralPrivateKey,
    public: Bytes,
}

impl Keys {
    fn new() -> Result<Self, String> {
        let failed = |_| "Windows не создала ключ связи".to_owned();
        let private = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).map_err(failed)?;
        let public = private.compute_public_key().map_err(failed)?;
        let public = public.as_ref().try_into().map_err(|_| "Ключ связи неверной длины".to_owned())?;
        Ok(Self { private, public })
    }

    fn agree(self, laptop: &Bytes, server: &Bytes, other: &Bytes) -> Result<Linked, String> {
        agree_ephemeral(self.private, &UnparsedPublicKey::new(&X25519, other), |shared| {
            let key = Salt::new(HKDF_SHA256, b"polygram device link v1").extract(shared);
            let derive = |label: &[u8]| {
                let mut bytes: Bytes = [0; 32];
                let info = [label, laptop, server];
                let filled = key.expand(&info, HKDF_SHA256).and_then(|output| output.fill(&mut bytes));
                filled.map(|()| bytes).map_err(|_| "Ключ связи не получен".to_owned())
            };
            let check = derive(b"number")?;
            let number = u64::from_be_bytes(check[..8].try_into().unwrap_or_default()) % 1_000_000;
            Ok(Linked {
                secret: Secret::linked(derive(b"code")?, derive(b"device")?),
                number: format!("{:03} {:03}", number / 1000, number % 1000),
            })
        })
        .map_err(|_| "Другой компьютер прислал неверный ключ".to_owned())?
    }
}

fn fingerprint(public: &Bytes) -> String {
    hex(digest(&SHA256, public).as_ref())
}

fn key(message: &JsonValue) -> Result<Bytes, String> {
    message["key"].as_str().and_then(unhex).ok_or_else(|| "Другой компьютер ответил непонятно. Обновите на нём Polygram.".to_owned())
}

/// Согласие человека, зашифрованное новым секретом: сервис аккаунта не может его придумать.
pub(super) fn confirm(secret: &Secret, allowed: &JsonValue) -> Result<JsonValue, String> {
    let sealed = secret.seal(Kind::Work, Side::Laptop, "confirm", allowed)?;
    Ok(json!({ "step": "confirm", "sealed": sealed }))
}

/// Читает согласие на сервере. Чужое или изменённое отбрасывается.
pub(super) fn confirmed(secret: &Secret, message: &JsonValue) -> Option<JsonValue> {
    let sealed: Envelope = serde_json::from_value(message["sealed"].clone()).ok()?;
    (sealed.id == "confirm" && sealed.kind == Kind::Work).then(|| secret.open(Side::Laptop, &sealed))?
}

/// Сторона ноутбука до согласия человека. `send` доставляет сообщение серверу и возвращает его ответ.
pub(super) fn link(mut send: impl FnMut(&JsonValue) -> Result<JsonValue, String>) -> Result<Linked, String> {
    let keys = Keys::new()?;
    let laptop = keys.public;
    let server = key(&send(&json!({ "step": "hello", "fingerprint": fingerprint(&laptop) }))?)?;
    let linked = keys.agree(&laptop, &server, &server)?;
    send(&json!({ "step": "key", "key": hex(&laptop) }))?;
    Ok(linked)
}

/// Начатая связь на сервере: ключ раскрывает только то устройство, которое её начало.
pub(super) struct Waiting {
    keys: Keys,
    device: String,
    fingerprint: String,
}

impl Waiting {
    pub(super) fn start(device: &str, message: &JsonValue) -> Result<(Self, JsonValue), String> {
        let keys = Keys::new()?;
        let reply = json!({ "key": hex(&keys.public) });
        let fingerprint = message["fingerprint"].as_str().unwrap_or_default().to_owned();
        Ok((Self { keys, device: device.to_owned(), fingerprint }, reply))
    }

    pub(super) fn finish(self, device: &str, message: &JsonValue) -> Result<Linked, String> {
        let laptop = key(message)?;
        if self.device != device || self.fingerprint != fingerprint(&laptop) {
            return Err("Ключ ноутбука не совпал с присланным отпечатком. Связь не создана.".to_owned());
        }
        let server = self.keys.public;
        self.keys.agree(&laptop, &server, &laptop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_get_the_same_secret_and_number() {
        let (mut waiting, mut server) = (None, None);
        let mut seen = String::new();
        let laptop = link(|message| {
            seen.push_str(&message.to_string());
            if message["step"] == "hello" {
                let (started, reply) = Waiting::start("n", message)?;
                waiting = Some(started);
                seen.push_str(&reply.to_string());
                return Ok(reply);
            }
            server = Some(waiting.take().unwrap().finish("n", message)?);
            Ok(json!({}))
        })
        .unwrap();
        let server = server.unwrap();
        assert!(laptop.secret == server.secret);
        assert_eq!(laptop.number, server.number);
        assert_eq!(laptop.number.len(), 7);
        // Из переписки секрет не прочитать.
        for part in laptop.secret.stored().split('.') {
            assert!(!seen.contains(part));
        }
    }

    #[test]
    fn a_swapped_key_changes_the_number_or_breaks_the_link() {
        // Посредник ведёт две отдельные связи со своими ключами.
        let mut server = None;
        let laptop = link(|message| {
            if message["step"] != "hello" {
                return Ok(json!({}));
            }
            let (_, reply) = Waiting::start("n", message)?;
            let mut real = None;
            let middle = link(|message| {
                if message["step"] == "hello" {
                    let (started, reply) = Waiting::start("n", message)?;
                    real = Some(started);
                    return Ok(reply);
                }
                server = Some(real.take().unwrap().finish("n", message)?);
                Ok(json!({}))
            });
            assert!(middle.is_ok());
            Ok(reply)
        })
        .unwrap();
        let server = server.unwrap();
        assert!(laptop.secret != server.secret);
        // Совпадение возможно один раз из миллиона.
        assert_ne!(laptop.number, server.number);
    }

    #[test]
    fn the_key_must_match_the_fingerprint_and_the_device() {
        let public = Keys::new().unwrap().public;
        let hello = json!({ "fingerprint": fingerprint(&public) });
        let start = || Waiting::start("мой", &hello).unwrap().0;
        assert!(start().finish("мой", &json!({ "key": hex(&public) })).is_ok());
        assert!(start().finish("чужой", &json!({ "key": hex(&public) })).is_err());
        assert!(start().finish("мой", &json!({ "key": hex(&Keys::new().unwrap().public) })).is_err());
        assert!(start().finish("мой", &json!({ "key": "мусор" })).is_err());
        // Ключ из нулей дал бы всем известный секрет.
        let zero = [0; 32];
        let hello = json!({ "fingerprint": fingerprint(&zero) });
        assert!(Waiting::start("мой", &hello).unwrap().0.finish("мой", &json!({ "key": hex(&zero) })).is_err());
    }
}
