# Releasing Raptr

`.github/workflows/release.yml` builds, checks and drafts every release. You tag and you publish; the workflow does the rest.

## The one rule

**Tag with git, then publish the draft. Never create the release in GitHub's UI.**

Creating a release in the UI makes the tag and publishes at the same moment. The `updater` job then runs before anything is built, finds no signatures, and fails, while the tag build fails too because the release already exists. If that happens, delete the release (not the tag), let the tag build draft it again, and publish that draft.

## What to set up once

The signing secrets live in a GitHub **environment** named `release`, not at repository level, so that only release builds can read them.

1. Settings → Environments → New environment → `release`.
2. Deployment branches and tags: **Selected** → add the tag rule `v*`. Add `main` too if you want signed dry runs (below).
3. Optional: required reviewers, so a release build waits for a person before it signs.
4. Move the secrets below into it, then delete the repository-level copies.

| Name | Kind | Where | Needed |
|---|---|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | secret | `release` environment | **Yes.** Releases fail without it. |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | secret | `release` environment | If the key has a password. |
| `RAPTR_UPDATER_PUBKEY` | variable | **repository** (it's public) | **Yes.** Built into the app. Releases fail without it. |
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY` | secrets | `release` environment | For a Developer ID signature. Without them the Mac app is ad-hoc signed and needs "Open Anyway". |
| `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` | secrets | `release` environment | For notarisation. |
| `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` | secrets | `release` environment | Windows signing with Azure Trusted Signing. |
| `AZURE_SIGNING_ENDPOINT`, `AZURE_SIGNING_ACCOUNT`, `AZURE_SIGNING_PROFILE` | variables | `release` environment | Windows signing with Azure Trusted Signing. |
| `WINDOWS_CERTIFICATE`, `WINDOWS_CERTIFICATE_PASSWORD` | secrets | `release` environment | Windows signing with a .pfx instead. Without either, SmartScreen warns. |

Make the updater key with `pnpm -C web tauri signer generate -w ~/raptr-updater.key`. The `.pub` file's contents are `RAPTR_UPDATER_PUBKEY`. **Keep an offline backup of the private key and its password.** Losing it means no installed copy of Raptr can ever update again.

## Dry run

Actions → Release → Run workflow, on `main` or any branch, with "signed" left off. Or:

```sh
gh workflow run release.yml --ref main
```

It builds every app and CLI archive and checks them like a release (asset names, updater signatures, the update manifest, `SHA256SUMS`), using a throwaway updater key. It drafts nothing and publishes nothing. The result is the `release` artifact on the run. Those builds are for checking, not for installing.

Tick "signed" to use the real keys from the `release` environment instead. The branch must be allowed by the environment's deployment rules.

Then check by hand:

- the `.deb`'s dependencies: `dpkg-deb -I raptr-linux-x64.deb`;
- the Mac app: `spctl -a -vv Raptr.app` (after opening the `.dmg`);
- the CLI on an old distro: `raptr --version` on Debian 11 or Ubuntu 20.04.

## Release candidate

1. Bump `version` in `[workspace.package]` in `Cargo.toml` to `0.1.0-rc.1` and merge it.
2. Tag and push:

   ```sh
   git tag -s v0.1.0-rc.1 -m "Raptr 0.1.0-rc.1" && git push origin v0.1.0-rc.1
   ```

3. Wait for the Release run. It drafts a **prerelease** (the tag has a `-`).
4. Publish the draft. The `updater` job updates `beta.json` on the `updater` release; check it points at the new tag.
5. Try it for real on Windows 10/11 and Ubuntu 22.04/24.04: install, run a server, close to the tray, update from rc.1 to rc.2, uninstall.

## Final release

1. Bump the version to `0.1.0`, and write `docs/releases/v0.1.0.md` (the draft's notes).
2. `git tag -s v0.1.0 -m "Raptr 0.1.0" && git push origin v0.1.0`.
3. Wait for the draft, read it over, publish it.
4. Check `stable.json` on the `updater` release, the download page, and `install.sh` on a clean VM.

## If something fails

- **"RAPTR_UPDATER_PUBKEY isn't set"** or **"TAURI_SIGNING_PRIVATE_KEY … must both be set"**: set them as in the table, delete the tag (`git push origin :v0.1.0`), and tag again.
- **"The tag is … but Cargo.toml says …"**: delete the tag, bump the version, tag again.
- **A signature doesn't verify**: the private key and `RAPTR_UPDATER_PUBKEY` aren't a pair.
- Nothing is published until you publish the draft, so a failed run can always be retried.
