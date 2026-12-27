#!/usr/bin/env python3
"""Builds assets/data/switch.txt.gz: the number of each Switch game, its name, its
Steam number and where its cover is on GameTDB, when there is one.

Usage:
    python3 scripts/build_switch.py switchtdb.xml assets/data/switch.txt.gz

The numbers and names come from Wikidata (CC0), from the "Nintendo Switch title ID" property. switchtdb.xml is the list
that GameTDB offers for download (https://www.gametdb.com/Main/Downloads), and only the cover code is taken from it. It
brings no games, keys or images.
"""
import gzip
import json
import re
import sys
import urllib.parse
import urllib.request
import xml.etree.ElementTree

PERGUNTA = """SELECT ?id ?nome ?steam WHERE {
  ?jogo wdt:P11072 ?id; rdfs:label ?nome. FILTER(LANG(?nome) = "en")
  OPTIONAL { ?jogo wdt:P1733 ?steam }
}"""
# Checked on Nintendo's page, https://ec.nintendo.com/apps/<number>/US, and still missing from Wikidata.
A_MAIS = {"010051f0207b2000": ("Tomodachi Life: Living the Dream", "")}

endereco = "https://query.wikidata.org/sparql?" + urllib.parse.urlencode({"query": PERGUNTA})
pedido = urllib.request.Request(
    endereco, headers={"Accept": "application/sparql-results+json", "User-Agent": "saveplus-scripts/1.0"}
)
with urllib.request.urlopen(pedido, timeout=90) as resposta:
    linhas = json.load(resposta)["results"]["bindings"]
jogos = {}
for linha in linhas:
    numero, nome = linha["id"]["value"].lower(), " ".join(linha["nome"]["value"].split())
    steam = linha.get("steam", {}).get("value", "")
    if re.fullmatch("[0-9a-f]{16}", numero) and "|" not in nome:
        jogos[numero] = min(jogos.get(numero, (nome, steam)), (nome, steam), key=lambda j: (not j[1], j))
jogos |= A_MAIS


def chave(nome):
    return "".join(letra for letra in nome.lower() if letra.isalnum())


def ordem(jogo):
    """Prefers the box sold everywhere, then the ones from the United States, Europe and Japan."""
    regioes = (jogo.findtext("region") or "").split(",")
    melhor = min((["ALL", "USA", "EUR", "JPN"].index(r) for r in regioes if r in ("ALL", "USA", "EUR", "JPN")), default=9)
    return melhor, jogo.findtext("type") != "Switch", jogo.findtext("id")


capas = {}
for jogo in sorted(xml.etree.ElementTree.parse(sys.argv[1]).getroot().findall("game"), key=ordem):
    lingua = {0: "US", 1: "US", 2: "EN", 3: "JA"}.get(ordem(jogo)[0])
    for local in jogo.findall("locale"):
        if lingua and local.get("lang") == "EN" and local.findtext("title"):
            capas.setdefault(chave(local.findtext("title")), f"{lingua}/{jogo.findtext('id')}")
texto = "".join(
    f"{numero}|{nome}|{steam}|{capas.get(chave(nome), '')}\n" for numero, (nome, steam) in sorted(jogos.items())
)
with open(sys.argv[2], "wb") as saida:
    saida.write(gzip.compress(texto.encode(), 9, mtime=0))
print(len(jogos), "games,", sum(chave(nome) in capas for nome, _ in jogos.values()), "with a cover")
