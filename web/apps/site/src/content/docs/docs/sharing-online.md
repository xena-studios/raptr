---
title: Sharing online
description: Let friends join your server from anywhere, with playit.gg, UPnP or port forwarding on your router, and check the connection.
---

Everything about how people reach your server is in its **Network** tab: the address
people join with, each way in (**Same network**, **Through your router**, **playit.gg**),
the connection check, the server's ports, and your own domain.

## On your network

Friends on the same Wi-Fi or home network need nothing extra. They join with the address
under **Same network** (like `192.168.1.20:25565`). See
[Join your server](/docs/getting-started/join/).

## Share online with playit.gg (easiest)

Your home router normally blocks people on the internet from reaching your computer.
playit.gg gets around that without touching the router: Raptr runs
[playit.gg](https://playit.gg)'s official agent, which keeps a connection open from your
computer to playit.gg, and players join through an address playit.gg gives you. It works
behind any router, even when your internet provider shares your address (CGNAT).

A free playit.gg account is all you need.

1. In the server's **Network** tab, under **Share online with playit.gg**, click **Link
   playit.gg**.
2. Your browser opens playit.gg. Sign in (or make an account) and approve this computer.
   Raptr updates by itself when you're done.
3. Turn on **Share this server online**.

The server gets a public address while it runs, the same one each time. It becomes the
address shown at the top of the server's page. Minecraft Java and Bedrock get proper
Minecraft addresses; other games get a TCP or UDP port.

- You only link once per computer. **Unlink account** forgets the playit.gg account here;
  shared servers stop being reachable through playit.gg until you link again.
- Turning sharing off for a server stops its address working until you turn it on again.
- The playit.gg agent only runs while a shared server runs. Raptr downloads it on first
  use, checks its checksum, and restarts it if it crashes.
- Nothing about sharing can stop your server: if playit.gg has trouble, the server keeps
  running and Raptr tells you what went wrong.

## Through your router (UPnP)

**Forward ports automatically (UPnP)**, under **Through your router**, has Raptr ask your
router to forward this server's ports while it runs, and remove them when it stops. Most
routers allow it. Friends then join with **Your public address**. The list of everything
the router forwards is there too.

If the router doesn't answer, its UPnP setting may be off: turn it on in the router's
settings, use playit.gg, or forward the ports by hand.

## Port forwarding by hand

**Forward it by hand** shows the values to type into your router: each port, TCP or UDP,
and your computer's address. Every router is different; search for your router's model
and "port forwarding". The ports themselves are listed under **Ports** (stop the server
to change them).

## CGNAT: when the router can't help

Some internet providers share one public address between many homes. This is called
CGNAT, and Raptr shows **Blocked by your provider (CGNAT)** when it finds it. With CGNAT,
neither UPnP nor port forwarding can reach you. Use playit.gg: it works because the
connection starts from your computer.

## Check the connection

**Check the connection** follows the way in step by step (the server, this computer's
firewall, your router and the internet, in that order) and stops at whatever's in the
way, with a fix where there is one. For Minecraft, the last step sends your internet
address and the server's port to [mcsrvstat.us](https://mcsrvstat.us), a public service,
so it can try joining. To find that address, Raptr asks
[api.ipify.org](https://www.ipify.org). Nothing else is sent, and only when you run the
check.

## Your own domain

A name like `play.yourname.com` instead of numbers: see
[Custom domains](/docs/custom-domains/).

## In the server list

For Minecraft, **In the server list** previews what people see in Multiplayer before
they join, and **Change the description** edits it. For an icon, put a 64×64
`server-icon.png` in the server's folder.

## Coming later

Raptr Cloud will add addresses of our own, like `yourserver.raptr.games`. playit.gg
stays an option.
