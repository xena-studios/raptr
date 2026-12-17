---
title: Your own domain
description: Give your server a name like play.yourname.com instead of numbers, and let Raptr check the DNS records it needs.
---

Friends can join with a name like `play.yourname.com` instead of an address full of
numbers. Buy a domain from any domain company (a registrar), then tell Raptr which name
to use. Raptr says exactly which records to add there, and checks them.

## Set it up

1. Get the server reachable from the internet first: turn on **Share online with
   playit.gg**, or forward its port on your router (see
   [Sharing online](/docs/sharing-online/)). The domain only points at that address.
2. Open the server's **Network** tab and find **Your own domain**.
3. Type the name, like `play.example.com`, and click **Save and check**.
4. Raptr lists the records the name needs, each with its **Name** and **Value** to copy,
   and whether DNS has it yet: **Found**, **Missing**, **Wrong** or **Optional**.
5. Add the missing records in your registrar's DNS settings, then click **Check it**
   again. Changes can take up to an hour to show.

When every record is there, Raptr says "The domain leads to the server." and shows what
people type to join. That name also shows at the top of the **Network** tab, under
**People join with**.

**Remove** forgets the domain in Raptr. The records stay at your registrar until you
delete them there.

## Which records

What the name points at depends on how people reach the server:

| Reached through | Record |
|---|---|
| Your router (a forwarded port) | **A** (or **AAAA**): the name → your internet address |
| playit.gg | **CNAME**: the name → your playit.gg address |

**Minecraft Java** also takes an **SRV** record, `_minecraft._tcp.<your name>`, which
tells the game the port. It's only needed when the port isn't the usual 25565 (Raptr
marks it optional when it is). Some registrars ask for the SRV record's parts
separately: priority `0`, weight `5`, then the port and target Raptr shows.

Bedrock and other games have no SRV record: players type the port after the name
(`play.example.com:2456`) when it isn't the game's usual one.

## Good to know

- **Your internet address can change.** Many home connections get a new one now and
  then, and an **A** record pointing at the old one stops working. Check the domain
  again if people suddenly can't join, or use playit.gg, whose address stays the same.
- **Behind CGNAT,** your router's address isn't reachable from the internet at all; use
  playit.gg and its **CNAME**.
- To look things up, Raptr asks DNS for the name's records and, for the **A** record,
  finds your internet address the same way the **Network** tab does.

Raptr doesn't sell or manage domains: you keep the domain, and its records, with your
registrar.
