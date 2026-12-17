---
title: Raptr Cloud troubleshooting
description: What to do when a linked machine shows offline, a code expired, a machine's key changed, a sign-in email doesn't arrive, or you're asked to sign in again.
---

## A machine shows offline

The sidebar greys out the machine's servers, and its page says it **can't be reached
right now**, often with "The machine isn't connected to Raptr Cloud right now." Raptr
Cloud only relays: the machine itself has to be on and connected.

1. **Is the machine on and awake?** A laptop with its lid closed, or a PC asleep, drops
   off. Raptr keeps it awake while servers run, but not while it's already asleep.
2. **Is Raptr running there?** On a computer with the app, open the app. On a server,
   check its service (`systemctl --user status raptr` on Linux) or run `raptr serve`.
3. **Is it still linked?** On the machine, run `raptr link status`: it says which
   account it's linked to and whether it's connected. If it isn't linked, link it again
   (`raptr link`, or **Settings → Machines → Link this computer**).
4. **Can it reach the internet?** The machine connects out to Raptr Cloud over HTTPS; a
   firewall that blocks outgoing connections stops it.

Then click **Reconnect now**. Raptr also keeps trying by itself. The servers keep running
on the machine the whole time; only your view of them pauses.

## A code expired or doesn't work

Codes from `raptr link`, and the ones the Raptr app shows when you sign in with your
browser, last **10 minutes** and work **once**.

- **Linking a machine:** "That code isn't valid. Check it, or run raptr link again on the
  machine." On the machine, `raptr link` says "The code expired. Run `raptr link`
  again." Run it again for a fresh code, and enter it within 10 minutes.
- **Signing in the desktop app:** "That code is wrong or has expired. Start signing in
  again in the app." Click **Sign in with your browser** again in **Settings → Raptr
  Cloud**.

Type the code your own screen shows. Never use a code someone sent you.

## "This machine's key changed"

The first time your device connects to a machine through Raptr Cloud, it remembers the
machine's key, so nobody (Raptr Cloud included) can quietly put another machine in its
place. If the key is different later, Raptr refuses to connect: "This machine's key
changed since it was linked, so Raptr didn't connect."

That's expected when you **linked the machine again** (a reinstall, a new data folder, or
`raptr unlink` then `raptr link`). Remove the machine from the sidebar (right-click →
**Unlink…**) and add it back, and your device remembers the new key.

If you didn't relink it, don't work around it: something is answering for your machine
that shouldn't be. Check the machine itself, and tell us at
[support@raptr.dev](mailto:support@raptr.dev).

## The sign-in email doesn't arrive

- Check spam, and that you typed the address right.
- "We can't send email right now. Try again soon, or use another sign-in method." means
  Raptr Cloud has used today's email budget. Try again later, or sign in with GitHub,
  Google, Discord or a passkey if you've connected one.
- A sign-in link works once and opens in any browser. If you see "This link doesn't
  work", it was opened already or cut short: ask for a new one.
- "Too many tries. Wait a little and try again." means you hit a limit for now.

## Asked to sign in again

"Sign in to Raptr Cloud again to reach this machine." means your session on this device
ended: you signed out, removed this device from **Settings → Devices** somewhere else, or
deleted the account. Click **Sign in again**.

Other messages say what changed:

- "This device was signed out of Raptr Cloud." Someone removed it from your devices.
- "This machine was unlinked from Raptr Cloud." Link it again to use it from here.
- "This machine isn't in your Raptr Cloud account any more." It was unlinked, or moved
  to an organisation you're not in.
- "Your account isn't allowed to use this machine." or "Your access to this machine
  changed." An owner or admin changed your role or access; see [Teams](/docs/teams/).

## Lost your phone, or your second factor

- **Lost a device:** sign in anywhere else and remove it in **Settings → Devices**. It's
  signed out at once, and its connections to your machines close.
- **Lost your passkey or authenticator app:** use one of your recovery codes, then set up
  a new factor in **Settings → Sign-in & security** and make **New codes**.

## Still stuck?

[Open an issue on GitHub](https://github.com/xena-studios/raptr/issues) with what you
did and the exact message. Don't include codes, links from emails, or tokens.
