---
title: Write or import an egg
description: Every game and app Raptr runs is an egg, the format Pterodactyl made popular. How to import a Pterodactyl or Pelican egg, export one for a panel, and write your own.
---

Every game and app in Raptr's [server library](/docs/library/) is an **egg**: what the
server is, which image it runs in, how to install it and how to start it. Raptr's eggs are
Pterodactyl's eggs written as YAML, so eggs from Pterodactyl and Pelican work in Raptr, and
Raptr's eggs work on a Pterodactyl or Pelican panel.

## Import an egg

In the app: **New server** → **Other ways to add…** → **Import an egg…**, and pick a
Pterodactyl or Pelican egg file (`.json` or `.yaml`), or paste a link to one. From a
terminal:

```sh
raptr egg import egg-something.json
raptr egg import https://example.com/egg-something.json
```

Raptr keeps everything the egg says. If a config file rule can't be applied (Pterodactyl
has a few Raptr doesn't), it tells you which, instead of dropping it silently. The egg then
appears in the library like any other, and runs in a container.

## Export an egg for a panel

```sh
raptr egg export minecraft/paper --out paper.json
```

The file is a Pterodactyl egg (`PTDL_v2`) that imports into Pterodactyl or Pelican as it is.
Raptr's own features ride along in an `x-raptr` key the panels ignore; add `--plain` to
leave it out.

## Write your own

An egg is a folder:

```
my-game/
  egg.yaml      the egg
  install.sh    the install script (optional)
  icon.png      96 px (optional)
```

`egg.yaml` holds Pterodactyl's fields (`docker_images`, `startup`, `config`, `scripts`,
`variables`, …) as YAML, plus a `raptr:` block for Raptr's features: which CPUs it runs on,
how to count players, where plugins and mods go, and what to send before a backup. With a
`native:` block, it can also run on your computer without a container. The full format,
with an example, is in
[eggs/README.md](https://github.com/xena-studios/raptr/blob/main/eggs/README.md).

Editors that understand YAML schemas (VS Code with the YAML extension, Zed) check and
complete `egg.yaml` as you type. Before sharing an egg:

```sh
raptr egg check my-game/    # parses it, compiles it, and lints install.sh
raptr egg import my-game/   # try it in Raptr
```

To add an egg to Raptr's own library, open a pull request that adds its folder under
`eggs/`; [CONTRIBUTING.md](https://github.com/xena-studios/raptr/blob/main/CONTRIBUTING.md)
has the details.
