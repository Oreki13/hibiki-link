use std::{net::SocketAddr, time::Duration};

use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use hibiki_relay::{code, hash};
use serde_json::{Value, json};
use tokio::{
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

const SECRET: &str = "11";
const PHONE: &str = "22";
const OTHER: &str = "33";

/// 32 equal bytes as hex.
fn key(byte: &str) -> String {
    byte.repeat(32)
}

async fn relay() -> Result<SocketAddr> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    tokio::spawn(hibiki_relay::serve(listener));
    Ok(address)
}

async fn client(relay: SocketAddr, hello: Value) -> Result<Socket> {
    let (mut ws, _) = connect_async(format!("ws://{relay}")).await?;
    ws.send(Message::text(hello.to_string())).await?;
    Ok(ws)
}

fn listen(phones: &[&str]) -> Value {
    let dials: Vec<_> = phones.iter().map(|p| hash(&key(p)).unwrap()).collect();
    json!({"v":1,"type":"listen","secret":key(SECRET),"dials":dials})
}

async fn desktop(relay: SocketAddr, phones: &[&str]) -> Result<Socket> {
    let mut ws = client(relay, listen(phones)).await?;
    assert_eq!(text(&mut ws).await?["type"], "listening");
    Ok(ws)
}

async fn phone(relay: SocketAddr, dial: &str) -> Result<Socket> {
    let room = hash(&key(SECRET))?;
    client(
        relay,
        json!({"v":1,"type":"dial","room":room,"dial":key(dial)}),
    )
    .await
}

async fn next(ws: &mut Socket) -> Result<Message> {
    timeout(Duration::from_secs(5), ws.next())
        .await?
        .context("closed")?
        .map_err(Into::into)
}

async fn text(ws: &mut Socket) -> Result<Value> {
    Ok(serde_json::from_str(next(ws).await?.to_text()?)?)
}

async fn closed(ws: &mut Socket) -> Result<u16> {
    match next(ws).await? {
        Message::Close(Some(frame)) => Ok(frame.code.into()),
        other => bail!("expected a close code, got {other:?}"),
    }
}

async fn accept(relay: SocketAddr, control: &mut Socket) -> Result<Socket> {
    let call = text(control).await?;
    assert_eq!(call["type"], "dial");
    client(
        relay,
        json!({"v":1,"type":"accept","ticket":call["ticket"]}),
    )
    .await
}

#[tokio::test]
async fn bytes_pass_unchanged_both_ways_and_both_ends_close_together() -> Result<()> {
    let relay = relay().await?;
    let mut control = desktop(relay, &[PHONE]).await?;
    let mut phone = phone(relay, PHONE).await?;
    // The phone does not wait for the PC before it sends.
    let first = vec![22, 3, 1, 0, 255];
    phone.send(Message::binary(first.clone())).await?;
    let mut tunnel = accept(relay, &mut control).await?;
    assert_eq!(next(&mut tunnel).await?, Message::binary(first));
    let large = vec![7; 48 * 1024];
    tunnel.send(Message::binary(large.clone())).await?;
    assert_eq!(next(&mut phone).await?, Message::binary(large));

    tunnel.close(None).await?;
    assert!(matches!(next(&mut phone).await?, Message::Close(_)));
    // The room stays open for the next connection.
    let mut again = self::phone(relay, PHONE).await?;
    let mut tunnel = accept(relay, &mut control).await?;
    drop(again.close(None).await);
    assert!(matches!(next(&mut tunnel).await?, Message::Close(_)));
    Ok(())
}

