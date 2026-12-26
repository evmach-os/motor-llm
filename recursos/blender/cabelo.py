# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Evmach Tecnologia Ltda
#
# This program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License
# as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.
# This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty
# of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See <https://www.gnu.org/licenses/>.
"""Transforma um cabelo em malha cheia (um .glb só com o cabelo) em tiras com transparência e ossos, para jogo.

Linha de comando:  blender -b --factory-startup -P cabelo.py -- --glb cabelo.glb --pasta saida --detalhe detalhado

Grava em --pasta: modelo.glb, cabelo.fbx, textura-cor.png e textura-normal.png. O .glb de entrada não muda.

Como funciona:
1. separa a parte de fora da malha (a de dentro, colada na cabeça, não interessa);
2. acha para onde os fios correm em cada ponto: os sulcos esculpidos na malha dão a direção, e a gravidade, o sentido;
3. segue essa direção pela superfície, da raiz à ponta, até cobrir tudo: cada caminho vira uma tira;
4. põe uma camada mais fechada por baixo, para não aparecer a cabeça;
5. pinta a textura dos fios com as cores da peça e liga as pontas compridas a correntes de ossos.
"""

import argparse
import json
import math
import os
import struct
import sys

import bpy
import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree
from mathutils.kdtree import KDTree


class ErroCabelo(Exception):
    """O motivo, pronto para mostrar a quem usa."""


# largura e passo em raios da cabeça; `lados` = pontos na largura da tira; `camadas`, de fora para dentro: quanto a tira é mais
# larga, a distância entre elas (em larguras) e o quanto entram (em raios)
NIVEIS = {
    "detalhado": {"largura": 0.17, "passo": 0.15, "partes": 20, "lados": 3, "textura": 2048, "correntes": 8, "ossos": 4, "maximo": 24_000, "camadas": ((1.0, 0.5, 0.0), (1.2, 0.6, 0.035), (1.6, 0.6, 0.07))},
    "leve": {"largura": 0.27, "passo": 0.2, "partes": 18, "lados": 2, "textura": 1024, "correntes": 4, "ossos": 3, "maximo": 5_000, "camadas": ((1.0, 0.52, 0.0), (1.4, 0.6, 0.05))},
}
COLUNAS = 4  # a 0 é a fechada, da camada de baixo
PONTOS = 14_000


def unitario(v):
    return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-12)


def no_plano(v, n):
    return v - n * np.sum(v * n, axis=-1, keepdims=True)


# ─── a peça ──────────────────────────────────────────────────────────────────────────────────────


def _imagem_da_cor(mat):
    """A imagem de cor do material e a cor lisa dele (linear)."""
    if not mat or not mat.node_tree:
        return None, np.array((0.2, 0.12, 0.07))
    bsdf = next((n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), None)
    if not bsdf:
        return None, np.array((0.2, 0.12, 0.07))
    entrada = bsdf.inputs["Base Color"]
    pilha, vistos = [l.from_node for l in entrada.links], set()
    while pilha:
        n = pilha.pop()
        if n.name in vistos:
            continue
        vistos.add(n.name)
        if n.type == "TEX_IMAGE" and n.image:
            return n.image, None
        pilha += [l.from_node for e in n.inputs for l in e.links]
    return None, np.array(entrada.default_value[:3])


def para_srgb(c):
    c = np.clip(c, 0, 1)
    return np.where(c <= 0.0031308, c * 12.92, 1.055 * np.power(c, 1 / 2.4) - 0.055)


