# 0002: Remote access (Link) and the relay: one product, two networks

Status: accepted (2026-12-07). Link (Raptr Cloud) built for 0.1; the game relay (Tunnel)
deferred to after 1.0. See the note at the end.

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

## As built (note, 2026-12-17)
- **Accounts aren't passkey-only.** An account is a verified email address: an emailed
  link signs in, and GitHub, Google and Discord sign in with the same verified address.
  Passkeys and authenticator apps (TOTP, with recovery codes) are second factors, and a
  passkey also signs in on its own. See [the Link protocol](../link-protocol.md),
  "Accounts and sign-in".
- **No shared `link` crate.** The engine's Link code lives in
  `crates/raptr-core/src/integrations/link/`; the TypeScript side (the Worker and the web
  app) shares `@raptr/protocol/link`. Both are checked against the same test vectors.
- **End-to-end encryption is always on**, not optional: Cloud's relay only forwards sealed
  messages. (A debugging switch allows plain sessions, and only with a Cloud running on
  the same computer.) What Cloud is still trusted with (it serves the web app's code, and vouches
  for device keys in link tokens) is in the Link protocol's "What Cloud can and can't see".
- **The Tunnel isn't built.** `crates/raptr-relay` is a placeholder; our own relay and
  `name.raptr.games` come after 1.0 ([roadmap](../ROADMAP.md)). playit.gg is how 0.1
  shares a server online.
