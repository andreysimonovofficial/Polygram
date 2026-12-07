//! MCP-сервер Polygram для клиентов, запускающих сервер через стандартные потоки.

mod bridge;
mod server;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    server::run().await
}
