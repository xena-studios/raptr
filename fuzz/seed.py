#!/usr/bin/env python3
"""Fills fuzz/corpus/<target>/ with seeds from the library, the recipes and test fixtures.

Run from anywhere: `python3 fuzz/seed.py`. The corpus folders aren't committed; libFuzzer
adds what it finds to them.
"""

import glob
import hashlib
import json
import os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CORPUS = os.path.join(ROOT, "fuzz", "corpus")

# Small files in each format, for the config writers to edit.
SAMPLES = {
    "properties": [
        "#Minecraft server properties\nmotd=A Minecraft Server\nserver-port=25565\nonline-mode=true\n",
        "! comment\nkey : value\nempty=\n",
    ],
    "ini": [
        "[Server]\nPort=7777\nName = \"My server\"\n\n[Game]\n; comment\nMaxPlayers=8\n",
        "Port=1\r\n[A]\r\nB=2\r\n",
        "[/Script/Engine.GameSession]\nMaxPlayers=16\n",
    ],
    "json": [
        '{\n  "name": "server",\n  "port": 8080,\n  "online": true,\n  "list": [{"host": "a"}]\n}\n',
        "[]",
        "{}",
    ],
    "yaml": [
        "server:\n  port: 25577\n  motd: hi\nlisteners:\n  - host: 0.0.0.0:25577\n    query_port: 25577\n",
        "a: 1\n# comment\nb: [1, 2]\n",
    ],
    "xml": [
        '<?xml version="1.0"?>\n<Settings>\n  <Port>7777</Port>\n  <Name>x</Name>\n</Settings>\n',
        "<a><b c=\"1\"/><!-- c --><d><![CDATA[x]]></d></a>",
    ],
}

# What each config writer target reads: `KEY=VALUE` lines, NUL, the file.
CONFIG_TARGETS = ["properties", "ini", "json", "yaml", "xml"]


def put(target, data):
    if isinstance(data, str):
        data = data.encode()
    folder = os.path.join(CORPUS, target)
    os.makedirs(folder, exist_ok=True)
    name = hashlib.sha1(data).hexdigest()
    with open(os.path.join(folder, name), "wb") as f:
        f.write(data)


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def egg_config_files(egg):
    files = (egg.get("config") or {}).get("files")
    if isinstance(files, str):
        try:
            files = json.loads(files)
        except ValueError:
            return {}
    return files if isinstance(files, dict) else {}


def main():
    eggs = sorted(glob.glob(os.path.join(ROOT, "eggs", "**", "*.json"), recursive=True))
    rules = {fmt: set() for fmt in CONFIG_TARGETS}
    for path in eggs:
        text = read(path)
        put("egg", text)
        yaml = os.path.join(os.path.dirname(path), "raptr.yaml")
        if os.path.exists(yaml):
            put("egg", text + "\0" + read(yaml))
        for rule in egg_config_files(json.loads(text)).values():
            if not isinstance(rule, dict):
                continue
            parser = rule.get("parser")
            find = rule.get("find")
            if parser in rules and isinstance(find, dict):
                lines = "".join(f"{k}={v}\n" for k, v in find.items() if isinstance(v, str))
                rules[parser].add(lines)

    for path in sorted(glob.glob(os.path.join(ROOT, "recipes", "**", "*.toml"), recursive=True)):
        put("recipe", read(path))

    for fmt in CONFIG_TARGETS:
        for sample in SAMPLES[fmt]:
            put(f"config_{fmt}", sample)
            for lines in sorted(rules[fmt])[:40]:
                put(f"config_{fmt}", lines + "\0" + sample)
            put(f"config_{fmt}", "\0" + sample)
        for lines in sorted(rules[fmt]):
            put(f"config_{fmt}", lines + "\0")
    for fixture in glob.glob(os.path.join(ROOT, "crates", "**", "fixtures", "*.xml"), recursive=True):
        put("config_xml", "a.b=1\0" + read(fixture))

    for line in [
        '{"jsonrpc":"2.0","id":1,"method":"hello","params":{"token":"x"}}',
        '{"jsonrpc":"2.0","id":2,"method":"start","params":{"id":"my-smp"}}',
        '{"jsonrpc":"2.0","id":"a","method":"delete_server","params":{"id":"s","confirm":true}}',
        '{"jsonrpc":"2.0","id":3,"method":"list_servers"}',
        '{"jsonrpc":"2.0","id":4,"method":"write_file","params":{"id":"s","path":"a.txt","text":"hi"}}',
        '{"id":null,"method":5,"params":[]}',
        "not json",
    ]:
        put("control_request", line + "\n")

    for names in [
        "world/level.dat\nworld/region/r.0.0.mca",
        "../evil\n./a/../b\n/etc/passwd",
        "a/b\\c\nC:\\x\nlink->../../outside\nlink/x",
        "mods/a.jar\nconfig/../../x\noverrides/server.properties",
        "raptr.toml\n.\n..\n",
    ]:
        put("archive_paths", names)


if __name__ == "__main__":
    main()
