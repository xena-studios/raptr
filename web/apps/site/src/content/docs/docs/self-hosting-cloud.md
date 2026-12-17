---
title: Self-host Raptr Cloud
description: Run your own Raptr Cloud on your Cloudflare account, so the relay, the accounts and the web app are yours. What you need, and how to point Raptr at it.
---

Raptr Cloud is open source (AGPL-3.0), and the same code that runs cloud.raptr.dev runs
on your own account. With your own, the trust described in
[what Raptr Cloud can and can't see](/docs/raptr-cloud/#what-raptr-cloud-can-and-cant-see)
is placed in you: you sign the passes your machines accept, and you serve the web app.

It's for people comfortable with Cloudflare and a terminal. If you only want to reach
machines on your own network, [SSH](/docs/other-machines/) needs no Cloud at all.

## What you need

- **A Cloudflare account** with Workers, Durable Objects and D1. One Worker serves both
  the API and the web app, from one address. Workers and Durable Objects are billed per
  request and per connected machine (idle machines hibernate); a few machines fit
  comfortably in a small budget.
- **A domain** on that account, for your Cloud's address, like `cloud.example.com`.
- **Email through [Resend](https://resend.com)** (required: accounts sign in by email):
  a domain verified there, and a sending-only API key. Resend's free plan sends 100
  emails a day; Raptr Cloud keeps its own daily budget below that, `EMAIL_DAILY_LIMIT`
  (90 by default), and holds part of it back for security notices.
- **Optional sign-ins:** an OAuth app at GitHub, Google or Discord for each you want to
  offer, with your Cloud's address in its callback URL. Each stays off until it's set.
- **A signing key**, made once and **backed up**: every machine linked to your Cloud
  remembers it. Losing or changing it means linking every machine again.
- A clone of the [repository](https://github.com/xena-studios/raptr), with Node and pnpm,
  to build and deploy it.

## Deploy it

The steps, from making the D1 database to the secrets and the deploy command, are in
[docs/link-protocol.md → Deploying](https://github.com/xena-studios/raptr/blob/main/docs/link-protocol.md#deploying).
In short: set your own address, email sender and database in
`web/apps/cloud/wrangler.jsonc`, build the web app for your address, deploy the Worker
with `wrangler`, then attach your domain to it in Cloudflare.

The web app comes with it, at your Cloud's own address: there's no second site to set up,
and your phone can add it to the home screen like cloud.raptr.dev.

## Point Raptr at it

- **The Raptr app:** **Settings → Machines → Advanced → Raptr Cloud's address**. Changing
  it signs you out of the old one. (Signed out, **Settings → Raptr Cloud** has the same
  **Advanced** setting.)
- **A server without a screen:** link it with
  `raptr link --cloud https://cloud.example.com`.
- **Browsers and phones:** open your Cloud's address.

Accounts, machines and teams don't move between Clouds: on your own, everyone signs up
again and machines are linked again.

## Keeping it running

- Redeploy after updating your clone, so the web app and the API stay on the same
  version as your apps.
- Watch for the logs `email budget exhausted` and Resend's quota errors, and raise
  `EMAIL_DAILY_LIMIT` if you move to a paid Resend plan.
- If an email never arrives, check Resend's suppression list: an address that bounced or
  reported spam gets nothing until it's removed there.

The AGPL asks one thing of you: if you change Raptr Cloud and let others use it, offer
them your changed source.
