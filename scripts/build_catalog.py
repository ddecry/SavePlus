#!/usr/bin/env python3
"""Builds the catalog of story games.

Sources:
    - github.com/leinstay/steamdb (GPL-3.0), the steamdb.min.json.gz file of its latest version
    - assets/data/saves.json.gz, with the save locations (see build_saves.py)
    - the Steam store API, for the address of the cover and background of each game

Usage:
    curl -L -O https://github.com/leinstay/steamdb/releases/latest/download/steamdb.min.json.gz
    python3 scripts/build_catalog.py steamdb.min.json.gz story-catalog.json assets/data/catalog.json.gz

Only image addresses are included. The images belong to the developers and stay on Steam's server.
"""
import datetime
import gzip
import json
import re
import sys
import time
import urllib.parse
import urllib.request
from pathlib import Path

API = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/"
IMAGENS = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/"
LOTE = 100
ADULTO = {"Hentai", "NSFW"}
# Steam descriptor 3: adult only sexual content.
DESCRITOR_ADULTO = 3
GENEROS = {
    "RPG": ("RPG", "Action RPG", "JRPG", "CRPG", "Party-Based RPG", "Role-playing"),
    "Ação": ("Action", "Shooter", "FPS", "Hack and Slash", "Souls-like"),
    "Aventura": ("Adventure", "Action-Adventure", "Exploration"),
    "Terror": ("Horror", "Psychological Horror", "Survival Horror"),
    "Novela visual": ("Visual Novel", "Interactive Fiction", "Dating Sim"),
    "Mistério": ("Mystery", "Detective", "Investigation"),
    "Fantasia": ("Fantasy", "Dark Fantasy", "Magic"),
    "Ficção científica": ("Sci-fi", "Cyberpunk", "Space", "Futuristic"),
    "Quebra-cabeça": ("Puzzle", "Point & Click", "Hidden Object"),
    "Plataforma": ("Platformer", "Metroidvania", "2D Platformer", "3D Platformer"),
    "Mundo aberto": ("Open World",),
    "Estratégia": ("Strategy", "Turn-Based Strategy", "Turn-Based Tactics", "Tactical RPG"),
}


def limpar(nome):
    return re.sub(r"\s+", " ", re.sub(r"[™®©]", "", nome)).strip()


def pedir_imagens(ids):
    pedido = {
        "ids": [{"appid": i} for i in ids],
        "context": {"language": "english", "country_code": "US"},
        "data_request": {"include_assets": True},
    }
    url = API + "?" + urllib.parse.urlencode({"input_json": json.dumps(pedido)})
    for tentativa in range(5):
        try:
            with urllib.request.urlopen(url, timeout=40) as r:
                return json.load(r)["response"].get("store_items", [])
        except OSError:
            if tentativa == 4:
                raise
            time.sleep(2**tentativa)


def main(entrada, saida_site, saida_app):
    with gzip.open(entrada) as f:
        dados = json.load(f)
    if isinstance(dados, dict):
        dados = next(v for v in dados.values() if isinstance(v, list))
    jogos = [
        d
        for d in dados
        if d["steam_appid"] and "Story Rich" in (d["tags"] or []) and not ADULTO & set(d["tags"])
    ]
    jogos.sort(key=lambda d: (-(d["steam_reviews_count"] or 0), d["steam_appid"]))

    imagens = {}
    for i in range(0, len(jogos), LOTE):
        for item in pedir_imagens([d["steam_appid"] for d in jogos[i : i + LOTE]]):
            imagens[item["id"]] = item
        print(f"\rcovers: {len(imagens)}/{len(jogos)}", end="", file=sys.stderr)
        time.sleep(0.2)
    print(file=sys.stderr)

    base = Path(__file__).parent.parent / "assets/data/saves.json.gz"
    with gzip.open(base) as f:
        saves = {j[1]: j for j in json.load(f) if j[1]}

    site, app = [], []
    for d in jogos:
        item = imagens.get(d["steam_appid"], {})
        if DESCRITOR_ADULTO in item.get("content_descriptorids", []):
            continue
        assets = item.get("assets", {})
        id_steam = d["steam_appid"]
        relativo = {k: assets.get(k, "") for k in ("library_capsule", "library_hero", "header")}
        if not relativo["header"]:
            achado = re.search(r"/apps/\d+/([^?]+)", d["image"] or "")
            relativo["header"] = achado.group(1) if achado else ""
        endereco = {k: f"{IMAGENS}{id_steam}/{v}" if v else None for k, v in relativo.items()}
        tags = set(d["tags"])
        generos = [g for g, nomes in GENEROS.items() if tags & set(nomes)]
        save = saves.get(id_steam)
        ano = int(d["release_date"][:4]) if d["release_date"] else None
        horas = d["hltb_main_hours"]
        nome = limpar(d["name"])
        estudio = limpar((d["developers"] or [""])[0])
        site.append(
            {
                "steam": id_steam,
                "nome": nome,
                "ano": ano,
                "estudio": estudio or None,
                "nota": d["steam_reviews_percent"],
                "avaliacoes": d["steam_reviews_count"] or 0,
                "horas_historia": horas,
                "generos": generos,
                "plataformas": d["platforms"],
                "capa": endereco["library_capsule"],
                "capa_larga": endereco["header"],
                "fundo": endereco["library_hero"],
                "saves": {"windows": save[3] if save else [], "mac": save[5] if save else []},
            }
        )
        app.append([id_steam, nome, relativo["library_capsule"], relativo["library_hero"], relativo["header"]])
    cabecalho = {
        "gerado_em": datetime.date.today().isoformat(),
        "fontes": [
            "https://github.com/leinstay/steamdb (GPL-3.0)",
            "https://github.com/mtkennerly/ludusavi-manifest (MIT)",
            "https://store.steampowered.com",
        ],
    }
    with open(saida_site, "w", encoding="utf-8") as f:
        json.dump({**cabecalho, "jogos": site}, f, ensure_ascii=False, separators=(",", ":"))
    compacto = json.dumps({"jogos": app}, ensure_ascii=False, separators=(",", ":"))
    Path(saida_app).write_bytes(gzip.compress(compacto.encode("utf-8"), 9, mtime=0))
    com = lambda f: sum(1 for j in site if f(j))
    print(
        f"{len(site)} games, {com(lambda j: j['capa'])} with a cover, {com(lambda j: j['fundo'])} with a background, "
        f"{com(lambda j: j['capa_larga'])} with a wide cover, {com(lambda j: j['saves']['windows'])} with saves on Windows, "
        f"{com(lambda j: j['saves']['mac'])} with saves on Mac"
    )


if __name__ == "__main__":
    main(*sys.argv[1:4])
