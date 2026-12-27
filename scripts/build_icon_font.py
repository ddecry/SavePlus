#!/usr/bin/env python3
"""Adds the store and cloud logos, and the cloud icons, to assets/fonts/icons.ttf, so the app draws them as letters.

Usage: npm pack simple-icons@16.41.0, extract it, and run:
    python3 scripts/build_icon_font.py package/icons
Needs: pip install fonttools shapely

Steam, Epic, GOG, Dropbox, Discord and GitHub come from Simple Icons (CC0). Google and Google Drive can't change
color, so each part of them becomes a letter, and src/app/style.rs paints each one with the right color.
The cloud is drawn here, with the same stroke as the Phosphor icons.
Microsoft doesn't allow the OneDrive logo to be used without a license, so it isn't here.
"""
import pathlib
import re
import sys
from math import cos, radians, sin

from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path
from fontTools.ttLib import TTFont
from shapely.affinity import scale, translate
from shapely.geometry import LineString, Point, Polygon, box
from shapely.ops import unary_union

FONTE = pathlib.Path(__file__).parent.parent / "assets/fonts/icons.ttf"
UMA_COR = {0xF000: "steam", 0xF001: "epicgames", 0xF002: "gogdotcom", 0xF003: "dropbox", 0xF004: "discord", 0xF005: "github"}
# An 87.3 by 78 logo, in the order in which src/app/style.rs keeps the colors.
DRIVE = [
    "m6.6 66.85 3.85 6.65c.8 1.4 1.95 2.5 3.3 3.3l13.75-23.8h-27.5c0 1.55.4 3.1 1.2 4.5z",
    "m43.65 25-13.75-23.8c-1.35.8-2.5 1.9-3.3 3.3l-25.4 44a9.06 9.06 0 0 0 -1.2 4.5h27.5z",
    "m73.55 76.8c1.35-.8 2.5-1.9 3.3-3.3l1.6-2.75 7.65-13.25c.8-1.4 1.2-2.95 1.2-4.5h-27.502l5.852 11.5z",
    "m43.65 25 13.75-23.8c-1.35-.8-2.9-1.2-4.5-1.2h-18.5c-1.6 0-3.15.45-4.5 1.2z",
    "m59.8 53h-32.3l-13.75 23.8c1.35.8 2.9 1.2 4.5 1.2h50.8c1.6 0 3.15-.45 4.5-1.2z",
    "m73.4 26.5-12.7-22c-.8-1.4-1.95-2.5-3.3-3.3l-13.75 23.8 16.15 28h27.45c0-1.55-.4-3.1-1.2-4.5z",
]

# Google's G, 48 by 48, also can only have its own colors.
GOOGLE = [
    "M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z",
    "M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z",
    "M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z",
    "M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z",
]


def juntar(fonte, codigo, desenho, largura, altura, cheio=0.8):
    em = fonte["head"].unitsPerEm
    subida, descida = fonte["hhea"].ascent, fonte["hhea"].descent
    # Phosphor icons leave about an eighth of free space; the logos follow the same measure.
    escala = em * cheio / max(largura, altura)
    x = (em - largura * escala) / 2
    y = (subida + descida) / 2 + altura * escala / 2
    letra = TTGlyphPen(None)
    curvas = Cu2QuPen(letra, max_err=em / 1000, reverse_direction=True)
    parse_path(desenho, TransformPen(curvas, (escala, 0, 0, -escala, x, y)))
    nome = f"logo{codigo:x}"
    if nome not in fonte.getGlyphOrder():
        fonte.setGlyphOrder(fonte.getGlyphOrder() + [nome])
    forma = letra.glyph()
    fonte["glyf"][nome] = forma
    forma.recalcBounds(fonte["glyf"])
    # The margin must be the one of the drawing, or each part of Drive moves to a different side.
    fonte["hmtx"][nome] = (em, forma.xMin)
    for tabela in fonte["cmap"].tables:
        tabela.cmap[codigo] = nome


