//! Raptr's game relay (planned for after 1.0): gives servers public addresses like
//! `name.raptr.games` without opening router ports, as playit.gg does today.
//!
//! The plan ([decision 0002](../../docs/decisions/0002-link-and-tunnel.md)): tokio, quinn
//! and rustls; the agent inside the engine connects out over QUIC; Minecraft Java is
//! routed by the handshake's hostname on a shared port 25565 (plus SRV records), other
//! games get dedicated ports with UDP as QUIC datagrams; PROXY protocol v2 so servers see
//! real player addresses. It runs on DDoS-protected hosts, separate from Raptr Cloud: the
//! control plane is never on the public game path.
//!
//! Until then this binary only says what it will be.

fn main() {
    println!(
        "raptr-relay {}: the game relay is planned for after Raptr 1.0 (see docs/ROADMAP.md).",
        env!("CARGO_PKG_VERSION")
    );
}
