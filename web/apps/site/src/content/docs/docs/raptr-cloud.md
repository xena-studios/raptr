---
title: Raptr Cloud
description: Reach your machines from any browser or your phone, with no ports to open. Sign in with your email, link a machine with a code, and everything between you and it is end-to-end encrypted.
---

Raptr Cloud lets you manage your servers from anywhere: the web app at
[cloud.raptr.dev](https://cloud.raptr.dev), your phone, or the Raptr app on another computer.
Your machines connect **out** to Raptr Cloud, so there's nothing to open on your router,
and everything between you and a machine is **end-to-end encrypted**.

It's optional. Raptr works fully without it, and machines you can reach over SSH work
without an account at all (see [Your servers on another machine](/docs/other-machines/)).

To sign in, open **[cloud.raptr.dev](https://cloud.raptr.dev)**. For an overview, see
[Raptr Cloud](/cloud/) on the website.

## Signing in

Raptr Cloud has no passwords. Your account is your **email**.

- **In a browser or on your phone:** open [cloud.raptr.dev](https://cloud.raptr.dev), type your
  email and choose **Continue with email**. We email you a link; open it and you're in.
  The first time, the link makes your account. Where a Raptr Cloud offers them, you can
  also **Continue with GitHub**, **Google** or **Discord** (with a verified email there:
  it signs in to the account with that address, or makes one).
- **Two-factor authentication:** in **Settings → Raptr Cloud → Security**, add a
  **passkey** (your fingerprint, face or device PIN) or an **authenticator app**, and save
  the recovery codes shown once. Signing in with an email link, GitHub, Google or Discord
  then finishes with your passkey, a code from the app, or a recovery code. A passkey
  also signs you in on its own: **Sign in with a passkey**.
- **In the Raptr app:** open **Settings → Raptr Cloud** and click **Sign in with your
  browser**. Your browser opens and shows a code; check it matches the one in the app, and
  approve: type the code your app shows (Raptr never fills it in from a link), check the
  computer's name, when and where it started, and click **Approve**. Never approve a code
  someone sent you. The app stays signed in until you sign out or remove it from your
  devices.

## Linking a machine

A machine needs to be linked once. You can do it from the machine or from anywhere.

- **This computer, from the Raptr app:** sign in, then in **Settings → Raptr Cloud** click
  **Link this computer**. That's all.
- **A server without a screen:** run `raptr link` on it. It shows a code like `ABCD-EFGH`
  (and a link with it). Then, signed in anywhere, use **Add a machine → With a code from
  Raptr Cloud**, or open the link, and type the code. Codes last 10 minutes and work once.
  Back on the machine, `raptr link` asks **Link to <your name>'s Raptr Cloud account?**:
  answer `y`. Nothing is linked until you do, so someone who saw the code can't take the
  machine; if the name isn't yours, answer `n`.

`raptr link status` (and Settings → Raptr Cloud on a linked computer) shows which account
it's linked to.

Linked machines show in the sidebar under their name, like machines you added over SSH,
with the same pages for their servers. Things that need the machine's own screen (opening
a folder in Finder, your editor or terminal there) are hidden; files are uploaded and
downloaded instead.

To unlink a machine, right-click it in the sidebar and choose **Unlink…**, or run
`raptr unlink` on it.

### A machine you reach both ways

If you added a machine over SSH and it's also linked to Raptr Cloud, Raptr shows it once.
It uses SSH while that works and switches to Raptr Cloud when it doesn't (say you're away
from home). **Settings → Raptr Cloud → Machines you reach both ways** turns that around.

## Your devices

**Settings → Raptr Cloud → Your devices** lists every browser, phone and Raptr app signed
in to your account, with when each was last used. **Remove** signs one out at once and
closes its connections to your machines; use it for a lost phone or a computer you no
longer use. Signing out on a device removes it too.

## Working with others

Share machines with friends or staff: invite them, give each a role (owner, admin,
operator, viewer or guest) and extra access per server or group, protect the servers that
matter, and make API tokens for scripts and AI tools. See [Teams](/docs/teams/).

Run a server you share in a container: on a server that runs on the computer itself, only
owners and admins can change its files, add-ons or what it runs, since those could run
programs as you.

## What Raptr Cloud can and can't see

Every session between you and a machine is end-to-end encrypted: your device and the
machine agree on a key that Raptr Cloud never has (ECDH on P-256, then AES-256-GCM), and
the machine proves who it is by signing its half with its own key. Raptr Cloud only
forwards sealed messages.

- **It can't see** your consoles, files, commands, server lists, or anything else you do
  on a machine. It can't pretend to be a machine you've connected to before either: your
  device remembers each machine's key and refuses a different one.
- **It can see** who connects to which machine and when, how much is sent, and your
  account: your name, email and picture, your devices' names, your passkeys' public
  keys, which GitHub, Google or Discord accounts you connected, and your authenticator
  secret, sealed (never your passwords anywhere, or anything that would let it sign in as
  you on its own).
- **What you trust it with:** Raptr Cloud signs the short-lived passes (10 minutes) that
  machines accept. A Raptr Cloud that turned hostile could sign a pass for a device of its
  own, and your machine would accept it. Encryption protects you from a relay that's
  logged or broken into, not from one that's turned against you. If that matters to you,
  run your own (below), or use SSH.

What we keep, for how long, and your rights are in the [Privacy Policy](/legal/privacy/); using
Raptr Cloud is covered by the [Terms of Service](/legal/terms/).

## Running your own

Raptr Cloud is open source (AGPL-3.0) and runs on Cloudflare (Workers, Durable Objects and
D1). To run your own:

1. Follow the deploy steps in
   [docs/link-protocol.md](https://github.com/xena-studios/raptr/blob/main/docs/link-protocol.md#deploying)
   with your own Cloudflare account and domains.
2. Point each Raptr app at it: **Settings → Raptr Cloud → Advanced → Raptr Cloud's
   address**. Changing it signs you out of the old one. On a server, link it with
   `raptr link --cloud https://cloud.example.com`.
3. The web app comes with it: the same Worker serves it at your Cloud's address, so
   there's no second domain to set up.

## Questions

**Does it slow my servers down?** No: players still connect straight to your server.
Raptr Cloud only carries what you do in the app.

**Can I use it on my phone?** Yes. Open [cloud.raptr.dev](https://cloud.raptr.dev) and add it
to your home screen (Share → Add to Home Screen on iPhone, the menu's Install on Android).
