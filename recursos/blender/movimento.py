# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Evmach Tecnologia Ltda
#
# This program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License
# as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.
# This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty
# of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See <https://www.gnu.org/licenses/>.
"""Leva a animação de um GLB (o movimento.glb do Motor LLM) para o esqueleto que o personagem JÁ TEM.

Um arquivo só, sem dependências, do Blender 4.2 ao 5.3. Três jeitos de usar:

1. De outro script:   import movimento; r = movimento.aplicar(r"C:\\x\\movimento.glb", "Armature", "Correr")
2. Linha de comando:  blender -b personagem.blend -P movimento.py -- --glb movimento.glb --saida animado.blend
                      (--saida aceita .blend, .glb e .fbx; sem -b, o Blender fica aberto com a animação)
3. Add-on:            Preferências > Add-ons > Instalar do disco. O painel fica na Vista 3D, barra lateral, aba "Movimento".

O que muda no arquivo: uma ação NOVA, ligada ao esqueleto. Malha, ossos, pose de descanso e as ações que já existiam ficam
como estavam. O GLB é lido direto, sem passar pelo importador: nenhum objeto temporário entra na cena.
"""

bl_info = {
    "name": "Aplicar movimento (Motor LLM)",
    "author": "EvMach",
    "version": (1, 0, 0),
    "blender": (4, 2, 0),
    "location": "Vista 3D > Barra lateral > Movimento",
    "description": "Leva a animação de um GLB para o esqueleto que o personagem já tem",
    "category": "Animation",
}

import json
import math
import os
import re
import struct
import sys

import bpy
from mathutils import Matrix, Quaternion, Vector


class ErroMovimento(Exception):
    """O motivo, pronto para mostrar a quem usa."""


# ─── o GLB ───────────────────────────────────────────────────────────────────────────────────────

# glTF tem Y para cima; o Blender, Z
_GLTF_PARA_BLENDER = Matrix(((1, 0, 0), (0, 0, -1), (0, 1, 0)))
_COMPONENTES = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}
_TIPOS = {5120: ("b", 1), 5121: ("B", 1), 5122: ("h", 2), 5123: ("H", 2), 5125: ("I", 4), 5126: ("f", 4)}
_NORMAL = {5120: 127.0, 5121: 255.0, 5122: 32767.0, 5123: 65535.0}


class Fonte:
    """O esqueleto animado do GLB, em metros e com o Z para cima."""

    def __init__(self, caminho):
        try:
            with open(caminho, "rb") as a:
                bruto = a.read()
        except OSError as e:
            raise ErroMovimento("Não deu para ler %s: %s" % (caminho, e)) from e
        self.doc, self.bin = self._abrir(bruto)
        nos = self.doc.get("nodes") or []
        self.nomes = [n.get("name") or "no_%d" % i for i, n in enumerate(nos)]
        self.pais = [-1] * len(nos)
        for i, n in enumerate(nos):
            for f in n.get("children") or []:
                self.pais[f] = i
        self.trs = [self._descanso(n) for n in nos]
        self.canais = {}
        self.duracao = 0.0
        self._ler_animacao()
        extras = self.doc.get("extras") or {}
        self.repetir = bool(extras.get("repetir"))
        self.fps = float(extras.get("fps") or 0)
        self.nome = ((self.doc.get("animations") or [{}])[0].get("name")) or ""
        # só o que faz parte do esqueleto: as juntas da pele ou, sem pele, o que se mexe; e os pais deles
        juntas = {j for s in self.doc.get("skins") or [] for j in s.get("joints") or []} or {n for n, _ in self.canais}
        self.juntas = juntas
        self.ordem = self._ordem()
        self.descanso = self.mundo(None)

    @staticmethod
    def _abrir(b):
        if len(b) < 20 or b[:4] != b"glTF" or struct.unpack_from("<I", b, 4)[0] != 2:
            raise ErroMovimento("O arquivo não é um .glb válido")
        pos, doc, dados = 12, None, b""
        while pos + 8 <= len(b):
            n, tipo = struct.unpack_from("<II", b, pos)
            bloco = b[pos + 8 : pos + 8 + n]
            if tipo == 0x4E4F534A and doc is None:
                doc = json.loads(bloco.decode("utf-8"))
            elif tipo == 0x004E4942 and not dados:
                dados = bloco
            pos += 8 + n
        if doc is None:
            raise ErroMovimento("O .glb veio sem o conteúdo")
        return doc, dados

    @staticmethod
    def _descanso(n):
        if "matrix" in n:
            m = n["matrix"]
            t, r, s = Matrix([[m[c * 4 + l] for c in range(4)] for l in range(4)]).decompose()
            return t, r, s
        t, r, s = n.get("translation", (0, 0, 0)), n.get("rotation", (0, 0, 0, 1)), n.get("scale", (1, 1, 1))
        return Vector(t), Quaternion((r[3], r[0], r[1], r[2])).normalized(), Vector(s)

    def _acessor(self, i):
        a = self.doc["accessors"][i]
        n, (letra, tam) = _COMPONENTES[a["type"]], _TIPOS[a["componentType"]]
        if "bufferView" not in a or "sparse" in a:
            raise ErroMovimento("O .glb guarda a animação de um jeito que ainda não é lido")
        v = self.doc["bufferViews"][a["bufferView"]]
        passo = v.get("byteStride") or n * tam
        ini = v.get("byteOffset", 0) + a.get("byteOffset", 0)
        formato = struct.Struct("<%d%s" % (n, letra))
        if ini + passo * (a["count"] - 1) + formato.size > len(self.bin):
            raise ErroMovimento("O .glb está cortado")
        linhas = [formato.unpack_from(self.bin, ini + k * passo) for k in range(a["count"])]
        if a.get("normalized"):
            d = _NORMAL[a["componentType"]]
            linhas = [tuple(max(x / d, -1.0) for x in l) for l in linhas]
        return linhas

    def _ler_animacao(self):
        animacoes = self.doc.get("animations") or []
        if not animacoes:
            raise ErroMovimento("O .glb não tem animação")
        for c in animacoes[0].get("channels") or []:
            alvo, s = c.get("target") or {}, animacoes[0]["samplers"][c["sampler"]]
            caminho = alvo.get("path")
            if "node" not in alvo or caminho not in {"rotation", "translation"}:
                continue  # escala e formas do rosto não entram: não se estica osso
            tempos = [t[0] for t in self._acessor(s["input"])]
            valores = self._acessor(s["output"])
            modo = s.get("interpolation", "LINEAR")
            if modo == "CUBICSPLINE":
                valores, modo = valores[1::3], "LINEAR"
            if not tempos or len(valores) < len(tempos):
                continue
            if caminho == "rotation":
                valores = [Quaternion((q[3], q[0], q[1], q[2])).normalized() for q in valores]
            else:
                valores = [Vector(v) for v in valores]
            self.canais[(alvo["node"], caminho)] = (tempos, valores, modo)
            self.duracao = max(self.duracao, tempos[-1])
        if not self.canais:
            raise ErroMovimento("A animação do .glb não mexe nenhum osso")

    def _ordem(self):
        feito, ordem = set(), []

        def visitar(i):
            if i in feito:
                return
            if self.pais[i] >= 0:
                visitar(self.pais[i])
            feito.add(i)
            ordem.append(i)

        for i in range(len(self.pais)):
            visitar(i)
        return ordem

    def _em(self, no, caminho, t):
        c = self.canais.get((no, caminho))
        if c is None:
            return None
        tempos, valores, modo = c
        if t <= tempos[0]:
            return valores[0]
        if t >= tempos[-1]:
            return valores[len(tempos) - 1]
        a, b = 0, len(tempos) - 1
        while b - a > 1:
            m = (a + b) // 2
            a, b = (m, b) if tempos[m] <= t else (a, m)
        if modo == "STEP":
            return valores[a]
        f = (t - tempos[a]) / max(tempos[b] - tempos[a], 1e-9)
        return valores[a].slerp(valores[b], f) if caminho == "rotation" else valores[a].lerp(valores[b], f)

    def mundo(self, t):
        """{nó: (rotação, posição)} no espaço do Blender; `None` = a pose de descanso."""
        saida, escalas = {}, {}
        giro = _GLTF_PARA_BLENDER.to_quaternion()
        for i in self.ordem:
            pos, rot, esc = self.trs[i]
            if t is not None:
                rot = self._em(i, "rotation", t) or rot
                nova = self._em(i, "translation", t)
                pos = pos if nova is None else nova
            p = self.pais[i]
            if p < 0:
                saida[i], escalas[i] = (giro @ rot, giro @ pos), esc.copy()
            else:
                rp, pp = saida[p]
                ep = escalas[p]
                saida[i] = (rp @ rot, pp + rp @ Vector((pos.x * ep.x, pos.y * ep.y, pos.z * ep.z)))
                escalas[i] = Vector((ep.x * esc.x, ep.y * esc.y, ep.z * esc.z))
        return saida


