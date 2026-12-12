// A small, realistic slice of the egg library for the fake engine.
import type { EggsSearchResult } from "../gen/protocol";

type Entry = EggsSearchResult["entries"][number];
type Setting = Entry["variables"][number];

const memory: Setting = {
  key: "MEMORY",
  label: "Memory (MB)",
  default: "2048",
  kind: "number",
  advanced: true,
  min: 256,
  max: 65536,
  help: "2048 is plenty for a few friends; modpacks want 4096 or more.",
};
const port = (value: string): Setting => ({
  key: "PORT",
  label: "Port",
  default: value,
  kind: "port",
  advanced: true,
  help: "Players join on this port.",
});
const eula = { title: "Minecraft End User License Agreement", url: "https://aka.ms/MinecraftEULA" };

function minecraft(name: string, egg: string, description: string): Entry {
  return {
    egg,
    name,
    description,
    category: "minecraft",
    runs: ["native", "container"],
    can_run: true,
    has_versions: true,
    eula,
    variables: [
      memory,
      port("25565"),
      {
        key: "MOTD",
        label: "Description",
        default: "A Minecraft server",
        help: null,
        kind: "text",
      },
    ],
  };
}

export const CATALOG: Entry[] = [
  minecraft(
    "Paper",
    "minecraft/paper",
    "Paper, the fast Minecraft Java server that runs Bukkit and Spigot plugins.",
  ),
  minecraft("Fabric", "minecraft/fabric", "The lightweight mod loader for Minecraft Java."),
  minecraft("Vanilla", "minecraft/vanilla", "Mojang's own Minecraft Java server."),
  minecraft("Forge", "minecraft/forge", "The classic mod loader, for the biggest modpacks."),
  {
    egg: "standalone/terraria",
    name: "Terraria",
    description: "The official Terraria server. Makes a world the first time it starts.",
    category: "games",
    runs: ["native", "container"],
    can_run: true,
    has_versions: true,
    eula: null,
    variables: [
      { key: "WORLD", label: "World name", default: "World", help: null, kind: "text" },
      port("7777"),
    ],
  },
  {
    egg: "steam/valheim",
    name: "Valheim",
    description: "The Viking survival game for up to 10 players.",
    category: "games",
    runs: ["container"],
    can_run: true,
    note: "Runs under emulation (slower).",
    has_versions: false,
    eula: null,
    variables: [
      {
        key: "SERVER_NAME",
        label: "Server name",
        default: "My Valheim server",
        help: null,
        kind: "text",
      },
      {
        key: "PASSWORD",
        label: "Password",
        default: "",
        help: "At least 5 characters.",
        required: true,
        kind: "text",
      },
      {
        key: "PUBLIC",
        label: "List publicly",
        default: "1",
        help: "Show it in the game's server list.",
        options: ["1", "0"],
        kind: "text",
      },
    ],
  },
  {
    egg: "steam/palworld",
    name: "Palworld",
    description: "Catch, build and survive with up to 32 players.",
    category: "games",
    runs: ["container"],
    can_run: true,
    has_versions: false,
    eula: null,
    variables: [port("8211")],
  },
  {
    egg: "voice/teamspeak",
    name: "TeamSpeak 3",
    description: "Voice chat for gaming groups.",
    category: "voice",
    runs: ["container"],
    can_run: true,
    has_versions: false,
    eula: null,
    variables: [port("9987")],
  },
  {
    egg: "software/uptime-kuma",
    name: "Uptime Kuma",
    description: "A self-hosted monitoring tool with a friendly dashboard.",
    category: "apps",
    runs: ["container"],
    can_run: true,
    has_versions: false,
    eula: null,
    variables: [port("3001")],
  },
];
