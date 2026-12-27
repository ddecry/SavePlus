#!/usr/bin/env python3
"""Builds assets/data/registry-keys.txt.gz with the HKCU save keys of the Ludusavi manifest (MIT license).

Usage:
    python3 scripts/build_registry_keys.py manifest.yaml assets/data/registry-keys.txt.gz

Each line: Game name|Software\\Studio\\Game|Software\\OtherKey
Only keys in HKEY_CURRENT_USER (HKCU) with the `save` tag (or no tags) that apply to Windows are included.
"""
import gzip
import json
import sys


def desaspar(texto: str) -> str:
    texto = texto.strip()
    if len(texto) >= 2 and texto[0] == '"' and texto[-1] == '"':
        try:
            return json.loads(texto)
        except Exception:
            return texto[1:-1]
    if len(texto) >= 2 and texto[0] == "'" and texto[-1] == "'":
        return texto[1:-1].replace("''", "'")
    return texto


def main(entrada: str, saida: str) -> None:
    jogos: dict[str, list[str]] = {}
    jogo_atual = None
    eh_alias = False
    em_registry = False
    chave_atual = None
    tags: list[str] = []
    oses: list[str | None] = []
    em_tags = False
    em_when = False

    def fechar_chave() -> None:
        nonlocal chave_atual, tags, oses
        if jogo_atual and not eh_alias and chave_atual:
            eh_save = (not tags) or ("save" in tags)
            vale_win = (not oses) or any(o in (None, "windows") for o in oses)
            if eh_save and vale_win and chave_atual.upper().startswith("HKEY_CURRENT_USER/"):
                sub = chave_atual[len("HKEY_CURRENT_USER/"):].replace("/", "\\").strip("\\")
                if sub and "|" not in sub and "\n" not in sub:
                    lista = jogos.setdefault(jogo_atual, [])
                    if sub not in lista:
                        lista.append(sub)
        chave_atual = None
        tags = []
        oses = []

    with open(entrada, encoding="utf-8") as f:
        for crua in f:
            linha = crua.rstrip("\r\n")
            if not linha or linha.lstrip().startswith("#"):
                continue
            indent = len(linha) - len(linha.lstrip(" "))
            conteudo = linha[indent:]

            if indent == 0:
                fechar_chave()
                em_registry = False
                em_tags = False
                em_when = False
                eh_alias = False
                if conteudo.endswith(":"):
                    jogo_atual = desaspar(conteudo[:-1])
                else:
                    jogo_atual = None
                continue

            if indent == 2:
                fechar_chave()
                em_tags = False
                em_when = False
                if conteudo.startswith("alias:"):
                    eh_alias = True
                em_registry = conteudo == "registry:"
                continue

            if not em_registry:
                continue

            if indent == 4:
                fechar_chave()
                em_tags = False
                em_when = False
                if ":" in conteudo:
                    # `HKEY_CURRENT_USER/...:` ou `"HKEY_CURRENT_USER/...: ...": {}`
                    chave_raw = conteudo.rsplit(":", 1)[0]
                    chave_atual = desaspar(chave_raw)
                continue

            if indent == 6 and chave_atual is not None:
                em_tags = conteudo == "tags:"
                em_when = conteudo == "when:"
                continue

            if indent >= 8 and chave_atual is not None:
                if em_tags and conteudo.startswith("- "):
                    tags.append(desaspar(conteudo[2:]))
                elif em_when:
                    if conteudo.startswith("- os:"):
                        oses.append(desaspar(conteudo[5:]))
                    elif conteudo.startswith("os:"):
                        oses.append(desaspar(conteudo[3:]))
                    elif conteudo.startswith("- "):
                        # a `when` item without an explicit `os:` applies to any system
                        oses.append(None)

    fechar_chave()

    linhas = []
    for nome in sorted(jogos, key=str.lower):
        if "|" in nome or "\n" in nome:
            continue
        chaves = sorted(jogos[nome])
        linhas.append(f"{nome}|{'|'.join(chaves)}")

    bruto = ("\n".join(linhas) + "\n").encode("utf-8")
    with open(saida, "wb") as f:
        f.write(gzip.compress(bruto, 9, mtime=0))
    total_chaves = sum(len(v) for v in jogos.values())
    print(f"{len(linhas)} games with HKCU save keys ({total_chaves} keys), {len(bruto)} bytes raw, {len(gzip.compress(bruto, 9, mtime=0))} bytes gz")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