# ─── que osso é este ─────────────────────────────────────────────────────────────────────────────
#
# Papéis: hips, spine, spine1, spine2..., neck, head e, com .L/.R no fim: clavicle, upperarm, forearm, hand, thigh, shin,
# foot, toe e os dedos (thumb1, index1, middle1, ring1, pinky1...).

_ESPINHA = re.compile(r"^(?:spine|chest|upperchest|torso|abdomen|waist|ribcage)")
_DEDOS = {"thumb": "thumb", "index": "index", "middle": "middle", "mid": "middle", "ring": "ring", "pinky": "pinky", "little": "pinky"}
_MEMBROS = {
    "clavicle": "clavicle", "shoulder": "clavicle", "collar": "clavicle", "collarbone": "clavicle",
    "upperarm": "upperarm", "arm": "upperarm", "uparm": "upperarm", "shoulderjoint": "upperarm",
    "forearm": "forearm", "lowerarm": "forearm", "loarm": "forearm", "elbow": "forearm",
    "hand": "hand", "wrist": "hand", "palm": "",
    "thigh": "thigh", "upleg": "thigh", "upperleg": "thigh", "upperthigh": "thigh", "hip": "thigh", "legupper": "thigh",
    "shin": "shin", "calf": "shin", "leg": "perna", "lowerleg": "shin", "knee": "shin", "loleg": "shin", "leglower": "shin",
    "foot": "foot", "ankle": "foot",
    "toe": "toe", "toebase": "toe", "toes": "toe", "ball": "toe", "toe0": "toe",
}
_CENTRO = {
    "hips": "hips", "hip": "hips", "pelvis": "hips", "root": "", "com": "", "cog": "",
    "neck": "neck", "neck1": "neck", "neck01": "neck", "head": "head",
}
# o que nunca é osso de pose: torção, ajuda, roupa, cabelo, alças de controle
_FORA = re.compile(
    r"twist|roll|helper|ik|pole|target|ctrl|control|tweak|mch|vis_|heel|weapon|shield|magic|hair|breast|jaw|eye|tongue|"
    r"skirt|cloth|cape|tail|end$|_end|nub|metacarpal|cme|pec|butt|corrective|socket|camera|holster|quiver|(?<!el)bow$", re.I)


def _lado(nome):
    """(lado, resto do nome). O lado vem no começo, no fim ou no meio, conforme o programa que fez o esqueleto."""
    n = nome
    for padrao, volta in (
        (r"^(left|right)[ _.\-]?(?=[A-Za-z])", ""),
        (r"[ _.\-](left|right)$", ""),
        (r"(left|right)$", ""),
        (r"^([lr])[ _.\-](?=[A-Za-z])", ""),
        (r"[ _.\-]([lr])(?=[ _.\-]|$)", ""),
        (r"^([LR])(?=[A-Z][a-z])", ""),
        (r"^([lr])(?=[A-Z][a-z])", ""),
    ):
        ignorar = 0 if padrao.startswith(("^([LR])", "^([lr])(?=[A-Z]")) else re.I
        m = re.search(padrao, n, ignorar)
        if m:
            lado = "L" if m.group(1)[0] in "lL" else "R"
            return lado, (n[: m.start()] + volta + n[m.end() :])
    return "", n


def papel_do_nome(nome):
    """O papel de um osso pelo nome, ou "" quando o nome não diz."""
    n = nome.split(":")[-1].split("|")[-1]
    n = re.sub(r"\[.*?\]", "", n).strip()  # Skyrim: "NPC L UpperArm [LUar]"
    n = re.sub(r"^mixamorig\d*[ _.\-]*", "", n, flags=re.I)
    n = re.sub(r"^(NPC|Bip0?0?1|Bip|ValveBiped|CC_Base|J_Bip_C|DEF|ORG|Armature|b|Character1)[ _.\-]+", "", n, flags=re.I)
    vrm = re.match(r"^J_Bip_([LR])_(.+)$", nome)
    if vrm:
        n = "%s_%s" % (vrm.group(1), vrm.group(2))
    n = re.sub(r"^Bip0?0?1[ _.\-]+", "", n, flags=re.I)
    n = re.sub(r"[_.]fk(?=[_.]|$)", "", n, flags=re.I)
    lado, resto = _lado(n)
    if _FORA.search(resto):
        return ""
    # "UpperArm" e "upper_arm" ficam iguais
    chave = re.sub(r"[ _.\-]+", "", resto).lower()
    if not chave:
        return ""
    numero = re.search(r"(\d+)$", chave)
    letras = chave[: numero.start()] if numero else chave
    final = ("." + lado) if lado else ""
    if lado:
        # MPFB2: finger1-1.L é o polegar
        m = re.match(r"^finger(\d)[\-_](\d)$", resto.strip(" ._-").lower())
        if m and 1 <= int(m.group(1)) <= 5:
            return "%s%s%s" % (("thumb", "index", "middle", "ring", "pinky")[int(m.group(1)) - 1], m.group(2), final)
        # Skyrim: Finger00 é a primeira parte do polegar; Finger12, a terceira do indicador
        m = re.match(r"^finger(\d)(\d)$", chave)
        if m and int(m.group(1)) < 5:
            return "%s%d%s" % (("thumb", "index", "middle", "ring", "pinky")[int(m.group(1))], int(m.group(2)) + 1, final)
        m = re.match(r"^(?:hand|f|finger)?(thumb|index|middle|mid|ring|pinky|little)(?:finger)?(proximal|intermediate|distal)?(\d*)$", chave)
        if m:
            parte = {"proximal": 1, "intermediate": 2, "distal": 3}.get(m.group(2) or "") or int(m.group(3) or 1)
            return "%s%d%s" % (_DEDOS[m.group(1)], parte, final) if 1 <= parte <= 4 else ""
        if chave in _MEMBROS:
            return _MEMBROS[chave] + final if _MEMBROS[chave] else ""
        if letras in _MEMBROS and _MEMBROS[letras]:
            # MPFB2 divide o membro em 01 e 02: a primeira parte leva o movimento
            return _MEMBROS[letras] + final if int(numero.group(1)) in (0, 1) else ""
        return ""
    if n.lower() == "torso":  # Rigify pronto: move o tronco inteiro
        return "hips"
    if chave in _CENTRO:
        return _CENTRO[chave]
    if letras in _CENTRO and _CENTRO[letras]:
        return _CENTRO[letras] if int(numero.group(1)) in (0, 1) else ""
    if _ESPINHA.match(chave):
        return "spine"
    return ""