def ler(caminho):
    """Pontos, triângulos e a cor (sRGB) de cada triângulo, com as costuras da malha soldadas."""
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o, do_unlink=True)
    bpy.ops.import_scene.gltf(filepath=caminho)
    vs, ts, cs, base = [], [], [], 0
    imagens = {}
    for o in [o for o in bpy.context.scene.objects if o.type == "MESH"]:
        m = o.data
        m.calc_loop_triangles()
        nv, nt = len(m.vertices), len(m.loop_triangles)
        if not nt:
            continue
        v = np.empty(nv * 3)
        m.vertices.foreach_get("co", v)
        mundo = np.array(o.matrix_world)
        v = v.reshape(-1, 3) @ mundo[:3, :3].T + mundo[:3, 3]
        t = np.empty(nt * 3, np.int64)
        m.loop_triangles.foreach_get("vertices", t)
        cantos = np.empty(nt * 3, np.int64)
        m.loop_triangles.foreach_get("loops", cantos)
        qual = np.empty(nt, np.int64)
        m.loop_triangles.foreach_get("material_index", qual)
        t, cantos = t.reshape(-1, 3), cantos.reshape(-1, 3)
        cor = np.zeros((nt, 3))
        atributo = m.color_attributes.active_color if len(m.color_attributes) else None
        pintada = None
        if atributo:
            pintada = np.empty(len(atributo.data) * 4)
            atributo.data.foreach_get("color", pintada)
            pintada = para_srgb(pintada.reshape(-1, 4)[:, :3])
            pintada = pintada[t if atributo.domain == "POINT" else cantos].mean(1)
        uv = None
        if m.uv_layers.active:
            uv = np.empty(len(m.loops) * 2)
            m.uv_layers.active.uv.foreach_get("vector", uv)
            uv = uv.reshape(-1, 2)[cantos].mean(1)
        for i in range(max(1, len(m.materials))):
            meus = qual == i
            im, lisa = _imagem_da_cor(m.materials[i] if len(m.materials) else None)
            if im and uv is not None and im.size[0]:
                if im.name not in imagens:
                    px = np.empty(im.size[0] * im.size[1] * im.channels, np.float32)
                    im.pixels.foreach_get(px)
                    px = px.reshape(im.size[1], im.size[0], im.channels)
                    imagens[im.name] = px[:, :, :3] if im.channels >= 3 else np.repeat(px[:, :, :1], 3, 2)
                px = imagens[im.name]
                x = (np.mod(uv[meus, 0], 1) * px.shape[1]).astype(int) % px.shape[1]
                y = (np.mod(uv[meus, 1], 1) * px.shape[0]).astype(int) % px.shape[0]
                cor[meus] = px[y, x]
            elif pintada is not None:
                cor[meus] = pintada[meus]
            else:
                cor[meus] = para_srgb(lisa if lisa is not None else np.array((0.2, 0.12, 0.07)))
        vs.append(v)
        ts.append(t + base)
        cs.append(cor)
        base += nv
    if not vs:
        raise ErroCabelo("O arquivo não tem nenhuma malha")
    v, t, c = np.concatenate(vs), np.concatenate(ts), np.concatenate(cs)
    lado = float(np.ptp(v, axis=0).max())
    if not math.isfinite(lado) or lado <= 0:
        raise ErroCabelo("A malha não tem tamanho")
    _, primeiro, novo = np.unique(np.round(v / (lado * 1e-5)).astype(np.int64), axis=0, return_index=True, return_inverse=True)
    v, t = v[primeiro], novo.reshape(-1)[t]
    bom = (t[:, 0] != t[:, 1]) & (t[:, 1] != t[:, 2]) & (t[:, 0] != t[:, 2])
    v2 = v[t[:, 1]] - v[t[:, 0]]
    bom &= np.linalg.norm(np.cross(v2, v[t[:, 2]] - v[t[:, 0]]), axis=1) > lado * lado * 1e-14
    if bom.sum() < 200:
        raise ErroCabelo("A malha tem triângulos de menos para ser um cabelo")
    t, c = t[bom], c[bom]
    fica = sem_sobras(v, t)
    return v, t[fica], c[fica]


def sem_sobras(v, t):
    """Quais triângulos ficam: pedaços soltos com menos de 1% da área são sujeira e enganariam a medida da cabeça."""
    pai = np.arange(len(v))
    arestas = np.concatenate((t[:, :2], t[:, 1:]))
    while True:
        a, b = pai[arestas[:, 0]], pai[arestas[:, 1]]
        diferem = a != b
        if not diferem.any():
            break
        np.minimum.at(pai, np.maximum(a, b)[diferem], np.minimum(a, b)[diferem])
        while True:
            avo = pai[pai]
            if (avo == pai).all():
                break
            pai = avo
    areas = np.linalg.norm(np.cross(v[t[:, 1]] - v[t[:, 0]], v[t[:, 2]] - v[t[:, 0]]), axis=1)
    por_pedaco = np.bincount(pai[t[:, 0]], areas, len(v))
    fica = por_pedaco[pai[t[:, 0]]] >= areas.sum() * 0.01
    # uma malha toda em cacos (triângulos sem ligação) fica como está
    return fica if areas[fica].sum() > areas.sum() * 0.6 else np.ones(len(t), bool)


def cabeca(centros, areas):
    """Onde estaria a cabeça: o centro e o raio, pela largura do alto do cabelo."""

    def faixa(x, p, baixo, alto):
        ordem = np.argsort(x)
        soma = np.cumsum(p[ordem])
        return [x[ordem][min(len(x) - 1, int(np.searchsorted(soma, soma[-1] * f)))] for f in (baixo, alto)]

    topo = faixa(centros[:, 2], areas, 0, 0.9995)[1]
    altura = topo - centros[:, 2].min()
    largura = np.ptp(faixa(centros[:, 0], areas, 0.02, 0.98))
    for _ in range(4):
        alto = centros[:, 2] > topo - min(altura, largura * 0.65)
        (x0, x1), (y0, y1) = (faixa(centros[alto, i], areas[alto], 0.02, 0.98) for i in (0, 1))
        largura = max(x1 - x0, 1e-6)
    raio = largura / 2
    return np.array(((x0 + x1) / 2, (y0 + y1) / 2, topo - raio * 1.1)), float(raio)


