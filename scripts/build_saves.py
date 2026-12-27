#!/usr/bin/env python3
"""Builds assets/data/saves.json.gz from the Ludusavi manifest (MIT license).

Usage:
    curl -L -o manifest.yaml https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/data/data/manifest.yaml
    pip install pyyaml
    python3 scripts/build_saves.py manifest.yaml assets/data/saves.json.gz

Each game becomes a list: [name, steam_id, [install folders], [saves on Windows], uses_registry, [saves on Mac],
stores with cloud saves: 1 Steam, 2 Epic, 4 GOG, added up]
"""
import gzip
import json
import sys

import yaml

Loader = getattr(yaml, "CSafeLoader", yaml.SafeLoader)


def vale_em(regra, sistema):
    quando = (regra or {}).get("when")
    return not quando or any(q.get("os") in (None, sistema) for q in quando)


def eh_save(regra):
    tags = (regra or {}).get("tags") or []
    return not tags or "save" in tags


# Folders the list gives as saves, but that only have logs and data the game downloads again.
NAO_E_SAVE = {"<home>/AppData/LocalLow/SEGA/p5x_en"}

LOJAS = {"steam": 1, "epic": 2, "gog": 4}


def main(entrada, saida):
    with open(entrada, encoding="utf-8") as f:
        manifesto = yaml.load(f, Loader=Loader)
    jogos = []
    for nome, dados in manifesto.items():
        dados = dados or {}
        if "alias" in dados:
            continue
        windows, mac = (
            sorted(c for c, r in (dados.get("files") or {}).items() if vale_em(r, s) and eh_save(r) and c not in NAO_E_SAVE)
            for s in ("windows", "mac")
        )
        # A path with a Windows folder sometimes comes without naming the system.
        mac = [c for c in mac if not c.startswith("<win")]
        registro = any(
            vale_em(r, "windows") and eh_save(r) for r in (dados.get("registry") or {}).values()
        )
        steam = (dados.get("steam") or {}).get("id") or 0
        pastas = sorted(str(p) for p in (dados.get("installDir") or {}))
        lojas = sum(n for loja, n in LOJAS.items() if (dados.get("cloud") or {}).get(loja))
        jogos.append([str(nome), steam, pastas, windows, int(registro), mac, lojas])
    jogos.sort(key=lambda j: j[0].lower())
    bruto = json.dumps(jogos, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    with open(saida, "wb") as f:
        f.write(gzip.compress(bruto, 9, mtime=0))
    print(
        f"{len(jogos)} games, {sum(1 for j in jogos if j[3])} with a save folder on Windows, "
        f"{sum(1 for j in jogos if j[5])} on Mac, "
        f"{sum(1 for j in jogos if j[4] and not j[3])} only in the registry, {len(bruto)} bytes"
    )


if __name__ == "__main__":
    main(*sys.argv[1:3])