def _filhos(pais):
    f = {}
    for i, p in pais.items():
        f.setdefault(p, []).append(i)
    return f


def _ancestrais(i, pais):
    while i is not None:
        yield i
        i = pais.get(i)


def _tamanho(i, filhos):
    pilha, n = [i], 0
    while pilha:
        x = pilha.pop()
        n += 1
        pilha.extend(filhos.get(x, ()))
    return n


def papeis(nomes, pais, posicoes):
    """{papel: osso}. `nomes` e `posicoes` por osso (posições no descanso, Z para cima); `pais` com None na raiz.

    Primeiro pelo nome; o que faltar, pela hierarquia: duas correntes iguais que descem do quadril são as pernas, duas que
    saem do alto do tronco são os braços."""
    achados, espinha = {}, []
    for i in nomes:
        p = papel_do_nome(nomes[i])
        if p == "spine":
            espinha.append(i)
        elif p and (p not in achados or _profundidade(i, pais) < _profundidade(achados[p], pais)):
            achados[p] = i
    filhos = _filhos(pais)
    for lado in (".L", ".R"):
        # "Leg" é a canela no Mixamo (UpLeg, Leg) e a coxa no SOMA (Leg, Shin)
        perna = achados.pop("perna" + lado, None)
        if perna is not None:
            achados.setdefault("shin" + lado if "thigh" + lado in achados or "shin" + lado not in achados else "thigh" + lado, perna)
        for dedo in ("thumb", "index", "middle", "ring", "pinky"):
            # quatro partes: a 4 do Mixamo é só a ponta; no SOMA ela ainda dobra, e a 1 é o osso dentro da palma
            quarta = achados.pop("%s4%s" % (dedo, lado), None)
            if quarta is not None and filhos.get(quarta):
                for k, valor in enumerate([achados.get("%s%d%s" % (dedo, n, lado)) for n in (2, 3)] + [quarta], 1):
                    achados.pop("%s%d%s" % (dedo, k, lado), None)
                    if valor is not None:
                        achados["%s%d%s" % (dedo, k, lado)] = valor
    # "Hip" sem lado foi lido como quadril; Rigify (metarig): o quadril é o primeiro "spine"
    espinha.sort(key=lambda i: _profundidade(i, pais))
    coxas = [achados.get("thigh.L"), achados.get("thigh.R")]
    if "hips" not in achados and all(coxas):
        comum = _comum(coxas[0], coxas[1], pais)
        if comum is not None:
            achados["hips"] = comum
    if achados.get("hips") in espinha:
        espinha.remove(achados["hips"])
    # metarig: spine.004 e .005 são o pescoço, e spine.006, a cabeça; quem segura os braços ainda é tronco
    bracos = [achados.get("clavicle.L") or achados.get("upperarm.L"), achados.get("clavicle.R") or achados.get("upperarm.R")]
    if all(bracos) and espinha:
        peito = _comum(pais.get(bracos[0]), pais.get(bracos[1]), pais)
        acima = [i for i in espinha if peito is not None and i != peito and peito in _ancestrais(i, pais)]
        if acima and "head" not in achados:
            achados["head"] = acima[-1]
            if len(acima) > 1:
                achados.setdefault("neck", acima[0])
        espinha = [i for i in espinha if i not in acima]
    for k, i in enumerate(espinha):
        achados["spine%d" % k if k else "spine"] = i
    _pela_hierarquia(achados, nomes, pais, filhos, posicoes)
    return achados


def _profundidade(i, pais):
    return sum(1 for _ in _ancestrais(i, pais))


def _comum(a, b, pais):
    if a is None or b is None:
        return None
    da = set(_ancestrais(a, pais))
    return next((i for i in _ancestrais(b, pais) if i in da), None)


def _corrente(i, filhos):
    """O caminho de `i` até a ponta, sempre pelo ramo maior."""
    c = [i]
    while filhos.get(c[-1]):
        c.append(max(filhos[c[-1]], key=lambda f: _tamanho(f, filhos)))
    return c


def _pela_hierarquia(achados, nomes, pais, filhos, pos):
    pernas_ok = all(k in achados for k in ("thigh.L", "shin.L", "foot.L", "thigh.R", "shin.R", "foot.R"))
    bracos_ok = all(k in achados for k in ("upperarm.L", "forearm.L", "hand.L", "upperarm.R", "forearm.R", "hand.R"))
    if pernas_ok and bracos_ok and "hips" in achados:
        return
    altura = [p.z for p in pos.values()]
    if len(altura) < 8:
        return
    baixo, alto = min(altura), max(altura)
    if alto - baixo < 1e-6:
        return

    def rel(i):
        return (pos[i].z - baixo) / (alto - baixo)

    def pares(de):
        """Os dois ramos parecidos de um osso: (esquerdo, direito) sem saber ainda qual é qual."""
        fs = [f for f in filhos.get(de, ()) if len(_corrente(f, filhos)) >= 3]
        for a in range(len(fs)):
            for b in range(a + 1, len(fs)):
                ta, tb = _tamanho(fs[a], filhos), _tamanho(fs[b], filhos)
                if abs(ta - tb) <= max(2, 0.2 * max(ta, tb)) and (pos[fs[a]] - pos[fs[b]]).length > 1e-4 and abs(pos[fs[a]].z - pos[fs[b]].z) < 0.05 * (alto - baixo):
                    yield fs[a], fs[b]

    pernas = bracos = None
    for i in sorted(nomes, key=lambda i: _profundidade(i, pais)):
        for a, b in pares(i):
            fim = min(rel(x) for x in _corrente(a, filhos))
            if fim < 0.12 and pernas is None:
                pernas = (i, a, b)
            elif fim >= 0.12 and rel(a) > 0.55 and bracos is None and len(_corrente(a, filhos)) >= 3:
                bracos = (i, a, b)
    if pernas and "hips" not in achados:
        achados["hips"] = pernas[0]
    quadril = achados.get("hips")
    if quadril is None:
        return

    def esquerda(a, b):
        """O lado: pelo que o nome já disse; sem isso, pelo pé (a ponta fica à frente do tornozelo)."""
        for x, y in ((a, b), (b, a)):
            if any(papel_do_nome(nomes[k]).endswith(".L") for k in _corrente(x, filhos)):
                return x, y
        if pernas:
            c = _corrente(pernas[1], filhos)
            frente = (pos[c[-1]] - pos[c[min(2, len(c) - 1)]]) if len(c) > 3 else Vector((0, -1, 0))
            frente.z = 0
            if frente.length > 1e-5:
                # Z para cima: a esquerda de quem olha para a frente f é Z x f
                para_l = Vector((0, 0, 1)).cross(frente)
                return (a, b) if (pos[a] - pos[b]).dot(para_l) > 0 else (b, a)
        return (a, b) if pos[a].x > pos[b].x else (b, a)

    if pernas and not pernas_ok:
        for lado, raiz in zip("LR", esquerda(pernas[1], pernas[2])):
            for papel, osso in zip(("thigh", "shin", "foot", "toe"), _corrente(raiz, filhos)):
                achados.setdefault("%s.%s" % (papel, lado), osso)
    if bracos and not bracos_ok:
        for lado, raiz in zip("LR", esquerda(bracos[1], bracos[2])):
            c = _corrente(raiz, filhos)
            # com quatro ou mais, o primeiro costuma ser a clavícula: é bem mais curta que o braço
            tem = len(c) >= 4 and (pos[c[1]] - pos[c[0]]).length < 0.8 * (pos[c[2]] - pos[c[1]]).length
            ordem = ("clavicle", "upperarm", "forearm", "hand") if tem else ("upperarm", "forearm", "hand")
            for papel, osso in zip(ordem, c):
                achados.setdefault("%s.%s" % (papel, lado), osso)
        if "spine" not in achados:
            tronco = [i for i in _ancestrais(bracos[0], pais) if i != quadril and quadril in _ancestrais(i, pais)]
            for k, i in enumerate(reversed(tronco)):
                achados.setdefault("spine%d" % k if k else "spine", i)
        if "head" not in achados:
            resto = [f for f in filhos.get(bracos[0], ()) if f not in bracos[1:] and rel(f) > rel(bracos[1]) - 0.05]
            if resto:
                c = _corrente(max(resto, key=rel), filhos)
                if len(c) > 1:
                    achados.setdefault("neck", c[0])
                achados["head"] = c[1] if len(c) > 1 else c[0]


