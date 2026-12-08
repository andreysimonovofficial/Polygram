//! Отдельный удалённый MCP-шлюз с Bearer-авторизацией и строгой проверкой HTTP.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::get;
use rmcp::transport::StreamableHttpServerConfig;
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, tower::StreamableHttpService,
};
use subtle::ConstantTimeEq;

use crate::server::PolygramMcp;

/// Запускает удалённый транспорт только по явной команде и с отдельным токеном.
pub async fn run() -> anyhow::Result<()> {
    let token = std::env::var("POLYGRAM_REMOTE_TOKEN")
        .map_err(|_| anyhow::anyhow!("POLYGRAM_REMOTE_TOKEN is required"))?;
    if token.len() < 32 || token.trim().is_empty() {
        return Err(anyhow::anyhow!(
            "POLYGRAM_REMOTE_TOKEN must contain at least 32 characters"
        ));
    }
    let bind = std::env::var("POLYGRAM_REMOTE_BIND")
        .unwrap_or_else(|_| "127.0.0.1:47655".to_owned())
        .parse::<SocketAddr>()?;
    if !bind.ip().is_loopback() {
        return Err(anyhow::anyhow!(
            "Direct public binding is disabled; use a loopback address behind an HTTPS tunnel"
        ));
    }
    let public_host = std::env::var("POLYGRAM_REMOTE_PUBLIC_HOST").ok();
    let mut config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(1024 * 1024)
        .enforce_origin_validation();
    if let Some(host) = &public_host {
        config = config.with_allowed_hosts([
            host.clone(),
            bind.to_string(),
            format!("localhost:{}", bind.port()),
        ]);
    }
    let service = StreamableHttpService::new(
        || Ok(PolygramMcp::new()),
        LocalSessionManager::default().into(),
        config,
    );
    let protected = Router::new()
        .route_service("/mcp", service)
        .layer(middleware::from_fn_with_state(Arc::new(token), authorize));
    let app = Router::new()
        .route("/health", get(|| async { "OK" }))
        .merge(protected);
    let listener = tokio::net::TcpListener::bind(bind).await?;
    eprintln!("Polygram remote MCP gateway: http://{bind}/mcp");
    if public_host.is_none() {
        eprintln!("Only loopback hosts are accepted; no public tunnel is started.");
    }
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

async fn authorize(
    axum::extract::State(expected): axum::extract::State<Arc<String>>,
    headers: HeaderMap,
    request: Request<axum::body::Body>,
    next: Next,
) -> Result<Response, StatusCode> {
    let candidate = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    if candidate.is_some_and(|candidate| token_matches(&expected, candidate)) {
        Ok(next.run(request).await)
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

fn token_matches(expected: &str, candidate: &str) -> bool {
    expected.as_bytes().ct_eq(candidate.as_bytes()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_comparison_requires_an_exact_secret() {
        assert!(token_matches("a-long-secret", "a-long-secret"));
        assert!(!token_matches("a-long-secret", "wrong"));
        assert!(!token_matches("a-long-secret", "a-long-secret-extra"));
    }
}
