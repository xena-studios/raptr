# @raptr/cloud

Raptr Cloud at `cloud.raptr.dev`: the web app (served as static assets from the same
Worker and origin as the API), email-based accounts (email links; GitHub, Google and
Discord when set up; passkeys and an authenticator app as second factors), pairing
machines by code, the
desktop sign-in, devices and revocation, and the Link relay that carries end-to-end
encrypted sessions between clients and engines. Optional: Raptr works fully without it.
AGPL-3.0 and self-hostable on your own Cloudflare account.

- Cloudflare Workers + Hono; D1 for accounts, devices and the machine registry; one
  Durable Object per machine (`MachineRelay`, WebSocket Hibernation) holding the engine's
  outbound socket.
- The wire contract, deploy checklist and self-hosting: [docs/link-protocol.md](../../../docs/link-protocol.md).
- Shared test vectors for the engine and clients: [test/vectors/e2e.json](test/vectors/e2e.json).
- Decisions: [0002](../../../docs/decisions/0002-link-and-tunnel.md),
  [0005](../../../docs/decisions/0005-organisations.md),
  [0007](../../../docs/decisions/0007-stack.md), 0011 (step 2).

```sh
pnpm --filter @raptr/cloud test      # vitest in the Workers runtime (miniflare)
pnpm --filter @raptr/cloud check     # TypeScript
pnpm --filter @raptr/cloud build     # bundle with wrangler (dry run, nothing deployed)
pnpm --filter @raptr/cloud vectors   # regenerate test/vectors/e2e.json
pnpm --filter @raptr/cloud keygen    # a new LINK_SIGNING_KEY
pnpm cloud                           # the web app and the API on http://localhost:8787 (see .dev.vars.example)
```

| Path              | What                                                                                                                             |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `src/index.ts`    | the Worker: CORS, CSRF, errors, `/v1/keys`, the hourly cleanup                                                                   |
| `src/routes/`     | me (profile, pictures, deleting the account), auth (passkeys), oauth, email, mfa (2FA), devices, machines, orgs, invites, tokens |
| `src/profile.ts`  | display names, and pictures: checking uploads, copying a provider's                                                              |
| `src/email.ts`    | sending email, and every email's text and HTML (`test/emails/` has them rendered)                                                |
| `src/accounts.ts` | what every sign-in shares: new accounts, devices, sessions or the second step                                                    |
| `src/relay.ts`    | the per-machine Durable Object                                                                                                   |
| `src/link/`       | the protocol's crypto: base64url, Ed25519, tokens, E2E (pure WebCrypto)                                                          |
| `migrations/`     | D1 schema (`0001_v0_1.sql`)                                                                                                      |

Secrets: `LINK_SIGNING_KEY` and `RESEND_API_KEY` (email sign-in; tests and `wrangler dev`
log emails instead). Optional, each turning on a provider: `GITHUB_CLIENT_SECRET`,
`GOOGLE_CLIENT_SECRET`, `DISCORD_CLIENT_SECRET` (with their `*_CLIENT_ID` vars). See
"Deploying" in the protocol doc.

Player traffic never goes through here: that's the relay (`crates/raptr-relay`, later).