class Superficie:
    """A parte de fora do cabelo: pontos espalhados, com a direção dos fios em cada um."""

    def __init__(self, v, t, cor):
        a, b, c = v[t[:, 0]], v[t[:, 1]], v[t[:, 2]]
        n = np.cross(b - a, c - a)
        areas = np.linalg.norm(n, axis=1) / 2
        n = unitario(n)
        centros = (a + b + c) / 3
        self.centro, self.raio = cabeca(centros, areas)
        R = self.raio
        fora = self._para_fora(centros)
        # normais viradas para dentro: a malha inteira está do avesso
        if np.sum(areas * np.sum(n * fora, axis=1)) < 0:
            n, t = -n, t[:, ::-1]
        arvore = BVHTree.FromPolygons(v.tolist(), t.tolist(), all_triangles=True)

        # junta os triângulos em células; os sulcos ficam na variação das normais dentro de cada uma
        lado = math.sqrt(areas.sum() / PONTOS) * 1.5
        chave = np.floor(centros / lado).astype(np.int64)
        # os dois lados de uma mecha fina não se misturam
        setor = np.argmax(np.abs(n), axis=1) * 2 + (np.take_along_axis(n, np.argmax(np.abs(n), axis=1)[:, None], 1)[:, 0] > 0)
        _, celula = np.unique(np.column_stack((chave, setor)), axis=0, return_inverse=True)
        celula = celula.reshape(-1)
        q = celula.max() + 1
        peso = np.maximum(np.bincount(celula, areas, q), 1e-20)

        def media(x):
            return np.column_stack([np.bincount(celula, areas * x[:, i], q) for i in range(x.shape[1])]) / peso[:, None]

        p, pn, pc = media(centros), unitario(media(n)), media(cor)
        tensor = np.zeros((q, 3, 3))
        for i in range(3):
            for j in range(3):
                tensor[:, i, j] = np.bincount(celula, areas * n[:, i] * n[:, j], q)

        # de fora = voltado para longe da cabeça, com o caminho livre
        fora = self._para_fora(p)
        serve = (np.sum(pn * fora, axis=1) > 0.05) & (pn[:, 2] > -0.75)
        for i in np.flatnonzero(serve):
            d = unitario(pn[i] * 0.6 + fora[i])
            if arvore.ray_cast(Vector(p[i] + pn[i] * R * 0.03 + d * R * 0.02), Vector(d), R * 1.2)[0] is not None:
                serve[i] = False
        if serve.sum() < 60:
            raise ErroCabelo("Não deu para achar a parte de fora do cabelo: a peça precisa ser só o cabelo, em pé e de frente")
        self.p, self.n, self.cor, tensor = p[serve], pn[serve], pc[serve], tensor[serve]
        usados = np.zeros(q, bool)
        usados[serve] = True
        t = t[usados[celula]]
        self.arvore = BVHTree.FromPolygons(v.tolist(), t.tolist(), all_triangles=True)
        self.area = float(areas[usados[celula]].sum())
        self.kd = KDTree(len(self.p))
        for i, x in enumerate(self.p):
            self.kd.insert(x, i)
        self.kd.balance()
        self._direcoes(tensor)

    def _para_fora(self, p):
        """Da cabeça para fora; abaixo dela, do eixo do pescoço."""
        base = np.repeat(self.centro[None], len(p), 0)
        base[:, 2] = np.minimum(p[:, 2], self.centro[2])
        return unitario(p - base)

    def _direcoes(self, tensor):
        k = 10
        vizinhos = np.empty((len(self.p), k), np.int64)
        for i, x in enumerate(self.p):
            achados = [j for _, j, _ in self.kd.find_n(x, k)]
            vizinhos[i] = (achados + [i] * k)[:k]
        self.vizinhos = vizinhos
        junto = (np.sum(self.n[vizinhos] * self.n[:, None], axis=2) > 0.2)[..., None]
        self.lisa = unitario(np.sum(self.n[vizinhos] * junto, axis=1))
        n = self.lisa
        # o redemoinho, de onde os fios partem: no alto, um pouco para trás (a frente é -Y)
        self.redemoinho = self.centro + np.array((0, self.raio * 0.25, self.raio * 1.1))
        longe = self.p - self.redemoinho
        longe[:, 2] = 0
        queda = no_plano(np.array((0.0, 0.0, -1.0)) + unitario(longe) * np.maximum(n[:, 2:3], 0) * 0.8, n)
        forca = np.linalg.norm(queda, axis=1, keepdims=True)
        queda = np.where(forca > 1e-6, queda / np.maximum(forca, 1e-6), 0)

        # ao longo do fio a normal quase não muda; atravessado, sobe e desce a cada mecha
        T = (tensor[vizinhos] * junto[..., None]).sum(1)
        t1 = unitario(np.cross(n, np.where(np.abs(n[:, 2:3]) < 0.9, (0.0, 0.0, 1.0), (1.0, 0.0, 0.0))))
        t2 = np.cross(n, t1)
        a = np.einsum("ni,nij,nj->n", t1, T, t1)
        b = np.einsum("ni,nij,nj->n", t1, T, t2)
        d = np.einsum("ni,nij,nj->n", t2, T, t2)
        angulo = 0.5 * np.arctan2(2 * b, a - d) + math.pi / 2
        sulco = t1 * np.cos(angulo)[:, None] + t2 * np.sin(angulo)[:, None]
        nitidez = np.sqrt((a - d) ** 2 + 4 * b * b) / np.maximum(a + d, 1e-20)
        lado = np.sum(sulco * queda, axis=1)
        peso = (nitidez * np.sqrt(np.abs(lado)))[:, None]
        campo = unitario(queda * 0.45 + sulco * np.sign(lado)[:, None] * peso * 1.6 + 1e-9)
        for _ in range(6):
            campo = unitario(no_plano(np.sum(campo[vizinhos] * junto, axis=1), n) + 1e-9)
        self.campo = campo
        self.sulcos = float(np.mean(nitidez))

    def em(self, x):
        """Direção, normal e cor num ponto qualquer, pelos vizinhos."""
        achados = self.kd.find_n(x, 5)
        i = np.array([a[1] for a in achados])
        w = 1 / (np.array([a[2] for a in achados]) + self.raio * 0.01)
        w = (w / w.sum())[:, None]
        n = unitario(np.sum(self.lisa[i] * w, 0))
        return unitario(no_plano(np.sum(self.campo[i] * w, 0), n) + 1e-12), n, np.sum(self.cor[i] * w, 0)

    def seguir(self, x, sentido, passo, limite):
        """O caminho do fio a partir de `x`, para a ponta (1) ou para a raiz (-1)."""
        caminho, antes = [], None
        for _ in range(limite):
            d, _, _ = self.em(x)
            d = d * sentido
            if antes is not None:
                if d @ antes < 0.1:
                    break
                d = unitario(d + antes * 0.35)
            alvo = x + d * passo
            novo, _, _, _ = self.arvore.find_nearest(Vector(alvo))
            novo = np.array(novo)
            # a superfície acabou (a ponta, ou a beirada da testa)
            if np.linalg.norm(novo - alvo) > passo * 0.8 or (novo - x) @ d < passo * 0.35:
                break
            caminho.append(novo)
            antes, x = unitario(novo - x), novo
            if sentido < 0 and np.linalg.norm(x[:2] - self.redemoinho[:2]) < self.raio * 0.12 and x[2] > self.centro[2]:
                break
        return caminho


