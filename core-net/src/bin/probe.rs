//! An isolated connectivity diagnostic. This does not grant remote access.
use anyhow::{Context, Result};
use iroh::{endpoint::presets, Endpoint, EndpointAddr, RelayMode, TransportAddr};
use std::time::Duration;

const ALPN: &[u8] = b"nm-desktop/probe/1";
const MESSAGE: &[u8] = b"nm-desktop-probe";

#[tokio::main]
async fn main() -> Result<()> {
    tokio::time::timeout(Duration::from_secs(30), probe())
        .await
        .context("Iroh probe timed out")??;
    println!("Iroh QUIC loopback probe succeeded");
    Ok(())
}

async fn probe() -> Result<()> {
    let server = Endpoint::builder(presets::N0)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")?
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await?;
    let client = Endpoint::builder(presets::N0)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")?
        .bind()
        .await?;
    let socket = *server.bound_sockets().first().context("no listening socket")?;
    let address = EndpointAddr::from_parts(server.id(), [TransportAddr::Ip(socket)]);
    eprintln!("Listening on {socket}; connecting over loopback");

    let accept = async {
        let incoming = server.accept().await.context("endpoint closed")?;
        eprintln!("Incoming handshake");
        let connection = incoming.await?;
        eprintln!("Server handshake complete");
        let (mut reply, mut stream) = connection.accept_bi().await?;
        let mut message = [0u8; MESSAGE.len()];
        stream.read_exact(&mut message).await?;
        anyhow::ensure!(&message == MESSAGE, "unexpected probe payload");
        reply.write_all(b"ok").await?;
        reply.finish()?;
        reply.stopped().await?;
        Ok::<_, anyhow::Error>(())
    };

    let send = async {
        let connection = client.connect(address, ALPN).await?;
        eprintln!("Client handshake complete");
        let (mut stream, mut reply) = connection.open_bi().await?;
        stream.write_all(MESSAGE).await?;
        stream.finish()?;
        let mut acknowledgment = [0u8; 2];
        reply.read_exact(&mut acknowledgment).await?;
        anyhow::ensure!(&acknowledgment == b"ok", "unexpected acknowledgment");
        Ok::<_, anyhow::Error>(())
    };

    let (accepted, sent) = tokio::join!(accept, send);
    accepted?;
    sent?;
    client.close().await;
    server.close().await;
    Ok(())
}