# ─── ligar os dois ───────────────────────────────────────────────────────────────────────────────


def _espinhas(p):
    return sorted((k for k in p if re.match(r"^spine\d*$", k)), key=lambda k: int(k[5:] or 0))


def _ligar(origem, destino):
    """{osso do personagem: nó do GLB}. O tronco se reparte pela altura: 3 ossos num lado e 5 no outro também servem."""
    pares = {}
    for papel, osso in destino.items():
        if papel in origem and not papel.startswith("spine"):
            pares[osso] = origem[papel]
    eo, ed = _espinhas(origem), _espinhas(destino)
    for k, papel in enumerate(ed):
        if eo:
            # o último do destino pega o último da origem: é ele que segura os braços
            i = round((k + 1) * len(eo) / len(ed)) - 1
            pares[destino[papel]] = origem[eo[max(0, min(len(eo) - 1, i))]]
    return pares


def _base(cima, esquerda):
    """A rotação que leva o corpo a olhar para -Y com o Z para cima, a partir de onde fica o alto e a esquerda dele."""
    z = cima.normalized()
    x = (esquerda - z * esquerda.dot(z))
    if x.length < 1e-6:
        return Quaternion()
    x.normalize()
    y = z.cross(x)
    return Matrix((x, y, z)).to_quaternion()  # linhas = eixos do corpo: leva do espaço dele para o comum


def _frente(p, pos, cima):
    for papel in ("thigh", "upperarm", "clavicle", "hand"):
        a, b = p.get(papel + ".L"), p.get(papel + ".R")
        if a is not None and b is not None and (pos[a] - pos[b]).length > 1e-6:
            return _base(cima, pos[a] - pos[b])
    return _base(cima, Vector((1, 0, 0)))


# para onde cada osso aponta: o osso seguinte do membro
_SEGUINTE = {"upperarm": ("forearm",), "forearm": ("hand",), "hand": ("middle1", "index1", "ring1"), "thigh": ("shin",), "shin": ("foot",)}
for _d in ("thumb", "index", "middle", "ring", "pinky"):
    _SEGUINTE[_d + "1"], _SEGUINTE[_d + "2"] = (_d + "2",), (_d + "3",)


def _direcao(papel, p, pos):
    nome, _, lado = papel.partition(".")
    for s in _SEGUINTE.get(nome, ()):
        k = "%s.%s" % (s, lado)
        if k in p:
            d = pos[p[k]] - pos[p[papel]]
            if d.length > 1e-6:
                return d.normalized(), k
    return None, None


def _palma(papel, p, pos):
    """O eixo que atravessa a mão, do indicador ao mínimo: com ele a mão não gira em torno do antebraço."""
    lado = papel.partition(".")[2]
    a, b = p.get("index1." + lado), p.get("pinky1." + lado) or p.get("ring1." + lado)
    if papel.startswith("hand") and a is not None and b is not None and (pos[a] - pos[b]).length > 1e-6:
        return pos[b] - pos[a]
    return None


def _quadro(dir_, lateral):
    y = dir_.normalized()
    x = lateral - y * lateral.dot(y)
    if x.length < 1e-6:
        return None
    x.normalize()
    return Matrix((x, y, x.cross(y))).transposed().to_quaternion()


def _alinhar(papeis_o, pos_o, giro_o, papeis_d, pos_d, giro_d):
    """Por papel do destino, a rotação que leva a pose de descanso dele à da origem (braço em A contra braço em T).

    Só nos membros: tronco, cabeça e pés ficam como foram modelados, senão o personagem mudaria de postura."""
    saida = {}
    ordem = ["upperarm", "forearm", "hand", "thigh", "shin"] + [d + n for d in ("thumb", "index", "middle", "ring", "pinky") for n in "123"]
    for lado in "LR":
        for nome in ordem:
            papel = "%s.%s" % (nome, lado)
            if papel not in papeis_o or papel not in papeis_d:
                continue
            anterior = None
            if nome == "forearm":
                anterior = saida.get("upperarm." + lado)
            elif nome == "hand":
                anterior = saida.get("forearm." + lado)
            elif nome == "shin":
                anterior = saida.get("thigh." + lado)
            elif nome[-1] in "123":
                anterior = saida.get("hand." + lado) if nome[-1] == "1" else saida.get("%s%d.%s" % (nome[:-1], int(nome[-1]) - 1, lado))
            anterior = anterior or Quaternion()
            do, _ = _direcao(papel, papeis_o, pos_o)
            dd, _ = _direcao(papel, papeis_d, pos_d)
            if do is None or dd is None:
                saida[papel] = anterior
                continue
            do, dd = giro_o @ do, giro_d @ dd
            lo, ld = _palma(papel, papeis_o, pos_o), _palma(papel, papeis_d, pos_d)
            if lo is not None and ld is not None:
                qo, qd = _quadro(do, giro_o @ lo), _quadro(dd, giro_d @ ld)
                if qo is not None and qd is not None:
                    saida[papel] = qo @ qd.inverted()
                    continue
            # parte do que o osso de cima já girou: o que falta é o menor giro, sem torcer
            saida[papel] = (anterior @ dd).rotation_difference(do) @ anterior
    return saida


def _pernas(p, pos):
    total, n = 0.0, 0
    for lado in "LR":
        c = [p.get("%s.%s" % (k, lado)) for k in ("thigh", "shin", "foot")]
        if all(x is not None for x in c):
            total += (pos[c[1]] - pos[c[0]]).length + (pos[c[2]] - pos[c[1]]).length
            n += 1
    return total / n if n else 0.0


# ─── gravar a ação ───────────────────────────────────────────────────────────────────────────────


def _criar_acao(nome, obj):
    """(ação, onde ficam as curvas, slot). No 4.4 a ação ganhou camadas e slots; no 5.0 o jeito antigo saiu."""
    acao = bpy.data.actions.new(nome)
    if hasattr(acao, "slots") and hasattr(acao, "layers"):
        slot = acao.slots.new(id_type="OBJECT", name=obj.name)
        tira = acao.layers.new("Movimento").strips.new(type="KEYFRAME")
        saco = tira.channelbag(slot, ensure=True)
        return acao, saco, slot
    return acao, acao, None


