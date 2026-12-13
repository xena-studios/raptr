---
title: Sharing online
description: Let friends join your server from anywhere, with one switch through playit.gg, or with UPnP or port forwarding on your router.
---

Everything about how people reach your server is in its **Network** tab: the addresses
to copy, **Share online**, the server's ports, and your router.

## On your network

Friends on the same Wi-Fi or home network need nothing extra. They join with the address
under **On your network** (like `192.168.1.20:25565`). See
[Join your server](/docs/getting-started/join/).

## Share online with playit.gg (easiest)

Your home router normally blocks people on the internet from reaching your computer.
**Share online** gets around that without touching the router: Raptr runs
[playit.gg](https://playit.gg)'s official agent, which keeps a connection open from your
computer to playit.gg, and players join through an address playit.gg gives you.

A free playit.gg account is all you need.

1. In the server's **Network** tab, click **LINK PLAYIT.GG**.
2. Your browser opens playit.gg. Sign in (or make an account) and approve Raptr.
3. Back in Raptr you'll see "Linked to playit.gg. Turn on sharing below."
4. Turn on **Share this server online**.

You get a **Public address** to give your friends. Each server has its own, and it stays
the same next time you share that server. Minecraft Java and Bedrock get proper Minecraft
addresses; other games get a TCP or UDP port.

- You only link once per computer. **UNLINK** forgets the playit.gg account on this
  computer.
- Turning sharing off for a server stops its address working until you turn it on again.
- The playit.gg agent only runs while a shared server runs. Raptr downloads it on first
  use, checks its checksum, and restarts it if it crashes.
- Nothing about sharing can stop your server: if playit.gg has trouble, the server keeps
  running and Raptr tells you what went wrong.

## UPnP (if your router supports it)

UPnP lets Raptr ask your router to forward the server's port to your computer for you.
Turn it on per server in the **Network** tab. Friends then join with your internet
address (Raptr shows it under **From the internet**). Raptr renews the forward every hour
while the server runs, so it doesn't stay open long if something goes wrong.

Many routers have UPnP turned off. If Raptr says "Your router didn't say (its UPnP
setting may be off)", turn it on in your router's settings, use Share online, or forward
the port by hand.

## Port forwarding by hand

In your router's settings, forward the server's port (shown in the **Network** tab, with
TCP or UDP) to your computer's network address. Every router is different; search for
your router's model and "port forwarding".

## CGNAT: when the router can't help

Some internet providers share one public address between many homes. This is called
CGNAT, and Raptr shows **Shared with other homes (CGNAT)** when your router reports it.
With CGNAT, neither UPnP nor port forwarding can reach you. Use **Share online**: it
works because the connection starts from your computer.

## Test it

For Minecraft servers, **Test from the internet** (in the **Network** tab, while the
server runs) asks an outside service to connect to your server the way a friend would,
and tells you whether it worked. To do that, Raptr sends your internet address and the
server's port to [mcsrvstat.us](https://mcsrvstat.us), and first asks
[api.ipify.org](https://www.ipify.org) for that address. Nothing else is sent, and only
when you run the check.

## Coming later

Raptr Cloud will add addresses of our own, like `yourserver.raptr.games`. playit.gg
stays an option.