#[tokio::test]
async fn only_listed_phones_reach_the_desktop() -> Result<()> {
    let relay = relay().await?;
    assert_eq!(
        closed(&mut phone(relay, PHONE).await?).await?,
        code::OFFLINE
    );
    let mut control = desktop(relay, &[PHONE]).await?;
    assert_eq!(
        closed(&mut phone(relay, OTHER).await?).await?,
        code::REFUSED
    );
    // Pairing adds a phone and revoking removes one, without a new connection.
    control
        .send(Message::text(listen(&[OTHER]).to_string()))
        .await?;
    control.send(Message::Ping(Default::default())).await?;
    assert!(matches!(next(&mut control).await?, Message::Pong(_)));
    assert_eq!(
        closed(&mut phone(relay, PHONE).await?).await?,
        code::REFUSED
    );
    let _phone = phone(relay, OTHER).await?;
    assert_eq!(text(&mut control).await?["type"], "dial");

    // The relay ends the connection after it removed the room.
    control.close(None).await?;
    while next(&mut control).await.is_ok() {}
    assert_eq!(
        closed(&mut phone(relay, OTHER).await?).await?,
        code::OFFLINE
    );
    Ok(())
}

#[tokio::test]
async fn a_silent_desktop_costs_the_phone_less_than_its_own_limit() -> Result<()> {
    let relay = relay().await?;
    let mut control = desktop(relay, &[PHONE]).await?;
    let mut phone = phone(relay, PHONE).await?;
    assert_eq!(text(&mut control).await?["type"], "dial");
    let end = timeout(Duration::from_secs(9), phone.next()).await?;
    let Some(Ok(Message::Close(Some(frame)))) = end else {
        bail!("expected a close code, got {end:?}")
    };
    assert_eq!(u16::from(frame.code), code::TIMEOUT);
    Ok(())
}

#[tokio::test]
async fn a_ticket_works_once_and_never_for_a_stranger() -> Result<()> {
    let relay = relay().await?;
    let mut control = desktop(relay, &[PHONE]).await?;
    let mut phone = phone(relay, PHONE).await?;
    let ticket = text(&mut control).await?["ticket"].clone();
    let accept = |ticket: Value| client(relay, json!({"v":1,"type":"accept","ticket":ticket}));
    let mut stranger = accept(json!("0".repeat(32))).await?;
    assert_eq!(closed(&mut stranger).await?, code::TIMEOUT);
    let mut tunnel = accept(ticket.clone()).await?;
    tunnel.send(Message::binary(vec![1])).await?;
    assert_eq!(next(&mut phone).await?, Message::binary(vec![1]));
    let mut second = accept(ticket).await?;
    assert_eq!(closed(&mut second).await?, code::TIMEOUT);
    Ok(())
}

#[tokio::test]
async fn a_reconnecting_desktop_takes_over_its_room() -> Result<()> {
    let relay = relay().await?;
    let mut old = desktop(relay, &[PHONE]).await?;
    let mut new = desktop(relay, &[PHONE]).await?;
    assert_eq!(closed(&mut old).await?, code::REPLACED);
    drop(old);
    let mut phone = phone(relay, PHONE).await?;
    let mut tunnel = accept(relay, &mut new).await?;
    tunnel.send(Message::binary(vec![1])).await?;
    assert_eq!(next(&mut phone).await?, Message::binary(vec![1]));
    Ok(())
}

#[tokio::test]
async fn waiting_phones_are_limited_per_room() -> Result<()> {
    let relay = relay().await?;
    let mut control = desktop(relay, &[PHONE]).await?;
    let mut waiting = Vec::new();
    for _ in 0..4 {
        waiting.push(phone(relay, PHONE).await?);
        assert_eq!(text(&mut control).await?["type"], "dial");
    }
    assert_eq!(closed(&mut phone(relay, PHONE).await?).await?, code::BUSY);
    Ok(())
}

#[tokio::test]
async fn malformed_and_oversized_messages_end_the_connection() -> Result<()> {
    let relay = relay().await?;
    for hello in [
        json!({"v":2,"type":"listen","secret":key(SECRET),"dials":[]}),
        json!({"v":1,"type":"listen","secret":"11","dials":[]}),
        json!({"v":1,"type":"listen","secret":key(SECRET),"dials":["a".repeat(70_000)]}),
        json!({"v":1,"type":"other"}),
    ] {
        let mut ws = client(relay, hello).await?;
        let end = timeout(Duration::from_secs(5), ws.next()).await?;
        assert!(!matches!(end, Some(Ok(Message::Text(_)))), "{end:?}");
    }
    Ok(())
}
