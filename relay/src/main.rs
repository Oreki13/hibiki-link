use anyhow::{Context, Result};
use tokio::net::TcpListener;

/// Only TLS in front of the relay may be public, so the default stays on loopback.
const ADDRESS: &str = "127.0.0.1:8787";

#[tokio::main]
async fn main() -> Result<()> {
    let address = std::env::var("HIBIKI_RELAY_LISTEN").unwrap_or_else(|_| ADDRESS.into());
    let listener = TcpListener::bind(&address)
        .await
        .with_context(|| format!("Tidak bisa membuka {address}"))?;
    println!("Relay Hibiki Link berjalan di {}", listener.local_addr()?);
    hibiki_relay::serve(listener).await;
    Ok(())
}