def contorno(forma):
    """Uma forma preenchida, no jeito de escrever curvas do SVG."""
    partes = getattr(forma.simplify(0.01), "geoms", None) or [forma.simplify(0.01)]
    linhas = [linha for p in partes for linha in (p.exterior, *p.interiors)]
    return "".join("M" + "L".join(f"{x:.3f},{y:.3f}" for x, y in list(l.coords)[:-1]) + "Z" for l in linhas)


def traco_da_nuvem():
    """Outline of a cloud with three curves, on a 24 by 24 canvas."""
    cheia = unary_union(
        [Point(9, 12.5).buffer(6, 64), Point(17, 14).buffer(4.5, 64), box(9, 12, 17, 18.5)]
    )
    # Rounds the inner corners, where the curves meet.
    cheia = cheia.buffer(1.2, 64).buffer(-1.2, 64)
    return cheia.buffer(0.75, 64).difference(cheia.buffer(-0.75, 64))


def nuvem_com_seta(para_cima):
    """A mesma nuvem, aberta embaixo para uma seta passar."""
    ponta, cauda = (11.6, 21.0) if para_cima else (21.0, 11.6)
    volta = 3.1 if para_cima else -3.1
    meio = 12.0
    seta = unary_union(
        [
            LineString([(meio, cauda), (meio, ponta)]).buffer(0.8, 32),
            LineString([(meio - 3.1, ponta + volta), (meio, ponta), (meio + 3.1, ponta + volta)]).buffer(0.8, 32),
        ]
    )
    return unary_union([traco_da_nuvem().difference(seta.buffer(1.3, 32)), seta])


def nuvem_riscada():
    """The same cloud crossed out, for a game with no save. The gap on both sides keeps them apart at small sizes."""
    risco = LineString([(4.4, 3.9), (19.6, 20.6)])
    return unary_union([traco_da_nuvem().difference(risco.buffer(1.9, 32)), risco.buffer(0.8, 32)])


def nuvem_em_dia():
    """Uma nuvem pequena com duas setas em volta."""
    centro, raio = (12, 12), 9.6
    ponto = lambda graus, r: (centro[0] + r * cos(radians(graus)), centro[1] + r * sin(radians(graus)))
    partes = []
    for inicio in (105, 285):
        fim = inicio + 128
        partes.append(LineString([ponto(inicio + i * 2, raio) for i in range(65)]).buffer(0.7, 32))
        base, frente = fim - 2, fim + 21
        partes.append(Polygon([ponto(base, raio - 2.5), ponto(base, raio + 2.5), ponto(frente, raio)]))
    pequena = scale(traco_da_nuvem().buffer(0.3, 32), 0.52, 0.52, origin=(12.25, 12.5))
    return unary_union([*partes, translate(pequena, -0.25, -0.5)])


def principal(pasta):
    fonte = TTFont(FONTE)
    for codigo, nome in UMA_COR.items():
        svg = (pasta / f"{nome}.svg").read_text()
        juntar(fonte, codigo, re.search(r' d="([^"]+)"', svg)[1], 24, 24)
    for i, desenho in enumerate(DRIVE):
        juntar(fonte, 0xF010 + i, desenho, 87.3, 78)
    for i, desenho in enumerate(GOOGLE):
        juntar(fonte, 0xF018 + i, desenho, 48, 48)
    # Takes the whole canvas, like the Phosphor icons, which already bring their own free space.
    desenhos = [
        traco_da_nuvem(),
        nuvem_com_seta(True),
        nuvem_em_dia(),
        nuvem_com_seta(False),
        nuvem_riscada(),
    ]
    for i, desenho in enumerate(desenhos):
        juntar(fonte, 0xF020 + i, contorno(desenho), 24, 24, cheio=1.12)
    # The Phosphor file has zeroed margins, and without this the icons stick to the left.
    for nome in fonte.getGlyphOrder():
        forma = fonte["glyf"][nome]
        if forma.numberOfContours:
            fonte["hmtx"][nome] = (fonte["hmtx"][nome][0], forma.xMin)
    fonte.save(FONTE)


if __name__ == "__main__":
    principal(pathlib.Path(sys.argv[1]))
