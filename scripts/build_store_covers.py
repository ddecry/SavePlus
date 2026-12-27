#!/usr/bin/env python3
"""Builds the candidates for assets/data/store-covers.txt: games not on Steam and their Microsoft Store code.

Usage:
    python3 scripts/build_store_covers.py assets/data/saves.json.gz candidates.txt

Only games with the same name as in the store are included. Different games can share a name, so check the
year and studio of the candidates before copying them to assets/data/store-covers.txt.
"""
import concurrent.futures
import gzip
import json
import re
import sys
import time
import urllib.parse
import urllib.request

LOJA = "https://displaycatalog.mp.microsoft.com/v7.0/"
SOBRAS = re.compile(r"[™®©]|\s[-–—]\s(windows( edition)?|pc)$|\s(pc|for windows( 10)?|\(pc\)|\(windows\))$", re.I)


def chave(nome):
    return "".join(c for c in nome if c.isalnum()).lower()


def pedir(caminho, **campos):
    campos = {"market": "US", "languages": "en-us", **campos}
    for espera in (1, 4, 10, None):
        try:
            with urllib.request.urlopen(f"{LOJA}{caminho}?{urllib.parse.urlencode(campos)}", timeout=20) as r:
                return json.load(r)
        except OSError:
            if espera is None:
                raise
            time.sleep(espera)


def procurar(nome):
    achados = pedir("productFamilies/autosuggest", query=nome, productFamilyNames="Games")
    time.sleep(0.15)
    for familia in achados.get("Results") or []:
        for p in familia.get("Products") or []:
            if chave(SOBRAS.sub("", p.get("Title") or "")) == chave(nome):
                return nome, p["ProductId"]
    return None


def ficha(codigo):
    """Year, studio and whether there is a poster."""
    p = pedir("products", bigIds=codigo)["Products"][0]
    texto = p["LocalizedProperties"][0]
    ano = (p["MarketProperties"][0].get("OriginalReleaseDate") or "")[:4]
    poster = any(i["ImagePurpose"] == "Poster" for i in texto.get("Images") or [])
    return ano, texto.get("DeveloperName") or texto.get("PublisherName") or "", poster


def main(base, saida):
    with gzip.open(base) as f:
        nomes = [j[0] for j in json.load(f) if not j[1] and chave(j[0])]
    with concurrent.futures.ThreadPoolExecutor(4) as fila:
        achados = [a for a in fila.map(procurar, nomes) if a]
        fichas = list(fila.map(lambda a: ficha(a[1]), achados))
    with open(saida, "w", encoding="utf-8") as f:
        for (nome, codigo), (ano, estudio, poster) in zip(achados, fichas):
            if poster:
                f.write(f"{nome} | {codigo} | {ano} | {estudio}\n")
    print(f"{len(nomes)} not on Steam, {len(achados)} with the same name, {sum(p for *_, p in fichas)} with a poster")


if __name__ == "__main__":
    main(*sys.argv[1:])