def _curva(saco, caminho, eixo, quadros, valores, grupo):
    fc = saco.fcurves.new(caminho, index=eixo)
    fc.keyframe_points.add(len(quadros))
    co = [0.0] * (2 * len(quadros))
    co[0::2], co[1::2] = quadros, valores
    fc.keyframe_points.foreach_set("co", co)
    fc.keyframe_points.foreach_set("interpolation", [1] * len(quadros))  # linear: há uma chave por quadro
    fc.update()
    try:
        g = saco.groups.get(grupo) or saco.groups.new(grupo)
        fc.group = g
    except (AttributeError, RuntimeError, TypeError):
        pass  # só organização na tela


def _caminho(nome, prop):
    return 'pose.bones["%s"].%s' % (bpy.utils.escape_identifier(nome), prop)


def _ligar_acao(obj, acao, slot):
    ad = obj.animation_data_create()
    if ad.use_tweak_mode:
        raise ErroMovimento("Saia da edição de faixa no editor NLA (Tab) e tente de novo")
    anterior = ad.action
    if anterior is not None and anterior != acao and not anterior.use_fake_user and anterior.users <= 1:
        anterior.use_fake_user = True  # sem isto o Blender a descartaria ao salvar
    ad.action = acao
    if slot is not None and hasattr(ad, "action_slot"):
        ad.action_slot = slot


# ─── aplicar ─────────────────────────────────────────────────────────────────────────────────────


def _achar_armadura(nome):
    if nome:
        obj = bpy.data.objects.get(nome)
        if obj is None:
            obj = next((o for o in bpy.data.objects if o.type == "ARMATURE" and o.data.name == nome), None)
        if obj is not None and obj.type != "ARMATURE":
            obj = obj.find_armature()  # deram o nome do corpo
        if obj is None:
            raise ErroMovimento('Não há esqueleto chamado "%s" neste arquivo' % nome)
        return obj
    ativo = getattr(bpy.context, "active_object", None)
    if ativo is not None:
        if ativo.type == "ARMATURE":
            return ativo
        dono = ativo.find_armature()
        if dono is not None:
            return dono
    todos = [o for o in bpy.context.scene.objects if o.type == "ARMATURE"]
    if not todos:
        raise ErroMovimento("Este arquivo não tem nenhum esqueleto: o personagem precisa ter ossos")
    # com mais de um, o que segura mais malhas; empatou, o que tem mais ossos
    return max(todos, key=lambda a: (sum(1 for o in bpy.data.objects if o.type == "MESH" and o.find_armature() == a), len(a.data.bones)))


def _tem_controle(obj, ossos):
    """O osso (ou algum acima dele) tem restrição: a conta direta não basta, é preciso perguntar ao Blender."""
    for nome in ossos:
        pb = obj.pose.bones[nome]
        while pb is not None:
            if any(not c.mute and c.influence > 0 for c in pb.constraints):
                return True
            pb = pb.parent
    return False


def _rigify(obj, nomes):
    """Num Rigify já gerado, os ossos que se animam são os FK."""
    if "upper_arm_fk.L" not in obj.pose.bones:
        return nomes
    bons = {}
    for i, n in nomes.items():
        b = n.lower()
        if b in {"torso", "chest", "neck", "head"} or b.startswith("shoulder.") or re.match(r"^(upper_arm|forearm|hand|thigh|shin|foot)_fk\.[lr]$", b) or b.startswith("toe_fk.") \
                or re.match(r"^(thumb|f_index|f_middle|f_ring|f_pinky)\.0[123]\.[lr]$", b):
            bons[i] = n
    return bons


