#!/usr/bin/env python3
"""Builds assets/data/console-covers.txt: games with no cover on Steam or the Microsoft Store that are on GameTDB.

Usage:
    python3 scripts/build_console_covers.py folder-with-the-gametdb-zips assets/data/console-covers.txt

The XML files come from https://www.gametdb.com/Main/Downloads (wiiutdb.zip, 3dstdb.zip, ps3tdb.zip, wiitdb.zip,
dstdb.zip) and assets/data/switch.txt.gz. Only the cover code is taken from them; no games, keys or images.
"""
import gzip
import json
import os
import re
import sys
import xml.etree.ElementTree as ET
import zipfile

BASE = "assets/data/saves.json.gz"
LOJAS = "assets/data/store-covers.txt"
SWITCH = "assets/data/switch.txt.gz"

ORDEM = [("wiiutdb", "wiiu"), ("3dstdb", "3ds"), ("ps3tdb", "ps3"), ("wiitdb", "wii"), ("dstdb", "ds")]
REGIOES = {"ALL": 0, "USA": 1, "NTSC-U": 1, "EUR": 2, "PAL": 2, "JPN": 3, "NTSC-J": 3}
LINGUAS = {0: "US", 1: "US", 2: "EN", 3: "JA"}
PARENTESES = re.compile(r"\s*\([^)]*\)\s*$")


def chave(nome):
    return "".join(c for c in nome.lower() if c.isalnum())


def carregar_gametdb(pasta):
    capas = {}
    with gzip.open(SWITCH, "rt", encoding="utf-8") as f:
        for linha in f:
            partes = linha.rstrip("\n").split("|")
            if len(partes) == 4 and partes[3]:
                capas.setdefault(chave(partes[1]), f"switch/{partes[3]}")
    for zip_nome, console in ORDEM:
        caminho = os.path.join(pasta, f"{zip_nome}.zip")
        if not os.path.isfile(caminho) or os.path.getsize(caminho) < 1000:
            continue
        with zipfile.ZipFile(caminho) as zf:
            xml_nome = next(n for n in zf.namelist() if n.endswith(".xml"))
            raiz = ET.fromstring(zf.read(xml_nome))

        def prioridade(g):
            regs = [r.strip() for r in (g.findtext("region") or "").split(",")]
            melhor = min((REGIOES[r] for r in regs if r in REGIOES), default=9)
            tipo = g.findtext("type") or ""
            return melhor, 1 if tipo.startswith("VC") else 0, g.findtext("id") or ""

        for jogo in sorted(raiz.findall("game"), key=prioridade):
            lingua = LINGUAS.get(prioridade(jogo)[0])
            codigo = jogo.findtext("id")
            if not lingua or not codigo:
                continue
            for local in jogo.findall("locale"):
                if local.get("lang") == "EN" and local.findtext("title"):
                    k = chave(local.findtext("title"))
                    if k and k not in capas:
                        capas[k] = f"{console}/{lingua}/{codigo}"
    return capas


def main(pasta, saida):
    with open(LOJAS, encoding="utf-8") as f:
        lojas = {l.split(" | ")[0] for l in f if l.strip() and not l.startswith("#")}
    with gzip.open(BASE, "rt", encoding="utf-8") as f:
        sem_capa = [r[0] for r in json.load(f) if not r[1] and r[0] not in lojas and chave(r[0])]

    capas = carregar_gametdb(pasta)
    achados = []
    for nome in sem_capa:
        lugar = capas.get(chave(nome))
        if not lugar:
            limpo = PARENTESES.sub("", nome).strip()
            if limpo != nome and chave(limpo):
                lugar = capas.get(chave(limpo))
                if not lugar:
                    for suf in (" 3D", " HD"):
                        lugar = capas.get(chave(limpo + suf))
                        if lugar:
                            break
        if lugar:
            achados.append((nome, lugar))
    achados.sort(key=lambda c: c[0].lower())

    with open(saida, "w", encoding="utf-8") as f:
        f.write("# Name in the database | place of the cover on GameTDB. Built by scripts/build_console_covers.py.\n")
        for nome, lugar in achados:
            f.write(f"{nome} | {lugar}\n")
    print(f"{len(sem_capa)} without a cover, {len(achados)} found on GameTDB")


if __name__ == "__main__":
    main(*sys.argv[1:])
