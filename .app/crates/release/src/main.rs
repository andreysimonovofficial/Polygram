//! Ключ выпуска и подписанное описание версии. В установщик не входит.
//!
//! `keygen <закрытый ключ> <открытый ключ>` — создать пару один раз.
//! `sign <закрытый ключ> <открытый ключ> <установщик> <версия> <ссылка> <описание>`.

use std::error::Error;
use std::path::Path;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use sha2::{Digest, Sha256};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["keygen", private, public] => keygen(Path::new(private), Path::new(public)),
        ["sign", private, public, installer, version, url, output] => {
            sign(private, public, installer, version, url, output)
        }
        _ => Err("использование: keygen <закрытый> <открытый> | sign <закрытый> <открытый> <установщик> <версия> <ссылка> <описание>".into()),
    }
}

fn keygen(private: &Path, public: &Path) -> Result<(), Box<dyn Error>> {
    // Новый ключ лишил бы обновлений все уже установленные версии.
    if private.exists() || public.exists() {
        return Err("ключ выпуска уже существует, заменять его нельзя".into());
    }
    let document =
        Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).map_err(|_| "ключ не создан")?;
    let pair = Ed25519KeyPair::from_pkcs8(document.as_ref()).map_err(|_| "ключ не читается")?;
    std::fs::write(private, document.as_ref())?;
    std::fs::write(public, STANDARD.encode(pair.public_key()) + "\n")?;
    Ok(())
}

fn sign(
    private: &str,
    public: &str,
    installer: &str,
    version: &str,
    url: &str,
    output: &str,
) -> Result<(), Box<dyn Error>> {
    let pair = Ed25519KeyPair::from_pkcs8(&std::fs::read(private)?)
        .map_err(|_| "ключ выпуска не читается")?;
    if STANDARD.encode(pair.public_key()) != std::fs::read_to_string(public)?.trim() {
        return Err("закрытый ключ не подходит к ключу, вшитому в приложение".into());
    }
    let data = std::fs::read(installer)?;
    let sha256: String = Sha256::digest(&data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let payload = serde_json::json!({
        "version": version, "url": url, "size": data.len(), "sha256": sha256,
    })
    .to_string();
    let signature = STANDARD.encode(pair.sign(payload.as_bytes()));
    let envelope = serde_json::json!({"payload": payload, "signature": signature});
    std::fs::write(output, serde_json::to_vec_pretty(&envelope)?)?;
    println!("{version} {} байт sha256 {sha256}", data.len());
    Ok(())
}