def aplicar(glb, armadura=None, nome="Movimento", *, no_lugar=False, escala_auto=True, mapa=None, inicio=1, fps=None):
    """Grava a animação do `glb` como ação NOVA no esqueleto `armadura` (None = o selecionado ou o principal da cena).

    no_lugar     tira o deslocamento: o personagem se mexe sem sair do lugar (sobe e desce continua)
    escala_auto  ajusta o deslocamento ao tamanho das pernas dele; False = em metros, como no vídeo
    mapa         {osso do personagem: osso do GLB, ou None para deixar de fora}: vale mais que a escolha automática
    inicio       o primeiro quadro da ação
    fps          quadros por segundo da ação; None = os da cena

    Devolve {"acao", "armadura", "ligados": {osso: osso do GLB}, "sem_par", "avisos", "quadros", "inicio", "fim", "escala"}.
    Levanta ErroMovimento, com o motivo, sem ter mudado nada."""
    fonte = Fonte(glb)
    obj = _achar_armadura(armadura)
    if getattr(obj, "library", None) is not None and getattr(obj, "override_library", None) is None:
        raise ErroMovimento("O esqueleto vem de outro arquivo (vinculado): crie uma substituição de biblioteca antes")
    avisos = []
    cena = bpy.context.scene
    fps = float(fps or cena.render.fps / cena.render.fps_base)
    if not (1 <= fps <= 240):
        raise ErroMovimento("Quadros por segundo fora do limite (1 a 240)")

    # ── os dois esqueletos em descanso ──
    mundo_o = fonte.descanso
    nomes_o = {i: fonte.nomes[i] for i in fonte.juntas}
    pos_o = {i: mundo_o[i][1] for i in nomes_o}
    pais_o = {}
    for i in nomes_o:
        p = fonte.pais[i]
        while p >= 0 and p not in nomes_o:
            p = fonte.pais[p]
        pais_o[i] = p if p >= 0 else None
    ossos = obj.data.bones
    # em pé no mundo, qualquer que seja a rotação do objeto; as contas dos ossos ficam no espaço dele
    giro_obj = obj.matrix_world.to_quaternion()
    escala_obj = sum(abs(x) for x in obj.matrix_world.to_scale()) / 3 or 1.0
    nomes_d = _rigify(obj, {b.name: b.name for b in ossos})
    pos_d = {b.name: b.head_local.copy() for b in ossos}
    pos_mundo = {n: giro_obj @ pos_d[n] for n in pos_d}
    pais_d = {}
    for n in nomes_d:
        p = ossos[n].parent
        while p is not None and p.name not in nomes_d:
            p = p.parent
        pais_d[n] = p.name if p is not None else None
    papeis_o = papeis(nomes_o, pais_o, pos_o)
    papeis_d = papeis(nomes_d, pais_d, pos_mundo)

    pares = _ligar(papeis_o, papeis_d)
    # nomes iguais dos dois lados (o próprio esqueleto do GLB, ou um que o copiou) ligam direto
    por_nome = {n: i for i, n in nomes_o.items()}
    usados = set(pares)
    if sum(1 for n in nomes_d if n in por_nome) >= 0.8 * len(nomes_o):
        for n in nomes_d:
            if n in por_nome and n not in usados:
                pares[n] = por_nome[n]
    for osso, de in (mapa or {}).items():
        if osso not in ossos:
            avisos.append('O mapa cita o osso "%s", que o personagem não tem' % osso)
        elif not de:
            pares.pop(osso, None)
        elif de in por_nome:
            pares[osso] = por_nome[de]
        else:
            avisos.append('O mapa cita "%s", que não existe no movimento' % de)
    if "hips" not in papeis_o:
        raise ErroMovimento("Não achei o quadril no movimento: o .glb precisa ter um esqueleto de pessoa")
    no_quadril = papeis_o["hips"]
    if sum(1 for p in pares.values() if p != no_quadril) < 4:
        raise ErroMovimento("Só %d ossos deste esqueleto foram reconhecidos: informe a ligação dos ossos (mapa)" % len(pares))

    # Skyrim: a espinha não é filha do quadril, e sim do osso acima dos dois. É esse que leva o corpo todo.
    quadril = next((o for o, i in pares.items() if i == no_quadril), None)
    raiz = quadril
    tronco = papeis_d.get("spine")
    if quadril is not None and tronco is not None:
        comum = _comum(quadril, tronco, {b.name: (b.parent.name if b.parent else None) for b in ossos})
        if comum is not None and comum != quadril and comum not in pares:
            raiz = comum
            pares[comum] = no_quadril
    if raiz is None:
        avisos.append("O quadril do personagem não foi reconhecido: os membros se mexem, mas o corpo não se desloca")

    # ── as contas que valem para todos os quadros ──
    cima_local = giro_obj.inverted() @ Vector((0, 0, 1))
    giro_o = _frente(papeis_o, pos_o, Vector((0, 0, 1)))
    giro_d = _frente(papeis_d, pos_d, cima_local)
    volta_d = giro_d.inverted()
    alinhado = _alinhar(papeis_o, pos_o, giro_o, papeis_d, pos_d, giro_d)
    papel_de = {osso: papel for papel, osso in papeis_d.items()}
    descanso_d = {b.name: b.matrix_local.to_quaternion() for b in ossos}
    # rotação final = (o giro da origem desde o descanso, no espaço comum) · alinhamento · descanso do destino
    antes, depois = {}, {}
    for osso, i in pares.items():
        antes[osso] = (volta_d @ giro_o, i)
        a = alinhado.get(papel_de.get(osso, ""), Quaternion())
        depois[osso] = giro_o.inverted() @ a @ giro_d @ descanso_d[osso]
    inv_descanso = {i: mundo_o[i][0].inverted() for i in set(pares.values())}
    perna_o, perna_d = _pernas(papeis_o, pos_o), _pernas(papeis_d, pos_d)
    if escala_auto and perna_o > 1e-6 and perna_d > 1e-6:
        escala = perna_d / perna_o
    else:
        escala = 1.0 / escala_obj
        if escala_auto:
            avisos.append("Não deu para medir as pernas: o deslocamento ficou em metros, como no vídeo")

    ordem = []  # do pai para o filho, com tudo o que fica entre os ossos ligados
    necessarios = set()
    for osso in pares:
        b = ossos[osso]
        while b is not None:
            necessarios.add(b.name)
            b = b.parent
    pilha = [b for b in ossos if b.parent is None]
    while pilha:
        b = pilha.pop()
        if b.name in necessarios:
            ordem.append(b)
            pilha.extend(b.children)
    if raiz is not None and ossos[raiz].use_connect and ossos[raiz].parent is not None:
        avisos.append('O osso "%s" é preso ao pai: o corpo não se desloca' % raiz)

    n = max(1, int(round(fonte.duracao * fps)) + 1)
    # um pouco a mais no fim por arredondamento não pode virar quadro repetido
    tempos = [min(k / fps, fonte.duracao) for k in range(n)]
    quadros = [float(inicio + k) for k in range(n)]
    pb = obj.pose.bones
    parados = {b.name: pb[b.name].matrix_basis.copy() for b in ordem if b.name not in pares}
    controle = _tem_controle(obj, pares)
    chaves_ik = [(b.name, prop) for b in pb for prop in ("IK_FK",) if prop in b.keys()] if "upper_arm_fk.L" in pb else []

    p0 = mundo_o[no_quadril][1]
    inicio_o = fonte.mundo(0.0)[no_quadril][1]

    def alvo(t):
        """{osso: matriz no espaço do esqueleto, só a rotação}, e a posição do osso raiz."""
        m = fonte.mundo(t)
        rot = {}
        for osso, (a, i) in antes.items():
            rot[osso] = a @ (m[i][0] @ inv_descanso[i]) @ depois[osso]
        onde = None
        if raiz is not None:
            d = m[no_quadril][1] - inicio_o
            d.z = m[no_quadril][1].z - p0.z  # a altura é contada do descanso (de pé); o chão, do primeiro quadro
            if no_lugar:
                d.x = d.y = 0.0
            onde = pos_d[raiz] + (volta_d @ (giro_o @ d)) * escala
        return rot, onde

    bases = {osso: [] for osso in pares}
    if controle:
        avisos.append("Este esqueleto tem controles com restrições: a gravação é mais lenta, e o resultado pede conferência")
        _gravar_pelo_blender(obj, ordem, pares, raiz, tempos, alvo, bases, chaves_ik)
    else:
        for t in tempos:
            rot, onde = alvo(t)
            pose = {}
            for b in ordem:
                pai = b.parent
                extra = {"parent_matrix": pose[pai.name], "parent_matrix_local": pai.matrix_local} if pai is not None else {}
                if b.name in pares:
                    # a posição é a que o pai manda: osso não estica; só a raiz se desloca
                    solto = b.convert_local_to_pose(Matrix.Identity(4), b.matrix_local, **extra)
                    m = rot[b.name].to_matrix().to_4x4()
                    m.translation = onde if b.name == raiz else solto.translation
                    base = b.convert_local_to_pose(m, b.matrix_local, invert=True, **extra)
                    loc, giro, _ = base.decompose()
                    bases[b.name].append((loc, giro))
                    limpa = giro.to_matrix().to_4x4()
                    if b.name == raiz:
                        limpa.translation = loc
                    pose[b.name] = b.convert_local_to_pose(limpa, b.matrix_local, **extra)
                else:
                    pose[b.name] = b.convert_local_to_pose(parados[b.name], b.matrix_local, **extra)

    # ── gravar ──
    acao, saco, slot = _criar_acao(nome or fonte.nome or "Movimento", obj)
    try:
        for osso, valores in bases.items():
            _gravar_osso(saco, pb[osso], valores, quadros, osso == raiz)
        for dono, prop in chaves_ik:
            caminho = 'pose.bones["%s"]["%s"]' % (bpy.utils.escape_identifier(dono), prop)
            _curva(saco, caminho, 0, quadros[:1], [1.0], dono)
        if hasattr(acao, "use_frame_range"):
            acao.use_frame_range = True
            acao.frame_start, acao.frame_end = quadros[0], max(quadros[-1], quadros[0] + 1)
            if fonte.repetir and hasattr(acao, "use_cyclic"):
                acao.use_cyclic = True
        _ligar_acao(obj, acao, slot)
    except Exception:
        bpy.data.actions.remove(acao)
        raise

    sem_par = sorted(b.name for b in ossos if b.name in nomes_d and b.use_deform and b.name not in pares)
    faltam = [k for k in ("upperarm.L", "upperarm.R", "forearm.L", "forearm.R", "thigh.L", "thigh.R", "shin.L", "shin.R") if papeis_d.get(k) not in pares]
    if faltam:
        avisos.append("Sem par no personagem: " + ", ".join(faltam))
    if sum(1 for c in "LR" if "hand." + c in papeis_d) and not any(k[:-3] in ("index", "middle") for k in papeis_o if k[-1] in "LR"):
        avisos.append("O movimento não traz os dedos: eles ficam como estão")
    return {
        "acao": acao.name,
        "armadura": obj.name,
        "ligados": {o: fonte.nomes[i] for o, i in sorted(pares.items())},
        "sem_par": sem_par,
        "avisos": avisos,
        "quadros": n,
        "inicio": int(quadros[0]),
        "fim": int(quadros[-1]),
        "escala": escala,
    }


