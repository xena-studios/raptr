# 0002: Remote access (Link) and the relay: one product, two networks

Status: accepted (2026-12-07); built in releases 2 and 3

## Context
Remote control (consoles, files, commands) and public game traffic (players joining a
server behind a home router) both need a service in the middle. They have very different
traffic, risks and costs.

## Decision
**Merged at the top:** one Raptr Cloud account (passkeys), one control plane (TypeScript on
Cloudflare Workers + D1), one pairing flow, one token issuer, one "Remote access (Link)" area in
the app with two features: Remote access and Share online. Shared Rust code lives in a
`link` crate (protocol, tokens, pairing, the engine's link client).

**Separate underneath:**

| | Control (Link) | Game traffic (Tunnel) |
|---|---|---|
| Carries | consoles, files, commands (private) | players' packets (public) |
| Runs on | Workers + one Durable Object per machine (WebSocket hibernation) | Rust relays (tokio + quinn) on DDoS-protected VPSes |
| Scales with | connections | bandwidth |
| Main risk | unauthorised access | DDoS |
| Domain | e.g. `cloud.raptr.dev` | e.g. `raptr.games` |

The engine opens two outbound connections: a WebSocket to Link, and QUIC to the nearest
relay only while something is shared. A DDoS on a game relay can never take down control.

**Tunnel details:** Minecraft Java is routed by the hostname in its handshake on a shared
25565 (with SRV records); other games get dedicated ports; UDP travels as QUIC datagrams;
the relay sends PROXY protocol v2 so servers see real player IPs; the engine's agent only
forwards to the shared server's own localhost port (never an open door into a home
network). Short-lived scoped tokens come from the control plane.

**Link details:** pairing by code/QR from the app; device list and revocation; optional
end-to-end encryption so the relay only forwards sealed messages.

Both are AGPL and self-hostable; the app lets you choose the relay. playit.gg stays a
sharing option.
