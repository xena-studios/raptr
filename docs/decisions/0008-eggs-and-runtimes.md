# 0008: Eggs and runtimes

Status: accepted (2026-12-07); built in roadmap phase 0

## Context
Raptr had two ways to describe a server: built-in TOML recipes (native, with Raptr's own
download code) and Pterodactyl-style JSON eggs (Docker, with an install script) plus a
`raptr.yaml` beside each. Two formats, two catalogs, and JSON eggs with their install
scripts stored as escaped strings. Containers only ran on engines that look like Docker.

## Decision: one egg format

**Every kind of server is an egg**, one folder each:

```
eggs/<category>/<name>/
  egg.yaml      the egg (format RPTR_v2)
  install.sh    the container install script, as a real file (optional)
  icon.png      96 px
```

`egg.yaml` has three layers:

1. **Pterodactyl's egg, field for field:** `name`, `description`, `author`, `images`
   (label → image), `startup`, `stop`, `done`, `config.files` (Pterodactyl's parsers),
   `install` (image, entrypoint, `script: install.sh`), `variables` (key, name,
   description, default, `rules`, user_viewable/editable) and Pterodactyl's own
   `features`. This layer is what makes import and export lossless.
2. **`raptr:`: Raptr's add-on features:** CPU types, player query, add-ons (plugins,
   mods, datapacks and where they go), backup hooks, suggested memory, extra ports,
   EULA, install timeout, the `test:` section, credits, licence, source. Variables may add
   hints (`advanced`, `type: port`); otherwise types and limits come from `rules`.
3. **`native:` (optional): running without a container:** the provider that lists
   versions and downloads (papermc, mojang, fabric, forge, neoforge, purpur, velocity,
   bedrock, steamcmd, terraria, …), platforms and the start command per OS, the Java
   version, files to keep and to make executable, the Steam app.

Templates use Pterodactyl's names in both modes (`{{SERVER_PORT}}`, `{{SERVER_MEMORY}}`,
`{{SERVER_IP}}` and the egg's variables); native adds `{{server_dir}}`. A JSON Schema
generated from the Rust types is referenced from each file, so editors validate and
complete eggs.

Why YAML folders: Pterodactyl's fields stay recognisable, scripts are real files that
can be linted and tested, diffs are readable, and the Pterodactyl world already uses JSON
and YAML (TOML would be ours alone). Considered: Pterodactyl JSON plus a sidecar (two
formats, escaped scripts), one YAML file (scripts can't be linted), TOML folders.

### Recipes merge into eggs
The 16 built-in recipes become eggs: their native part moves into the matching egg's
`native:` block (eggs with no container part, like Custom Java, have `native:` alone).
`recipes/` goes; presets become `presets/*.yaml`, naming eggs by id (`minecraft/paper`).
Internally an egg compiles to one `ServerType` with the runtimes it supports.

### Import and export
- **Import:** Pterodactyl `PTDL_v1` and `PTDL_v2` JSON, Pelican's eggs, `egg.yaml`, a
  folder, or a URL to one of those (bulk import from a repository folder comes in 1.1). Raptr's settings
  ride in an `x-raptr` key. What can't be translated is listed, never dropped silently.
  The old `RPTR_v1` JSON is not read: every egg using it is converted.
- **Export:** `PTDL_v2` JSON that imports into Pterodactyl or Pelican unchanged, with
  `x-raptr` carrying `raptr:` and `native:` (or `--plain` without it).
- Imported eggs live in `<data>/eggs/<id>/` in the same folder format.

## Decision: runtimes

A server runs **on this computer** (native) or **in a container**. When an egg supports
both, "Run in" under Advanced offers Automatic (native when possible), On this computer,
or In a container; an app setting, "Prefer containers", changes what Automatic picks.
In a container, an egg runs the Pterodactyl way (its `install.sh` in `raptr-installers`,
then its yolk), so it behaves as it would on a panel and exports cleanly. Moving an
existing server between the two comes later.

**Container engines:** everything that speaks the Docker Engine API, through one
backend (bollard):

| Engine | macOS | Windows | Linux |
|---|---|---|---|
| Docker Desktop | ✓ | ✓ | ✓ |
| Docker Engine | | via WSL 2 | ✓ |
| OrbStack | ✓ | | |
| Colima | ✓ | | ✓ |
| Rancher Desktop (moby) | ✓ | ✓ | ✓ |
| Podman (rootless or rootful; Podman machine on macOS/Windows) | ✓ | ✓ | ✓ |

Raptr finds them by `DOCKER_HOST`, the current Docker context, and each engine's usual
socket or named pipe. When several answer, Settings → Containers picks one (Automatic
prefers OrbStack, then Docker Desktop, Colima, Rancher Desktop and Podman on macOS;
Docker Engine, then Podman on Linux; Docker Desktop, then Podman and Rancher Desktop on
Windows). With none installed, Raptr suggests one per OS: OrbStack or Podman Desktop on
macOS, Docker Desktop or Podman Desktop on Windows, Podman or Docker Engine from the
package manager on Linux.

Podman needs care the others don't: rootless containers map the server's files to the
user (`userns=keep-id`), volumes get SELinux labels where SELinux is on, and Raptr (not
the engine) restarts servers. Each engine runs the yolks' smoke test in CI where a runner
has it (Docker, Podman on Linux).

**Not now (watch list):** Apple's `container` (macOS 26; a lightweight VM per container,
no Docker API), containerd through nerdctl (Rancher Desktop's containerd mode, Finch),
and sandboxing native servers on Linux (bubblewrap). Each would be its own backend when
there's demand.

## Naming
The engine crate stays `raptr-core` ("the engine" in docs): it's the Wings equivalent
([0006](0006-naming.md)), but it isn't Wings, and the name shouldn't suggest it works
with Pterodactyl's Panel.
