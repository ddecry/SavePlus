#!/usr/bin/env python3
"""Collects the licenses of everything inside the app, to go with each package.

Reads the libraries of `Cargo.lock` that end up in the program and copies the license text that each one brings.

Usage:
    python3 scripts/collect_licenses.py output-folder
"""
import json
import pathlib
import shutil
import subprocess
import sys

RAIZ = pathlib.Path(__file__).resolve().parent.parent
SISTEMAS = ["aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"]


def bibliotecas():
    """The ones that end up in the program on some system. Test and build ones are left out."""
    comando = ["cargo", "metadata", "--locked", "--format-version", "1"]
    for sistema in SISTEMAS:
        comando += ["--filter-platform", sistema]
    dados = json.loads(subprocess.run(comando, cwd=RAIZ, check=True, stdout=subprocess.PIPE).stdout)
    nos = {n["id"]: n for n in dados["resolve"]["nodes"]}
    vistas, fila = set(), [dados["resolve"]["root"]]
    while fila:
        atual = fila.pop()
        if atual in vistas:
            continue
        vistas.add(atual)
        for dep in nos[atual]["deps"]:
            if any(t["kind"] is None for t in dep["dep_kinds"]):
                fila.append(dep["pkg"])
    vistas.discard(dados["resolve"]["root"])
    return sorted((p for p in dados["packages"] if p["id"] in vistas), key=lambda p: (p["name"], p["version"]))


def textos(pacote):
    pasta = pathlib.Path(pacote["manifest_path"]).parent
    nomes = ("license", "licence", "copying", "unlicense", "notice")
    achados = [f for f in sorted(pasta.iterdir()) if f.is_file() and f.name.lower().startswith(nomes)]
    return [f.read_text("utf-8", "replace").strip() for f in achados]


def main():
    saida = pathlib.Path(sys.argv[1])
    saida.mkdir(parents=True, exist_ok=True)
    shutil.copy(RAIZ / "LICENSE", saida / "SavePlus-LICENSE.txt")
    for arquivo in (RAIZ / "assets/licenses").glob("*.txt"):
        shutil.copy(arquivo, saida / arquivo.name)
    pacotes = bibliotecas()
    linhas = ["Third-party Rust libraries included in SavePlus.", ""]
    por_texto = {}
    for p in pacotes:
        nome = f"{p['name']} {p['version']}"
        linhas.append(f"{nome}: {p.get('license') or 'see its license file'}. {p.get('repository') or ''}".rstrip())
        for texto in textos(p):
            por_texto.setdefault(texto, []).append(nome)
    for texto, nomes in por_texto.items():
        linhas += ["", "=" * 80, ", ".join(nomes), "=" * 80, "", texto]
    (saida / "Rust-libraries.txt").write_text("\n".join(linhas) + "\n", "utf-8")
    print(f"{len(pacotes)} libraries, {len(por_texto)} license texts")


main()
