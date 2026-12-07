//! Addresses players use, and UPnP port forwarding on the router (opt-in per server).

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;

use igd_next::PortMappingProtocol;
use igd_next::aio::tokio::search_gateway;

use crate::catalog::recipe::Protocol;
use crate::{Error, Result};

/// How long a forward lasts on the router before it must be renewed. Short, so a
/// forward from a crashed Raptr doesn't stay open for long.
const LEASE_SECS: u32 = 3600;

/// This computer's address on the local network, as other devices see it.
pub fn lan_ip() -> Option<IpAddr> {
    // Connecting a UDP socket sends nothing; it only asks the OS which interface it would use.
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?; // TEST-NET-1: never routed anywhere
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

#[derive(Debug, Clone)]
pub struct RouterInfo {
    /// What the router says its internet address is.
    pub external_ip: IpAddr,
    /// The router's own address is private, so the internet provider shares one public
    /// address between customers (CGNAT) and forwarding can't reach this computer.
    pub behind_cgnat: bool,
}

fn is_shared_or_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(_) => false,
    }
}

fn options() -> igd_next::SearchOptions {
    let mut options = igd_next::SearchOptions::default();
    options.timeout = Some(Duration::from_secs(3));
    options
}

fn no_router(e: impl std::fmt::Display) -> Error {
    Error::Other(format!(
        "Couldn't find a router that allows port forwarding (UPnP). It may be turned off in the \
         router's settings. ({e})"
    ))
}

/// Asks the router (via UPnP) for its internet address.
pub async fn router_info() -> Result<RouterInfo> {
    let gateway = search_gateway(options()).await.map_err(no_router)?;
    let external_ip = gateway
        .get_external_ip()
        .await
        .map_err(|e| Error::Other(format!("The router didn't say its address: {e}")))?;
    Ok(RouterInfo {
        behind_cgnat: is_shared_or_private(external_ip),
        external_ip,
    })
}

fn protocols(protocol: Protocol) -> &'static [PortMappingProtocol] {
    match protocol {
        Protocol::Tcp => &[PortMappingProtocol::TCP],
        Protocol::Udp => &[PortMappingProtocol::UDP],
        Protocol::Both => &[PortMappingProtocol::TCP, PortMappingProtocol::UDP],
    }
}

/// Forwards `port` on the router to this computer, for an hour.
pub async fn forward(port: u16, protocol: Protocol, description: &str) -> Result<()> {
    let gateway = search_gateway(options()).await.map_err(no_router)?;
    let local = match lan_ip() {
        Some(ip) => ip,
        None => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
    };
    for p in protocols(protocol) {
        gateway
            .add_port(
                *p,
                port,
                SocketAddr::new(local, port),
                LEASE_SECS,
                description,
            )
            .await
            .map_err(|e| Error::Other(format!("The router refused to forward port {port}: {e}")))?;
    }
    Ok(())
}

pub async fn unforward(port: u16, protocol: Protocol) {
    if let Ok(gateway) = search_gateway(options()).await {
        for p in protocols(protocol) {
            let _ = gateway.remove_port(*p, port).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_addresses_are_detected() {
        assert!(is_shared_or_private("100.72.1.2".parse().unwrap()));
        assert!(is_shared_or_private("192.168.1.1".parse().unwrap()));
        assert!(!is_shared_or_private("203.0.113.9".parse().unwrap()));
    }
}