# ─── as tiras ────────────────────────────────────────────────────────────────────────────────────


class Ocupado:
    """Os pontos das tiras já postas, em caixas, para achar os de perto depressa."""

    def __init__(self, lado):
        self.lado, self.caixas = lado, {}

    def por(self, pontos):
        for x in pontos:
            self.caixas.setdefault(tuple(np.floor(x / self.lado).astype(int)), []).append(x)

    def perto(self, x, d):
        i, j, k = np.floor(x / self.lado).astype(int)
        q = d * d
        for a in (i - 1, i, i + 1):
            for b in (j - 1, j, j + 1):
                for c in (k - 1, k, k + 1):
                    for y in self.caixas.get((a, b, c), ()):
                        e = x - y
                        if e @ e < q:
                            return True
        return False


def reamostrar(p, n):
    s = np.concatenate(([0], np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))))
    if s[-1] <= 0:
        return np.repeat(p[:1], n, 0)
    onde = np.linspace(0, s[-1], n)
    return np.column_stack([np.interp(onde, s, p[:, i]) for i in range(3)])


def comprimento(p):
    return float(np.linalg.norm(np.diff(p, axis=0), axis=1).sum())


def tracar(sup, largura, espaco, rng):
    """Caminhos da raiz à ponta que cobrem a superfície, sem amontoar."""
    R = sup.raio
    passo, longe = R * 0.07, largura * espaco
    ocupado = Ocupado(longe)
    # primeiro as de cima, que aparecem mais e definem o penteado
    ordem = np.lexsort((rng.random(len(sup.p)), -np.floor(sup.p[:, 2] / (R * 0.5))))
    caminhos = []
    for i in ordem:
        x = sup.p[i]
        if ocupado.perto(x, longe):
            continue
        ida = sup.seguir(x, 1, passo, 160)
        volta = sup.seguir(x, -1, passo, 160)
        # perto da raiz as tiras se juntam: para quando a vizinha já cobre
        cortada = []
        for k, y in enumerate(volta):
            if k * passo > R * 0.35 and ocupado.perto(y, longe * 0.45):
                break
            cortada.append(y)
        p = np.array(cortada[::-1] + [x] + ida)
        ocupado.por(p if len(p) > 1 else [x])
        if len(p) < 4:
            continue
        for _ in range(3):
            p[1:-1] = (p[:-2] + p[1:-1] * 2 + p[2:]) / 4
        caminhos.append(p)
    return caminhos