def _gravar_pelo_blender(obj, ordem, pares, raiz, tempos, alvo, bases, chaves_ik):
    """Com restrições no caminho, quem sabe onde o osso vai parar é o Blender: põe a pose, atualiza e lê de volta.

    A pose, a ação e as chaves de controle voltam ao que eram no fim."""
    pb = obj.pose.bones
    niveis = {}
    for b in ordem:
        if b.name in pares:
            niveis.setdefault(sum(1 for _ in b.parent_recursive), []).append(b.name)
    ad = obj.animation_data
    antes_acao = ad.action if ad else None
    antes_slot = getattr(ad, "action_slot", None) if ad else None
    if ad and ad.use_tweak_mode:
        raise ErroMovimento("Saia da edição de faixa no editor NLA (Tab) e tente de novo")
    poses = {b.name: b.matrix_basis.copy() for b in pb}
    ik = {(d, p): pb[d][p] for d, p in chaves_ik}
    nla = ad.use_nla if ad else None
    try:
        if ad:
            ad.action = None
            ad.use_nla = False
        for d, p in chaves_ik:
            pb[d][p] = type(ik[(d, p)])(1)
        for t in tempos:
            rot, onde = alvo(t)
            for nivel in sorted(niveis):
                for nome in niveis[nivel]:
                    pb[nome].matrix_basis = Matrix.Identity(4)
                bpy.context.view_layer.update()
                for nome in niveis[nivel]:
                    m = rot[nome].to_matrix().to_4x4()
                    m.translation = onde if nome == raiz else pb[nome].matrix.translation
                    pb[nome].matrix = m
                    loc, giro, _ = pb[nome].matrix_basis.decompose()
                    limpa = giro.to_matrix().to_4x4()
                    if nome == raiz:
                        limpa.translation = loc
                    pb[nome].matrix_basis = limpa
                    bases[nome].append((loc, giro))
                bpy.context.view_layer.update()
    finally:
        for nome, m in poses.items():
            pb[nome].matrix_basis = m
        for (d, p), v in ik.items():
            pb[d][p] = v
        if ad:
            ad.use_nla = nla
            ad.action = antes_acao
            if antes_acao is not None and antes_slot is not None:
                ad.action_slot = antes_slot
        bpy.context.view_layer.update()


def _gravar_osso(saco, pb, valores, quadros, com_posicao):
    """As curvas no modo de rotação que o osso já usa: trocar o modo mudaria o personagem."""
    nome, modo = pb.name, pb.rotation_mode
    if modo == "QUATERNION":
        linhas, ultimo = [], None
        for _, q in valores:
            q = q.normalized()
            if ultimo is not None and ultimo.dot(q) < 0:
                q.negate()
            linhas.append(q)
            ultimo = q
        prop, eixos = "rotation_quaternion", 4
    elif modo == "AXIS_ANGLE":
        linhas, ultimo = [], None
        for _, q in valores:
            if ultimo is not None and ultimo.dot(q) < 0:
                q = -q
            ultimo = q
            angulo = 2 * math.atan2(Vector((q.x, q.y, q.z)).length, q.w)
            eixo = Vector((q.x, q.y, q.z))
            eixo = eixo.normalized() if eixo.length > 1e-8 else Vector((0, 1, 0))
            linhas.append((angulo, eixo.x, eixo.y, eixo.z))
        prop, eixos = "rotation_axis_angle", 4
    else:
        linhas, ultimo = [], None
        for _, q in valores:
            ultimo = q.to_euler(modo, ultimo) if ultimo is not None else q.to_euler(modo)
            linhas.append(ultimo)
        prop, eixos = "rotation_euler", 3
    for e in range(eixos):
        _curva(saco, _caminho(nome, prop), e, quadros, [l[e] for l in linhas], nome)
    if com_posicao:
        for e in range(3):
            _curva(saco, _caminho(nome, "location"), e, quadros, [loc[e] for loc, _ in valores], nome)


def criar_esqueleto(glb, nome="Movimento"):
    """Sem personagem: um esqueleto novo com as medidas do GLB, já pronto para receber a animação. Devolve o nome do objeto."""
    fonte = Fonte(glb)
    dados = bpy.data.armatures.new(nome)
    obj = bpy.data.objects.new(nome, dados)
    bpy.context.scene.collection.objects.link(obj)
    if bpy.context.mode != "OBJECT":
        bpy.ops.object.mode_set(mode="OBJECT")
    for o in bpy.context.selected_objects:
        o.select_set(False)
    bpy.context.view_layer.objects.active = obj
    obj.select_set(True)
    bpy.ops.object.mode_set(mode="EDIT")
    try:
        novos = {}
        for i in fonte.ordem:
            if i not in fonte.juntas:
                continue
            e = dados.edit_bones.new(fonte.nomes[i])
            e.head = fonte.descanso[i][1]
            filhos = [f for f in fonte.juntas if fonte.pais[f] == i]
            pai = novos.get(fonte.pais[i])
            if filhos:
                # aponta para o filho que continua o corpo: o do meio (na mão, o dedo médio; no peito, o pescoço)
                meio = sum((fonte.descanso[f][1] for f in filhos), Vector()) / len(filhos)
                e.tail = min((fonte.descanso[f][1] for f in filhos), key=lambda p: (p - meio).length)
            else:
                e.tail = e.head + ((pai.tail - pai.head) * 0.5 if pai is not None else Vector((0, 0, 0.1)))
            if (e.tail - e.head).length < 1e-3:
                e.tail = e.head + Vector((0, 0, 0.02))
            if pai is not None:
                e.parent = pai
            novos[i] = e
    finally:
        bpy.ops.object.mode_set(mode="OBJECT")
    return obj.name


# ─── add-on ──────────────────────────────────────────────────────────────────────────────────────


class MOVIMENTO_OT_aplicar(bpy.types.Operator):
    """Aplica a animação de um .glb ao esqueleto selecionado, como ação nova"""

    bl_idname = "movimento.aplicar"
    bl_label = "Aplicar movimento"
    bl_options = {"REGISTER", "UNDO"}

    filepath: bpy.props.StringProperty(subtype="FILE_PATH", options={"SKIP_SAVE"})
    filter_glob: bpy.props.StringProperty(default="*.glb", options={"HIDDEN"})
    nome: bpy.props.StringProperty(name="Nome", description="Da ação; vazio = o nome que vem no arquivo")
    no_lugar: bpy.props.BoolProperty(name="No lugar", description="O personagem se mexe sem sair do lugar")
    escala_auto: bpy.props.BoolProperty(name="Ajustar às pernas", default=True, description="O passo fica do tamanho do personagem")
    inicio: bpy.props.IntProperty(name="Primeiro quadro", default=1)

    def invoke(self, context, event):
        context.window_manager.fileselect_add(self)
        return {"RUNNING_MODAL"}

    def execute(self, context):
        try:
            ativo = context.active_object
            r = aplicar(self.filepath, ativo.name if ativo and ativo.type == "ARMATURE" else None, self.nome,
                        no_lugar=self.no_lugar, escala_auto=self.escala_auto, inicio=self.inicio)
        except ErroMovimento as e:
            self.report({"ERROR"}, str(e))
            return {"CANCELLED"}
        _mostrar(context.scene, r)
        for a in r["avisos"]:
            self.report({"WARNING"}, a)
        self.report({"INFO"}, 'Ação "%s": %d ossos ligados, %d quadros' % (r["acao"], len(r["ligados"]), r["quadros"]))
        return {"FINISHED"}


