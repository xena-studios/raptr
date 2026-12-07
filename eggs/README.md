# Eggs

Raptr's eggs: the games and apps in the server library that run in Docker. Each `<category>/<name>/` has
the egg (`egg-<name>.json`, Pterodactyl's format, so any Pterodactyl or Pelican egg can
join), Raptr's settings for it (`raptr.yaml`: CPU types, players, add-ons, backup hooks,
tests, credits and licence) and its icon (96 px PNG).

The engine packs this folder into the binary at build time (`crates/raptr-core/build.rs`).
The containers the eggs run in come from [`yolks/`](../yolks). How to add or change an
entry: [CONTRIBUTING.md](../CONTRIBUTING.md#the-server-library).