def coberto(sup, tiras, largura):
    """Quanto da superfície tem tira por perto, medido nas tiras prontas (já com as quinas que a versão leve faz)."""
    meios = [t[0].mean(1) for t in tiras]
    pontos = np.concatenate([reamostrar(p, max(2, int(comprimento(p) / (largura * 0.2)))) for p in meios])
    kd = KDTree(len(pontos))
    for i, x in enumerate(pontos):
        kd.insert(x, i)
    kd.balance()
    return float(np.mean([kd.find(x)[2] < largura * 0.75 for x in sup.p]))


def fazer_tira(sup, p, largura, nivel, coluna, fundo, rng):
    """Os pontos, normais e UV de uma tira ao longo de `p`. `fundo` = o quanto entra na direção da cabeça."""
    R = sup.raio
    tam = comprimento(p)
    m = int(np.clip(round(tam / (R * nivel["passo"])), 3, nivel["partes"])) + 1
    q = reamostrar(p, m)
    v = np.linspace(0, 1, m)
    normais = np.array([sup.em(x)[1] for x in q])
    for _ in range(2):
        normais[1:-1] = unitario(normais[:-2] + normais[1:-1] * 2 + normais[2:])
    direcao = unitario(np.gradient(q, axis=0))
    normais = unitario(no_plano(normais, direcao))
    lado = np.cross(normais, direcao)
    # a raiz entra no cabelo e a ponta fecha; cada tira numa altura, para não brigarem pelo mesmo lugar
    q = q - normais * (fundo + R * 0.05 * np.clip(1 - v / 0.15, 0, 1))[:, None]
    if fundo == 0:
        q = q + normais * (rng.random() * R * 0.03)
        q[-1] += direcao[-1] * tam * 0.03
    w = largura * np.interp(v, (0, 0.15, 0.7, 1), (0.75, 1, 1, 0.8)) * rng.uniform(0.9, 1.1)
    lados = nivel["lados"]
    a = np.linspace(-0.5, 0.5, lados)
    curva = (0.25 - a * a) * 0.35 if lados > 2 else np.zeros(lados)
    pontos = q[:, None] + lado[:, None] * (a[None, :, None] * w[:, None, None]) + normais[:, None] * (curva[None, :, None] * w[:, None, None])
    nn = unitario(normais[:, None] + lado[:, None] * (a[None, :, None] * 0.7))
    espelho = rng.random() < 0.5
    u = (coluna + 0.02 + 0.96 * ((0.5 - a) if espelho else (a + 0.5))) / COLUNAS
    uv = np.stack((np.repeat(u[None], m, 0), np.repeat(1 - v[:, None], lados, 1)), 2)
    return pontos, nn, uv


# ─── a textura ───────────────────────────────────────────────────────────────────────────────────


def pintar(lado, cores, rng):
    """Os fios: cor com transparência e relevo. `cores`: da raiz à ponta, sRGB. A raiz fica no alto da imagem."""
    v = np.linspace(0, 1, lado)
    base = np.column_stack([np.interp(v, np.linspace(0, 1, len(cores)), cores[:, i]) for i in range(3)])
    alfa, altura = np.zeros((lado, lado), np.float32), np.zeros((lado, lado), np.float32)
    tom = np.full((lado, lado), 0.55, np.float32)
    col = lado // COLUNAS
    linhas = np.arange(lado)
    grossura = lado / 1024 * 1.1
    alcance = int(math.ceil(grossura * 2))
    for c in range(COLUNAS):
        quantos = (230, 170, 125, 85)[c]
        mechas = rng.uniform(0.12, 0.88, (12, 5, 3)[c - 1] if c else 14)
        for f in range(quantos):
            x0 = rng.uniform(0.03, 0.97)
            alvo = mechas[np.argmin(np.abs(mechas - x0))]
            junta = rng.uniform(0.1, 0.55) * (0.4 if c == 0 else 1)
            x = x0 + (alvo - x0) * junta * v**1.6
            x += np.sin(v * rng.uniform(3, 9) + rng.uniform(0, 6.28)) * rng.uniform(0.002, 0.012)
            fim = 1 - abs(rng.normal(0, 0.06 if c == 0 else 0.13))
            comeco = 0 if c < 2 else max(0, rng.normal(0, 0.03))
            opaco = np.clip((v - comeco) / 0.02, 0, 1) * np.clip((fim - v) / 0.12, 0, 1)
            if comeco <= 0:
                opaco = np.clip((fim - v) / 0.12, 0, 1)
            brilho, prof = rng.uniform(0.62, 1.12), (f + 1) / quantos
            px = np.clip(x, 0.012, 0.988) * col + c * col
            meio = np.floor(px).astype(int)
            fino = grossura * (0.6 + 0.4 * np.clip((fim - v) / 0.3, 0, 1))
            for d in range(-alcance, alcance + 1):
                onde = meio + d
                dentro = (onde >= c * col) & (onde < (c + 1) * col)
                perfil = np.clip(1 - ((onde + 0.5 - px) / (fino * 1.6)) ** 2, 0, 1) * opaco
                l, k, f2 = linhas[dentro], onde[dentro], perfil[dentro]
                h = prof * 0.5 + 0.5 * f2
                por_cima = (f2 > 0.25) & (h > altura[l, k])
                altura[l[por_cima], k[por_cima]] = h[por_cima]
                tom[l[por_cima], k[por_cima]] = brilho * (0.75 + 0.25 * f2[por_cima])
                np.maximum.at(alfa, (l, k), f2.astype(np.float32))
    # embaixo dos fios, na raiz da coluna fechada, não pode haver buraco
    fecha = np.clip((0.75 - v) / 0.25, 0, 1)[:, None]
    alfa[:, :col] = np.maximum(alfa[:, :col], fecha)
    cor = np.clip(base[:, None] * tom[..., None], 0, 1)
    cor[:, :col] *= 0.72
    dx = np.gradient(altura, axis=1) * 1.6
    dy = np.gradient(altura, axis=0) * 0.4
    normal = unitario(np.dstack((-dx, dy, np.ones_like(dx)))) * 0.5 + 0.5
    return np.dstack((cor, np.clip(alfa * 1.25, 0, 1))), np.dstack((normal, np.ones((lado, lado))))