class MOVIMENTO_OT_esqueleto(bpy.types.Operator):
    """Cria um esqueleto com as medidas da pessoa do vídeo, já animado"""

    bl_idname = "movimento.esqueleto"
    bl_label = "Trazer só o esqueleto"
    bl_options = {"REGISTER", "UNDO"}

    filepath: bpy.props.StringProperty(subtype="FILE_PATH", options={"SKIP_SAVE"})
    filter_glob: bpy.props.StringProperty(default="*.glb", options={"HIDDEN"})

    def invoke(self, context, event):
        context.window_manager.fileselect_add(self)
        return {"RUNNING_MODAL"}

    def execute(self, context):
        try:
            r = aplicar(self.filepath, criar_esqueleto(self.filepath), "")
        except ErroMovimento as e:
            self.report({"ERROR"}, str(e))
            return {"CANCELLED"}
        _mostrar(context.scene, r)
        return {"FINISHED"}


class MOVIMENTO_PT_painel(bpy.types.Panel):
    bl_label = "Aplicar movimento"
    bl_idname = "MOVIMENTO_PT_painel"
    bl_space_type = "VIEW_3D"
    bl_region_type = "UI"
    bl_category = "Movimento"

    def draw(self, context):
        c = self.layout.column()
        ativo = context.active_object
        if ativo is not None and ativo.type == "ARMATURE":
            c.label(text=ativo.name, icon="ARMATURE_DATA")
        else:
            c.label(text="Selecione o esqueleto", icon="INFO")
        c.operator("movimento.aplicar", icon="ARMATURE_DATA")
        c.operator("movimento.esqueleto", icon="ADD")
        c.label(text="Cria uma ação nova; as outras ficam.")


_CLASSES = (MOVIMENTO_OT_aplicar, MOVIMENTO_OT_esqueleto, MOVIMENTO_PT_painel)


def register():
    for c in _CLASSES:
        bpy.utils.register_class(c)


def unregister():
    for c in reversed(_CLASSES):
        bpy.utils.unregister_class(c)


# ─── linha de comando ────────────────────────────────────────────────────────────────────────────


def _mostrar(cena, r):
    cena.frame_start, cena.frame_end = r["inicio"], max(r["fim"], r["inicio"] + 1)
    cena.frame_set(r["inicio"])


def _tentar(*formas):
    """O primeiro operador que existir nesta versão do Blender."""
    for op, args in formas:
        try:
            return op(**args)
        except AttributeError:
            continue
    raise ErroMovimento("Este Blender não abre ou não grava esse formato")


def _trazer(caminho):
    ext = os.path.splitext(caminho)[1].lower()
    if ext == ".blend":
        bpy.ops.wm.open_mainfile(filepath=caminho, load_ui=False, use_scripts=False)
        return
    # sem o cubo, a câmera e a luz do arquivo inicial
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o, do_unlink=True)
    if ext in {".glb", ".gltf", ".vrm"}:
        bpy.ops.import_scene.gltf(filepath=caminho)
    elif ext == ".fbx":
        _tentar((bpy.ops.import_scene.fbx, {"filepath": caminho}), (bpy.ops.wm.fbx_import, {"filepath": caminho}))
    else:
        raise ErroMovimento("Personagem em formato que não é lido: use .blend, .glb, .gltf, .vrm ou .fbx")


def _gravar(caminho, obj):
    ext = os.path.splitext(caminho)[1].lower()
    if os.path.exists(caminho):
        raise ErroMovimento("Já existe um arquivo em %s: nada foi sobrescrito" % caminho)
    if ext == ".blend":
        bpy.ops.wm.save_as_mainfile(filepath=caminho, check_existing=False, copy=True)
        return
    # nos outros formatos, só o personagem: o esqueleto e o que está preso a ele
    for o in bpy.context.selected_objects:
        o.select_set(False)
    for o in bpy.context.view_layer.objects:
        if o == obj or o.parent == obj or (o.type == "MESH" and o.find_armature() == obj):
            o.hide_set(False)
            o.select_set(True)
    bpy.context.view_layer.objects.active = obj
    if ext == ".glb":
        bpy.ops.export_scene.gltf(filepath=caminho, export_format="GLB", use_selection=True, export_animations=True,
                                  export_animation_mode="ACTIVE_ACTIONS")
    elif ext == ".fbx":
        bpy.ops.export_scene.fbx(filepath=caminho, use_selection=True, add_leaf_bones=False, bake_anim=True,
                                 bake_anim_use_all_actions=False, bake_anim_use_nla_strips=False, path_mode="COPY", embed_textures=True)
    else:
        raise ErroMovimento("Saída em formato que não é gravado: use .blend, .glb ou .fbx")


def principal(argumentos):
    import argparse

    p = argparse.ArgumentParser(prog="movimento.py", description="Leva a animação de um GLB para o esqueleto do personagem.")
    p.add_argument("--glb", required=True)
    p.add_argument("--personagem", help=".blend, .glb, .gltf, .vrm ou .fbx; sem ele, vale o arquivo já aberto")
    p.add_argument("--armadura")
    p.add_argument("--nome", default="")
    p.add_argument("--no-lugar", action="store_true")
    p.add_argument("--sem-escala", action="store_true")
    p.add_argument("--inicio", type=int, default=1)
    p.add_argument("--fps", type=float)
    p.add_argument("--so-esqueleto", action="store_true", help="ignora o que houver no arquivo e cria um esqueleto novo")
    p.add_argument("--saida", help="arquivo novo: .blend, .glb ou .fbx")
    p.add_argument("--resultado", help="grava aqui, em JSON, o que foi feito")
    a = p.parse_args(argumentos)
    try:
        if a.personagem:
            _trazer(a.personagem)
        if a.so_esqueleto:
            for o in list(bpy.data.objects):
                bpy.data.objects.remove(o, do_unlink=True)
        fps = a.fps
        if a.so_esqueleto and not fps:
            fps = Fonte(a.glb).fps or None
            if fps and fps == round(fps):
                bpy.context.scene.render.fps, bpy.context.scene.render.fps_base = int(fps), 1.0
        alvo = criar_esqueleto(a.glb) if a.so_esqueleto else a.armadura
        r = aplicar(a.glb, alvo, a.nome, no_lugar=a.no_lugar, escala_auto=not a.sem_escala, inicio=a.inicio, fps=fps)
        _mostrar(bpy.context.scene, r)
        if a.saida:
            _gravar(a.saida, bpy.data.objects[r["armadura"]])
            r["saida"] = a.saida
        r["ok"] = True
    except ErroMovimento as e:
        r = {"ok": False, "erro": str(e)}
    except Exception as e:  # o motor mostra o motivo em vez de "o Blender fechou"
        import traceback

        traceback.print_exc()
        r = {"ok": False, "erro": "%s: %s" % (type(e).__name__, e)}
    if a.resultado:
        with open(a.resultado, "w", encoding="utf-8") as f:
            json.dump(r, f, ensure_ascii=False, indent=1)
    print("MOVIMENTO " + json.dumps(r, ensure_ascii=False))
    if bpy.app.background and not r["ok"]:
        sys.exit(1)
    return r


if __name__ == "__main__":
    if "--" in sys.argv and "--glb" in sys.argv[sys.argv.index("--") :]:
        principal(sys.argv[sys.argv.index("--") + 1 :])
    else:
        register()
