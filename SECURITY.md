# Security

## Reporting a vulnerability

Please report vulnerabilities privately, never in a public issue, discussion or pull
request. Either:

- use GitHub's private reporting: [Report a vulnerability](https://github.com/xena-studios/raptr/security/advisories/new)
  (Security → Advisories on this repository), or
- email [security@raptr.dev](mailto:security@raptr.dev).

Include what you found, how to reproduce it, which part of Raptr it affects (the desktop
app, the `raptr` command, the web app, Raptr Cloud at cloud.raptr.dev, install.sh or
raptr.dev) and the version (Settings → About, or `raptr --version`). A proof of concept
helps, but isn't required.

The same addresses are in [raptr.dev/.well-known/security.txt](https://raptr.dev/.well-known/security.txt).

## Supported versions

Raptr is at 0.x and updates itself, so fixes go into the newest release only.

| Version | Supported |
|---|---|
| The latest 0.x release (now 0.1.x) | Yes |
| Older 0.x releases | No: update to the latest |
| Raptr Cloud at cloud.raptr.dev | Yes, always the deployed version |
| A Raptr Cloud someone else runs | Report it to them; report bugs in the code to us |

## What happens next

| When | What we do |
|---|---|
| Within 3 days | Acknowledge your report |
| Within 10 days | Confirm whether it's a vulnerability, how severe, and what we plan |
| Until it's fixed | Keep you updated, at least every two weeks |
| Within 90 days of the report | Release a fix, sooner for anything serious |
| After the fix is out | Publish a GitHub security advisory (with a CVE where it applies), crediting you unless you'd rather not be named |

Raptr is looked after by a small team, so these are targets, not guarantees; if one
slips we'll tell you why. Please keep the details private until the advisory is
published, or until 90 days have passed, whichever comes first. If you think users need
to hear sooner, talk to us and we'll agree a date together.

## Safe harbour

We won't take legal action against, or ask anyone else to take action against, research
done in good faith that follows this policy. That means you:

- test only against your own installations and your own Raptr Cloud account, or a Raptr
  Cloud you run yourself from the source;
- don't access, change or delete other people's data, and stop and tell us if you come
  across any;
- don't degrade the service for others: no denial-of-service tests, spam or heavy
  automated scanning against cloud.raptr.dev or raptr.dev;
- give us reasonable time to fix the problem before you disclose it.

If you're unsure whether something is allowed, ask at security@raptr.dev first. This
doesn't cover anyone else's systems, such as playit.gg, GitHub or the game services Raptr
talks to; report problems there to their owners.

## What we treat as high priority

Raptr runs game servers and their install scripts, edits files and opens network ports
on your machine, and Raptr Cloud carries sessions to it, so these come first:

- escaping a server's folder or container, path traversal, and command injection;
- the local control socket and its permission checks (who may call what, `local_only`);
- Raptr Cloud: sign-in, two-factor checks, teams and roles, link tokens, pairing, and
  the end-to-end encryption between your devices and your machines;
- the update channel and release signing, and install.sh;
- secrets Raptr keeps: database passwords, backup destination keys, webhooks, SSH and
  Cloud keys.
