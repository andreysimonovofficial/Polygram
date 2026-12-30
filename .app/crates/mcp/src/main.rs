//! MCP-сервер Polygram для клиентов, запускающих сервер через стандартные потоки.

mod ask_first;
mod bridge;
mod reading;
mod relay;
mod remote;
mod server;
mod service_action;
mod similar;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments
        .first()
        .is_some_and(|argument| argument == "--ask-first")
    {
        ask_first::run(&arguments[1..])
    } else if std::env::args().any(|argument| argument == "--remote-gateway") {
        remote::run().await
    } else if std::env::args().any(|argument| argument == "--relay") {
        relay::run(relay::Mode::Map).await
    } else if std::env::args().any(|argument| argument == "--account-relay") {
        relay::run(relay::Mode::Account).await
    } else {
        server::run().await
    }
}