def gravar_imagem(nome, px, caminho, dados):
    im = bpy.data.images.new(nome, px.shape[1], px.shape[0], alpha=True)
    im.alpha_mode = "CHANNEL_PACKED"
    if dados:
        im.colorspace_settings.name = "Non-Color"
    im.pixels.foreach_set(px[::-1].astype(np.float32).ravel())
    im.filepath_raw = caminho
    im.file_format = "PNG"
    im.save()
    return im


# ─── os ossos ────────────────────────────────────────────────────────────────────────────────────


def correntes(sup, caminhos, nivel, rng):
    """As mechas que caem abaixo da cabeça, em grupos: (de que grupo é cada caminho, os pontos de cada corrente)."""
    R, z0 = sup.raio, sup.centro[2] - sup.raio * 0.35
    pontas = np.array([p[-1] for p in caminhos])
    soltas = np.flatnonzero(pontas[:, 2] < sup.centro[2] - R * 1.15)
    grupo = np.full(len(caminhos), -1)
    if len(soltas) < 6:
        return grupo, []
    x = pontas[soltas]
    k = min(nivel["correntes"], len(soltas) // 3)
    # começa pelas pontas mais afastadas entre si
    centros = [x[rng.integers(len(x))]]
    while len(centros) < k:
        centros.append(x[np.argmax(np.min([np.sum((x - c) ** 2, 1) for c in centros], axis=0))])
    centros = np.array(centros)
    for _ in range(25):
        de = np.argmin(((x[:, None] - centros[None]) ** 2).sum(2), 1)
        centros = np.array([x[de == i].mean(0) if (de == i).any() else centros[i] for i in range(k)])
    linhas = []
    for i in range(k):
        meus = soltas[de == i]
        partes = [caminhos[j][caminhos[j][:, 2] < z0] for j in meus]
        partes = [reamostrar(p, 24) for p in partes if len(p) > 2]
        if not partes:
            continue
        # a corrente vai até as pontas compridas, não até a média
        longas = sorted(partes, key=comprimento)[len(partes) // 2 :]
        linha = np.mean(longas, axis=0)
        if comprimento(linha) < R * 0.5:
            continue
        grupo[meus] = len(linhas)
        linhas.append(reamostrar(linha, nivel["ossos"] + 1))
    return grupo, linhas


def pesos(x, linha):
    """O peso de cada osso da corrente num ponto; o que sobra fica com a cabeça."""
    melhor, onde = 1e30, 0.0
    for i in range(len(linha) - 1):
        d = linha[i + 1] - linha[i]
        s = float(np.clip((x - linha[i]) @ d / max(d @ d, 1e-20), 0, 1))
        e = float(np.sum((linha[i] + d * s - x) ** 2))
        if e < melhor:
            melhor, onde = e, i + s
    u, ultimo = onde - 0.5, len(linha) - 2
    if u >= ultimo:
        return [(ultimo, 1.0)]
    i = math.floor(u)
    f = u - i
    return [(j, w) for j, w in ((i, 1 - f), (i + 1, f)) if w > 0.001]


# ─── tudo junto ──────────────────────────────────────────────────────────────────────────────────


def montar(sup, tiras, grupo, linhas, im_cor, im_normal):
    pontos, normais, uvs, faces, dono = [], [], [], [], []
    base = 0
    for (p, n, uv), g in zip(tiras, grupo):
        m, l = p.shape[:2]
        pontos.append(p.reshape(-1, 3))
        normais.append(n.reshape(-1, 3))
        uvs.append(uv.reshape(-1, 2))
        dono += [g] * (m * l)
        i = base + np.arange(m * l).reshape(m, l)
        faces.append(np.stack((i[:-1, :-1], i[1:, :-1], i[1:, 1:], i[:-1, 1:]), 2).reshape(-1, 4))
        base += m * l
    pontos, normais, uvs, faces = map(np.concatenate, (pontos, normais, uvs, faces))
    malha = bpy.data.meshes.new("Cabelo")
    malha.from_pydata(pontos.tolist(), [], faces.tolist())
    camada = malha.uv_layers.new(name="UVMap")
    cantos = np.empty(len(malha.loops), np.int64)
    malha.loops.foreach_get("vertex_index", cantos)
    camada.uv.foreach_set("vector", uvs[cantos].astype(np.float32).ravel())
    malha.polygons.foreach_set("use_smooth", np.ones(len(malha.polygons), bool))
    malha.normals_split_custom_set_from_vertices(normais.tolist())

    mat = bpy.data.materials.new("Cabelo")
    if not mat.node_tree:
        mat.use_nodes = True
    mat.use_backface_culling = False
    nos, ligar = mat.node_tree.nodes, mat.node_tree.links.new
    bsdf = next(n for n in nos if n.type == "BSDF_PRINCIPLED")
    bsdf.inputs["Roughness"].default_value = 0.55
    bsdf.inputs["Metallic"].default_value = 0.0
    tc = nos.new("ShaderNodeTexImage")
    tc.image = im_cor
    ligar(tc.outputs["Color"], bsdf.inputs["Base Color"])
    ligar(tc.outputs["Alpha"], bsdf.inputs["Alpha"])
    tn, mapa = nos.new("ShaderNodeTexImage"), nos.new("ShaderNodeNormalMap")
    tn.image = im_normal
    ligar(tn.outputs["Color"], mapa.inputs["Color"])
    ligar(mapa.outputs["Normal"], bsdf.inputs["Normal"])
    malha.materials.append(mat)
    obj = bpy.data.objects.new("Cabelo", malha)
    bpy.context.scene.collection.objects.link(obj)

    arm = bpy.data.objects.new("Esqueleto_cabelo", bpy.data.armatures.new("Esqueleto_cabelo"))
    bpy.context.scene.collection.objects.link(arm)
    bpy.context.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode="EDIT")
    raiz = arm.data.edit_bones.new("Cabelo_raiz")
    raiz.head, raiz.tail = Vector(sup.centro), Vector(sup.centro + (0, 0, sup.raio * 0.5))
    for i, linha in enumerate(linhas):
        pai = raiz
        for k in range(len(linha) - 1):
            o = arm.data.edit_bones.new("Mecha_%02d_%d" % (i + 1, k + 1))
            o.head, o.tail = Vector(linha[k]), Vector(linha[k + 1])
            o.parent, o.use_connect = pai, k > 0
            pai = o
    bpy.ops.object.mode_set(mode="OBJECT")
    grupos = {o.name: obj.vertex_groups.new(name=o.name) for o in arm.data.bones}
    na_raiz = []
    for i, x in enumerate(pontos):
        sobra = 1.0
        if dono[i] >= 0:
            for k, w in pesos(x, linhas[dono[i]]):
                if k >= 0:
                    grupos["Mecha_%02d_%d" % (dono[i] + 1, k + 1)].add([i], w, "REPLACE")
                    sobra -= w
        if sobra > 0.001:
            na_raiz.append((i, sobra))
    for i, w in na_raiz:
        grupos["Cabelo_raiz"].add([i], w, "REPLACE")
    obj.parent = arm
    obj.modifiers.new("Esqueleto", "ARMATURE").object = arm
    return obj, arm, len(pontos), len(faces) * 2


def recortar_transparencia(caminho):
    """No .glb, transparência por corte (tudo ou nada): é a que os jogos usam em cabelo, e não erra a ordem das tiras."""
    with open(caminho, "rb") as f:
        b = f.read()
    n = struct.unpack_from("<I", b, 12)[0]
    j = json.loads(b[20 : 20 + n])
    for m in j.get("materials", []):
        m["alphaMode"], m["alphaCutoff"], m["doubleSided"] = "MASK", 0.4, True
    t = json.dumps(j, ensure_ascii=False, separators=(",", ":")).encode()
    t += b" " * (-len(t) % 4)
    resto = b[20 + n :]
    with open(caminho, "wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, 20 + len(t) + len(resto)) + struct.pack("<I4s", len(t), b"JSON") + t + resto)


def converter(glb, pasta, detalhe, semente=1, andar=lambda p, etapa: None):
    nivel = NIVEIS[detalhe]
    rng = np.random.default_rng(semente)
    andar(0.03, "lendo a peça")
    v, t, cor = ler(glb)
    andar(0.12, "achando a direção dos fios")
    sup = Superficie(v, t, cor)
    R, largura = sup.raio, sup.raio * nivel["largura"]
    for tentativa in range(5):
        andar(0.3 + tentativa * 0.05, "traçando as tiras")
        caminhos, tiras = [], []
        for c, (mais, espaco, fundo) in enumerate(nivel["camadas"]):
            meus = tracar(sup, largura * mais, espaco, rng)
            if len(meus) < 12:
                raise ErroCabelo("Saíram tiras de menos: a peça não parece um cabelo inteiro")
            if c == 0:
                cima = meus
            fechada = c == len(nivel["camadas"]) - 1
            tiras += [fazer_tira(sup, p, largura * mais, nivel, 0 if fechada else 1 + i % (COLUNAS - 1), R * fundo, rng) for i, p in enumerate(meus)]
            caminhos += meus
        triangulos = sum((a.shape[0] - 1) * (a.shape[1] - 1) * 2 for a, _, _ in tiras)
        if triangulos <= nivel["maximo"]:
            break
        largura *= max(1.08, math.sqrt(triangulos / nivel["maximo"]) * 1.03)
    andar(0.6, "pintando os fios")
    amostras = np.array([[sup.em(x)[2] for x in reamostrar(p, 8)] for p in cima])
    im_cor, im_normal = pintar(nivel["textura"], np.median(amostras, axis=0), rng)
    im_cor = gravar_imagem("cor", im_cor, os.path.join(pasta, "textura-cor.png"), False)
    im_normal = gravar_imagem("normal", im_normal, os.path.join(pasta, "textura-normal.png"), True)
    andar(0.8, "montando os ossos")
    grupo, linhas = correntes(sup, caminhos, nivel, rng)
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o, do_unlink=True)
    obj, arm, vertices, triangulos = montar(sup, tiras, grupo, linhas, im_cor, im_normal)
    andar(0.9, "gravando")
    for o in bpy.context.view_layer.objects:
        o.select_set(o in (obj, arm))
    bpy.context.view_layer.objects.active = arm
    saida = os.path.join(pasta, "modelo.glb")
    bpy.ops.export_scene.gltf(filepath=saida, export_format="GLB", use_selection=True, export_animations=False, export_yup=True)
    recortar_transparencia(saida)
    bpy.ops.export_scene.fbx(filepath=os.path.join(pasta, "cabelo.fbx"), use_selection=True, add_leaf_bones=False, bake_anim=False,
                             object_types={"ARMATURE", "MESH"}, path_mode="COPY", embed_textures=True)
    return {
        "tiras": len(tiras),
        "triangulos": triangulos,
        "vertices": vertices,
        "correntes": len(linhas),
        "ossos": len(arm.data.bones),
        "textura": nivel["textura"],
        "cobertura": round(coberto(sup, tiras, largura), 4),
    }


def principal(argumentos):
    p = argparse.ArgumentParser(prog="cabelo.py", description="Transforma um cabelo em malha cheia em tiras, para jogo.")
    p.add_argument("--glb", required=True)
    p.add_argument("--pasta", required=True, help="onde gravar modelo.glb, cabelo.fbx e as texturas")
    p.add_argument("--detalhe", choices=sorted(NIVEIS), default="detalhado")
    p.add_argument("--semente", type=int, default=1)
    p.add_argument("--resultado", help="grava aqui, em JSON, o que foi feito")
    p.add_argument("--andamento", help="vai gravando aqui a parte feita e a etapa")
    a = p.parse_args(argumentos)

    def andar(parte, etapa):
        if a.andamento:
            with open(a.andamento, "w", encoding="utf-8") as f:
                f.write("%.2f %s" % (parte, etapa))

    try:
        r = converter(a.glb, a.pasta, a.detalhe, a.semente, andar)
        r["ok"] = True
    except ErroCabelo as e:
        r = {"ok": False, "erro": str(e)}
    except Exception as e:  # o motor mostra o motivo em vez de "o Blender fechou"
        import traceback

        traceback.print_exc()
        r = {"ok": False, "erro": "%s: %s" % (type(e).__name__, e)}
    if a.resultado:
        with open(a.resultado, "w", encoding="utf-8") as f:
            json.dump(r, f, ensure_ascii=False)
    print("CABELO " + json.dumps(r, ensure_ascii=False))
    if bpy.app.background and not r["ok"]:
        sys.exit(1)
    return r


if __name__ == "__main__":
    principal(sys.argv[sys.argv.index("--") + 1 :])
