# Contributing

Thanks for helping. Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) first: it says
where things live and where new ones go. Setup and checks are below; the
[roadmap](docs/ROADMAP.md) says what's being built.

## Developer Certificate of Origin (DCO)

Raptr uses the [Developer Certificate of Origin 1.1](https://developercertificate.org/)
instead of a CLA. You keep the copyright to your contributions, and they're licensed under
the project's licence (AGPL-3.0). Every commit must be signed off:

```sh
git commit -s -m "Console: copy the selection"
```

This adds `Signed-off-by: Your Name <you@example.com>`, certifying you wrote the change
(or have the right to submit it) under the project's licence. The name and email must
match the commit author; CI checks it on pull requests. Forgot? `git commit --amend -s`,
or `git rebase --signoff main` for a branch.

## Commits
Small, one change each, every commit building. The subject says what changed, often with
the area first ("Backups: restore a single file"). Add a line to `CHANGELOG.md` for
anything a user would notice.
