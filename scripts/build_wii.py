#!/usr/bin/env python3
"""Builds assets/data/wii.txt.gz: the 4 characters of the disc code of each Wii game,
its English name and where its cover is on GameTDB.

Usage:
    python3 scripts/build_wii.py wiitdb.xml assets/data/wii.txt.gz
"""
import gzip
import re
import sys
import xml.etree.ElementTree as ET


def lingua_da_regiao(regiao, codigo):
    if regiao in ("NTSC-U", "ALL"):
        return "US"
    if regiao == "PAL":
        return "EN"
    if regiao == "NTSC-J":
        return "JA"
    if len(codigo) >= 4:
        return {"E": "US", "P": "EN", "J": "JA"}.get(codigo[3], "US")
    return "US"


def prioridade(jogo):
    regiao = jogo.findtext("region") or ""
    ordem = {"NTSC-U": 0, "ALL": 1, "PAL": 2, "NTSC-J": 3}.get(regiao, 9)
    return ordem, jogo.findtext("id") or ""


raiz = ET.parse(sys.argv[1]).getroot()
jogos = {}
for jogo in sorted(raiz.findall("game"), key=prioridade):
    codigo = (jogo.findtext("id") or "").strip().upper()
    if not re.fullmatch(r"[A-Z0-9]{4,6}", codigo):
        continue
    tipo = (jogo.findtext("type") or "").strip()
    if tipo == "GameCube":
        continue
    prefixo = codigo[:4]
    if prefixo in jogos:
        continue
    titulo = None
    for loc in jogo.findall("locale"):
        if loc.get("lang") == "EN" and loc.findtext("title"):
            titulo = loc.findtext("title").strip()
            break
    if not titulo:
        for loc in jogo.findall("locale"):
            if loc.findtext("title"):
                titulo = loc.findtext("title").strip()
                break
    if not titulo:
        continue
    titulo = " ".join(titulo.split()).replace("|", "-")
    lingua = lingua_da_regiao(jogo.findtext("region") or "", codigo)
    jogos[prefixo] = (titulo, f"{lingua}/{codigo}")

texto = "".join(f"{prefixo}|{nome}|{capa}\n" for prefixo, (nome, capa) in sorted(jogos.items()))
with open(sys.argv[2], "wb") as saida:
    saida.write(gzip.compress(texto.encode(), 9, mtime=0))
print(len(jogos), "Wii games")
