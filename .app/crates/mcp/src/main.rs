//! MCP-сервер Polygram для клиентов, запускающих сервер через стандартные потоки.

mod bridge;
mod relay;
mod remote;
mod server;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().any(|argument| argument == "--remote-gateway") {
        remote::run().await
    } else if std::env::args().any(|argument| argument == "--relay") {
        relay::run(relay::Mode::Map).await
    } else if std::env::args().any(|argument| argument == "--claude-relay") {
        relay::run(relay::Mode::ClaudeCode).await
    } else if std::env::args().any(|argument| argument == "--account-relay") {
        relay::run(relay::Mode::Account).await
    } else {
        server::run().await
    }
}
