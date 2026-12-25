"""Gera as imagens sintéticas da comparação de modelos e o que depende delas (docs/PLANO_COMPARAR.md §3):

- `nucleo/comparacao/imagens/img-NNN.png` — formas grandes, fundo liso, cores básicas, texto em fonte grande;
- `nucleo/comparacao/cenarios/imagem.json` — um cenário por imagem, com a pergunta e o esperado;
- `nucleo/src/comparacao_imagens.rs` — a lista de `include_bytes!` que o executor embute.

  .venv-referencia\\Scripts\\python.exe ferramentas\\gerar_imagens_comparacao.py

Determinístico: a posição de cada forma sai de um sorteio com semente fixa por imagem; rodar de novo gera os mesmos
bytes. O esperado é conhecido porque a cena é desenhada a partir dele (nada de dado real).

Tipos de pergunta: contagem (número), cor (palavra), texto escrito (palavra ou número), posição (esquerda/direita,
acima/abaixo) e comparação (maior, mais, mais alta). Toda pergunta pede resposta curta; a conferência inclui um
limite generoso de palavras, para que listar todas as alternativas não passe.
"""
import json
import math
import random
import unicodedata
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

RAIZ = Path(__file__).resolve().parent.parent
PASTA_IMG = RAIZ / "nucleo" / "comparacao" / "imagens"
ARQ_JSON = RAIZ / "nucleo" / "comparacao" / "cenarios" / "imagem.json"
ARQ_RS = RAIZ / "nucleo" / "src" / "comparacao_imagens.rs"
FONTE = Path("C:/Windows/Fonts/arialbd.ttf")

L, A = 640, 480
SEMENTE = 20261220
MAX_TOKENS = 96
MAX_PALAVRAS = 12  # "responda com uma palavra/número": folga para "Há 5 círculos vermelhos na imagem."

BRANCO_FUNDO = (255, 255, 255)
BEGE = (245, 240, 225)
CINZA_ESCURO = (50, 50, 50)
CONTORNO = (25, 25, 25)
MARROM = (140, 90, 45)

CORES = {
    "vermelho": (220, 30, 30),
    "azul": (30, 80, 220),
    "verde": (30, 160, 60),
    "amarelo": (245, 205, 0),
    "preto": (20, 20, 20),
    "branco": (255, 255, 255),
    "laranja": (255, 140, 0),
    "roxo": (130, 40, 170),
}
# o que vale como acerto para cada cor (normalizado: minúsculas, sem acento)
SINONIMOS = {
    "vermelho": ["vermelho", "vermelha", "vermelhos", "vermelhas", "encarnado", "encarnada"],
    "azul": ["azul", "azuis"],
    "verde": ["verde", "verdes"],
    "amarelo": ["amarelo", "amarela", "amarelos", "amarelas"],
    "preto": ["preto", "preta", "pretos", "pretas", "negro", "negra"],
    "branco": ["branco", "branca", "brancos", "brancas"],
    "laranja": ["laranja", "laranjas", "alaranjado", "alaranjada"],
    "roxo": ["roxo", "roxa", "roxos", "roxas", "violeta", "purpura", "lilas"],
}
NUMERO = "Responda só com o número, em algarismos."
PALAVRA = "Responda com uma palavra."


def normalizar(t: str) -> str:
    t = unicodedata.normalize("NFD", t.lower())
    return " ".join("".join(c for c in t if unicodedata.category(c) != "Mn").split())


# ─── desenho ──────────────────────────────────────────────────────────────────────────────────────────

def forma(d: ImageDraw.ImageDraw, tipo: str, cx: float, cy: float, r: float, cor: str) -> None:
    rgb = CORES[cor]
    contorno = CONTORNO
    if tipo == "circulo":
        d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=rgb, outline=contorno, width=3)
    elif tipo == "quadrado":
        s = r * 0.88
        d.rectangle((cx - s, cy - s, cx + s, cy + s), fill=rgb, outline=contorno, width=3)
    elif tipo == "triangulo":
        d.polygon([(cx, cy - r), (cx - r * 1.05, cy + r * 0.82), (cx + r * 1.05, cy + r * 0.82)], fill=rgb, outline=contorno, width=3)
    elif tipo == "estrela":
        pts = []
        for k in range(10):
            ang = -math.pi / 2 + k * math.pi / 5
            rr = r if k % 2 == 0 else r * 0.45
            pts.append((cx + rr * math.cos(ang), cy + rr * math.sin(ang)))
        d.polygon(pts, fill=rgb, outline=contorno, width=3)
    else:
        raise ValueError(tipo)


def espalhar(itens: list[tuple[str, str]], semente: int, fundo=BRANCO_FUNDO, colunas=5, linhas=4, r=42) -> Image.Image:
    """Formas (tipo, cor) em células sorteadas de uma grade, com folga entre elas."""
    rng = random.Random(semente)
    celulas = [(c, l) for l in range(linhas) for c in range(colunas)]
    if len(itens) > len(celulas):
        raise ValueError("formas demais para a grade")
    rng.shuffle(celulas)
    cw, ch = L / colunas, A / linhas
    img = Image.new("RGB", (L, A), fundo)
    d = ImageDraw.Draw(img)
    for (tipo, cor), (c, l) in zip(itens, celulas):
        cx = cw * (c + 0.5) + rng.uniform(-8, 8)
        cy = ch * (l + 0.5) + rng.uniform(-6, 6)
        forma(d, tipo, cx, cy, r * 1.15 if tipo == "estrela" else r, cor)  # a estrela tem pontas finas: um pouco maior
    return img


def fonte(tamanho: int) -> ImageFont.FreeTypeFont:
    return ImageFont.truetype(str(FONTE), tamanho)


def texto_centrado(d: ImageDraw.ImageDraw, caixa: tuple, texto: str, tamanho: int, cor) -> None:
    f = fonte(tamanho)
    x0, y0, x1, y1 = caixa
    b = d.textbbox((0, 0), texto, font=f)
    w, h = b[2] - b[0], b[3] - b[1]
    d.text(((x0 + x1 - w) / 2 - b[0], (y0 + y1 - h) / 2 - b[1]), texto, font=f, fill=cor)


def placa(linhas_texto: list[str], fundo_placa=MARROM, cor_texto=(255, 255, 255), fundo=BEGE, tamanho=96, postes=True) -> Image.Image:
    img = Image.new("RGB", (L, A), fundo)
    d = ImageDraw.Draw(img)
    x0, y0, x1, y1 = 70, 90, 570, 330
    if postes:
        d.rectangle((150, y1, 175, 460), fill=(100, 65, 30))
        d.rectangle((465, y1, 490, 460), fill=(100, 65, 30))
    d.rectangle((x0, y0, x1, y1), fill=fundo_placa, outline=CONTORNO, width=5)
    n = len(linhas_texto)
    altura = (y1 - y0) / n
    for i, t in enumerate(linhas_texto):
        texto_centrado(d, (x0, y0 + i * altura, x1, y0 + (i + 1) * altura), t, tamanho if n == 1 else int(tamanho * 0.8), cor_texto)
    return img


def cena(formas: list[tuple[str, float, float, float, str]], fundo=BRANCO_FUNDO) -> Image.Image:
    """Formas em posições fixas: (tipo, cx, cy, r, cor)."""
    img = Image.new("RGB", (L, A), fundo)
    d = ImageDraw.Draw(img)
    for tipo, cx, cy, r, cor in formas:
        forma(d, tipo, cx, cy, r, cor)
    return img


# ─── conferências ─────────────────────────────────────────────────────────────────────────────────────

def c_numero(n: int) -> list:
    return [{"tipo": "numero", "valor": n}, {"tipo": "max_palavras", "valor": MAX_PALAVRAS}]


def c_cor(cor: str) -> list:
    return [{"tipo": "palavra", "valores": SINONIMOS[cor]}, {"tipo": "max_palavras", "valor": MAX_PALAVRAS}]


def c_texto(valores: list[str], proibidos: list[str] | None = None) -> list:
    v = [{"tipo": "contem_algum", "valores": [normalizar(x) for x in valores]}]
    if proibidos:
        v.append({"tipo": "nao_contem", "valores": [normalizar(x) for x in proibidos]})
    return v + [{"tipo": "max_palavras", "valor": MAX_PALAVRAS}]


ESQ = (["esquerd"], ["direit"])
DIR = (["direit"], ["esquerd"])
CIMA = (["acima", "cima", "superior", "alto"], ["abaixo", "baixo", "inferior"])
BAIXO = (["abaixo", "baixo", "inferior"], ["acima", "cima", "superior"])


def c_lado(lado: tuple) -> list:
    return c_texto(lado[0], lado[1])


# ─── as cenas ─────────────────────────────────────────────────────────────────────────────────────────

def n(qtd: int, tipo: str, cor: str) -> list[tuple[str, str]]:
    return [(tipo, cor)] * qtd


def cenas() -> list[dict]:
    """Cada item: titulo, imagem (PIL), pergunta, verificar."""
    s = SEMENTE
    v: list[dict] = []

    def add(titulo, img, pergunta, verificar):
        v.append({"titulo": titulo, "img": img, "pergunta": pergunta, "verificar": verificar})

    # ── contagem (15) ──
    add("contagem: círculos vermelhos entre quadrados azuis", espalhar(n(3, "circulo", "vermelho") + n(2, "quadrado", "azul"), s + 1),
        f"Quantos círculos vermelhos há na imagem? {NUMERO}", c_numero(3))
    add("contagem: quadrados azuis entre círculos vermelhos", espalhar(n(5, "quadrado", "azul") + n(3, "circulo", "vermelho"), s + 2),
        f"Quantos quadrados azuis há na imagem? {NUMERO}", c_numero(5))
    add("contagem: círculos vermelhos entre círculos azuis", espalhar(n(6, "circulo", "vermelho") + n(3, "circulo", "azul"), s + 3),
        f"Quantos círculos vermelhos há na imagem? {NUMERO}", c_numero(6))
    add("contagem: triângulos verdes sozinhos", espalhar(n(7, "triangulo", "verde"), s + 4),
        f"Quantos triângulos há na imagem? {NUMERO}", c_numero(7))
    add("contagem: círculos laranja entre roxos e quadrados laranja",
        espalhar(n(2, "circulo", "laranja") + n(4, "circulo", "roxo") + n(2, "quadrado", "laranja"), s + 5),
        f"Quantos círculos laranja há na imagem? {NUMERO}", c_numero(2))
    add("contagem: quadrados pretos", espalhar(n(8, "quadrado", "preto"), s + 6),
        f"Quantos quadrados pretos há na imagem? {NUMERO}", c_numero(8))
    add("contagem: total de formas misturadas",
        espalhar(n(3, "circulo", "azul") + n(2, "estrela", "amarelo") + n(2, "triangulo", "vermelho") + n(2, "quadrado", "verde"), s + 7),
        f"Quantas formas há na imagem, no total? {NUMERO}", c_numero(9))
    add("contagem: círculos brancos em fundo escuro", espalhar(n(3, "circulo", "branco") + n(2, "quadrado", "amarelo"), s + 8, fundo=CINZA_ESCURO),
        f"Quantos círculos brancos há na imagem? {NUMERO}", c_numero(3))
    add("contagem: quadrados vermelhos entre círculos vermelhos", espalhar(n(4, "circulo", "vermelho") + n(5, "quadrado", "vermelho"), s + 9),
        f"Quantos quadrados vermelhos há na imagem? {NUMERO}", c_numero(5))
    add("contagem: nove círculos azuis", espalhar(n(9, "circulo", "azul"), s + 10),
        f"Quantos círculos azuis há na imagem? {NUMERO}", c_numero(9))
    add("contagem: quadrados verdes entre triângulos vermelhos", espalhar(n(2, "quadrado", "verde") + n(6, "triangulo", "vermelho"), s + 11),
        f"Quantos quadrados verdes há na imagem? {NUMERO}", c_numero(2))
    add("contagem: triângulos roxos entre amarelos", espalhar(n(4, "triangulo", "roxo") + n(2, "triangulo", "amarelo"), s + 12),
        f"Quantos triângulos roxos há na imagem? {NUMERO}", c_numero(4))
    add("contagem: estrelas laranja entre azuis",
        espalhar(n(6, "estrela", "laranja") + n(2, "estrela", "azul"), s + 13),
        f"Quantas estrelas laranja há na imagem? {NUMERO}", c_numero(6))
    add("contagem: círculos de qualquer cor",
        espalhar(n(3, "circulo", "vermelho") + n(2, "circulo", "azul") + n(2, "circulo", "verde") + n(3, "quadrado", "amarelo"), s + 14),
        f"Quantos círculos há na imagem, de qualquer cor? {NUMERO}", c_numero(7))
    add("contagem: estrelas amarelas entre círculos amarelos", espalhar(n(4, "estrela", "amarelo") + n(3, "circulo", "amarelo"), s + 15),
        f"Quantas estrelas há na imagem? {NUMERO}", c_numero(4))

    # ── cor (10) ──
    add("cor: círculo vermelho e quadrado azul", cena([("circulo", 200, 240, 90, "vermelho"), ("quadrado", 440, 240, 90, "azul")]),
        f"De que cor é o círculo? {PALAVRA}", c_cor("vermelho"))
    add("cor: estrela entre triângulo e círculo",
        cena([("triangulo", 120, 250, 80, "verde"), ("estrela", 320, 240, 95, "amarelo"), ("circulo", 520, 240, 75, "azul")]),
        f"De que cor é a estrela? {PALAVRA}", c_cor("amarelo"))
    add("cor: quadrado roxo e círculo laranja", cena([("quadrado", 210, 240, 95, "roxo"), ("circulo", 450, 240, 85, "laranja")]),
        f"De que cor é o quadrado? {PALAVRA}", c_cor("roxo"))
    add("cor: triângulo laranja e quadrado verde", cena([("quadrado", 190, 250, 85, "verde"), ("triangulo", 450, 250, 100, "laranja")]),
        f"De que cor é o triângulo? {PALAVRA}", c_cor("laranja"))
    add("cor: estrela preta e quadrado vermelho", cena([("estrela", 210, 240, 110, "preto"), ("quadrado", 460, 240, 80, "vermelho")]),
        f"De que cor é a estrela? {PALAVRA}", c_cor("preto"))
    add("cor: quadrado branco em fundo escuro", cena([("quadrado", 200, 240, 90, "branco"), ("circulo", 450, 240, 85, "amarelo")], fundo=CINZA_ESCURO),
        f"De que cor é o quadrado? {PALAVRA}", c_cor("branco"))
    add("cor: triângulo entre estrela e círculo",
        cena([("estrela", 120, 240, 85, "vermelho"), ("triangulo", 320, 250, 95, "azul"), ("circulo", 520, 240, 75, "verde")]),
        f"De que cor é o triângulo? {PALAVRA}", c_cor("azul"))
    add("cor: um círculo verde sozinho", cena([("circulo", 320, 240, 150, "verde")]),
        f"Qual é a cor do círculo? {PALAVRA}", c_cor("verde"))
    fundo_amarelo = Image.new("RGB", (L, A), CORES["amarelo"])
    ImageDraw.Draw(fundo_amarelo).ellipse((220, 140, 420, 340), fill=CORES["preto"])
    add("cor: fundo amarelo com círculo preto", fundo_amarelo, f"Qual é a cor do fundo da imagem? {PALAVRA}", c_cor("amarelo"))
    casa = Image.new("RGB", (L, A), BRANCO_FUNDO)
    dc = ImageDraw.Draw(casa)
    dc.rectangle((190, 230, 450, 430), fill=CORES["azul"], outline=CONTORNO, width=4)
    dc.polygon([(160, 232), (320, 80), (480, 232)], fill=CORES["vermelho"], outline=CONTORNO, width=4)
    dc.rectangle((290, 330, 350, 430), fill=MARROM, outline=CONTORNO, width=3)
    add("cor: telhado da casa", casa, f"De que cor é o telhado da casa? {PALAVRA}", c_cor("vermelho"))

    # ── texto escrito (10) ──
    add("texto: placa PERIGO", placa(["PERIGO"]), "O que está escrito na placa? Responda só com o texto da placa.", c_texto(["perigo"]))
    add("texto: letreiro TAVERNA", placa(["TAVERNA"], fundo_placa=CORES["amarelo"], cor_texto=(20, 20, 20), tamanho=80, postes=False),
        "O que está escrito no letreiro? Responda só com o texto do letreiro.", c_texto(["taverna"]))
    add("texto: placa MINA", placa(["MINA"], tamanho=120), "O que está escrito na placa? Responda só com o texto da placa.", c_texto(["mina"]))
    add("texto: placa FERREIRO", placa(["FERREIRO"], fundo_placa=CORES["azul"], tamanho=84),
        "O que está escrito na placa? Responda só com o texto da placa.", c_texto(["ferreiro"]))
    porta = Image.new("RGB", (L, A), BEGE)
    dp = ImageDraw.Draw(porta)
    dp.rectangle((200, 60, 440, 470), fill=MARROM, outline=CONTORNO, width=5)
    dp.rectangle((250, 110, 390, 220), fill=(255, 255, 255), outline=CONTORNO, width=4)
    texto_centrado(dp, (250, 110, 390, 220), "42", 80, (20, 20, 20))
    dp.ellipse((400, 270, 420, 290), fill=CORES["amarelo"])
    add("texto: número da porta", porta, f"Que número está escrito na porta? {NUMERO}", c_numero(42))
    add("texto: preço da espada no quadro", placa(["PÃO  3", "ESPADA  35"], fundo_placa=(30, 70, 45), tamanho=90, postes=False),
        f"Quanto custa a espada, segundo o quadro? {NUMERO}", c_numero(35))
    add("texto: placa OURO", placa(["OURO"], fundo_placa=CORES["preto"], cor_texto=CORES["amarelo"], tamanho=120),
        "O que está escrito na placa? Responda só com o texto da placa.", c_texto(["ouro"]))
    caixa = Image.new("RGB", (L, A), BRANCO_FUNDO)
    dx = ImageDraw.Draw(caixa)
    dx.rectangle((150, 120, 490, 360), fill=CORES["vermelho"], outline=CONTORNO, width=5)
    texto_centrado(dx, (150, 120, 490, 360), "317", 130, (255, 255, 255))
    add("texto: número na caixa", caixa, f"Que número está escrito na caixa vermelha? {NUMERO}", c_numero(317))
    duas = Image.new("RGB", (L, A), BEGE)
    dd = ImageDraw.Draw(duas)
    dd.rectangle((15, 160, 315, 320), fill=CORES["vermelho"], outline=CONTORNO, width=4)
    texto_centrado(dd, (15, 160, 315, 320), "CASTELO", 50, (255, 255, 255))
    dd.rectangle((325, 160, 625, 320), fill=CORES["azul"], outline=CONTORNO, width=4)
    texto_centrado(dd, (325, 160, 625, 320), "PORTO", 50, (255, 255, 255))
    add("texto: palavra da placa vermelha", duas, "Que palavra está escrita na placa vermelha? Responda só com a palavra.",
        c_texto(["castelo"], ["porto"]))
    add("texto: distância até a vila", placa(["VILA", "12 KM"], fundo_placa=CORES["verde"], tamanho=110),
        f"Segundo a placa, quantos quilômetros faltam até a vila? {NUMERO}", c_numero(12))

    # ── posição (8) ──
    add("posição: círculo à esquerda do quadrado", cena([("circulo", 170, 240, 80, "vermelho"), ("quadrado", 470, 240, 80, "azul")]),
        f"O círculo vermelho está à esquerda ou à direita do quadrado azul? {PALAVRA}", c_lado(ESQ))
    add("posição: triângulo à direita da estrela", cena([("estrela", 170, 240, 90, "amarelo"), ("triangulo", 470, 250, 85, "verde")]),
        f"O triângulo verde está à esquerda ou à direita da estrela amarela? {PALAVRA}", c_lado(DIR))
    add("posição: círculo acima do quadrado", cena([("circulo", 320, 120, 75, "azul"), ("quadrado", 320, 360, 75, "vermelho")]),
        f"O círculo azul está acima ou abaixo do quadrado vermelho? {PALAVRA}", c_lado(CIMA))
    add("posição: estrela abaixo do círculo", cena([("circulo", 320, 115, 75, "roxo"), ("estrela", 320, 360, 85, "laranja")]),
        f"A estrela laranja está acima ou abaixo do círculo roxo? {PALAVRA}", c_lado(BAIXO))
    add("posição: quadrado no lado esquerdo da imagem", cena([("quadrado", 140, 240, 85, "verde")]),
        f"O quadrado verde está no lado esquerdo ou no lado direito da imagem? {PALAVRA}", c_lado(ESQ))
    add("posição: círculo na parte de cima da imagem", cena([("circulo", 320, 110, 80, "amarelo")]),
        f"O círculo amarelo está na parte de cima ou na parte de baixo da imagem? {PALAVRA}", c_lado(CIMA))
    add("posição: forma do meio", cena([("circulo", 110, 240, 75, "vermelho"), ("quadrado", 320, 240, 75, "azul"), ("triangulo", 530, 250, 80, "verde")]),
        f"Das três formas, qual está no meio? {PALAVRA}", c_texto(["quadrado"]))
    add("posição: forma mais à direita", cena([("triangulo", 470, 250, 85, "preto"), ("circulo", 170, 240, 80, "vermelho")]),
        f"Qual forma está mais à direita: o triângulo ou o círculo? {PALAVRA}", c_texto(["triangulo"]))

    # ── comparação (7) ──
    add("comparação: círculo maior", cena([("circulo", 200, 240, 140, "vermelho"), ("circulo", 500, 240, 50, "azul")]),
        f"Qual círculo é maior: o vermelho ou o azul? {PALAVRA}", c_texto(SINONIMOS["vermelho"]))
    add("comparação: mais quadrados de qual cor", espalhar(n(3, "quadrado", "vermelho") + n(6, "quadrado", "azul"), s + 44),
        f"Há mais quadrados vermelhos ou azuis? {PALAVRA}", c_texto(SINONIMOS["azul"]))
    barras = Image.new("RGB", (L, A), BRANCO_FUNDO)
    db = ImageDraw.Draw(barras)
    db.line((60, 440, 580, 440), fill=CONTORNO, width=4)
    db.rectangle((150, 330, 270, 440), fill=CORES["verde"], outline=CONTORNO, width=3)
    db.rectangle((370, 70, 490, 440), fill=CORES["laranja"], outline=CONTORNO, width=3)
    add("comparação: barra mais alta", barras, f"Qual barra é mais alta: a verde ou a laranja? {PALAVRA}", c_texto(SINONIMOS["laranja"]))
    add("comparação: estrela grande e triângulo pequeno", cena([("triangulo", 160, 260, 50, "azul"), ("estrela", 420, 240, 160, "amarelo")]),
        f"Qual forma é maior: a estrela ou o triângulo? {PALAVRA}", c_texto(["estrela"]))
    add("comparação: mais círculos ou estrelas", espalhar(n(7, "circulo", "verde") + n(4, "estrela", "verde"), s + 48),
        f"Na imagem há mais círculos ou mais estrelas? {PALAVRA}", c_texto(["circulo"]))
    add("comparação: quadrado menor", cena([("quadrado", 180, 240, 45, "roxo"), ("quadrado", 440, 240, 130, "verde")]),
        f"Qual quadrado é menor: o roxo ou o verde? {PALAVRA}", c_texto(SINONIMOS["roxo"]))
    linhas = Image.new("RGB", (L, A), BRANCO_FUNDO)
    dl = ImageDraw.Draw(linhas)
    dl.line((40, 150, 600, 150), fill=CORES["vermelho"], width=22)
    dl.line((240, 340, 400, 340), fill=CORES["azul"], width=22)
    add("comparação: linha mais comprida", linhas, f"Qual linha é mais comprida: a vermelha ou a azul? {PALAVRA}",
        c_texto(SINONIMOS["vermelho"]))
    return v


def main() -> None:
    if not FONTE.is_file():
        raise SystemExit(f"fonte não encontrada: {FONTE}")
    PASTA_IMG.mkdir(parents=True, exist_ok=True)
    lista = cenas()
    cenarios = []
    nomes = []
    for i, c in enumerate(lista, start=1):
        nome = f"img-{i:03d}.png"
        img: Image.Image = c["img"]
        assert img.size[0] <= 640 and img.size[1] <= 480
        # paleta: as cenas têm poucas cores (sem antisserrilhado no contorno das formas; o texto tem algumas a mais)
        img.convert("P", palette=Image.Palette.ADAPTIVE, colors=64).save(PASTA_IMG / nome, optimize=True)
        nomes.append(nome)
        cenarios.append({
            "id": f"imagem-{i:03d}",
            "titulo": c["titulo"],
            "imagem": nome,
            "mensagens": [{"papel": "user", "texto": c["pergunta"]}],
            "max_tokens": MAX_TOKENS,
            "verificar": c["verificar"],
        })
    # imagens que sobraram de uma geração anterior maior
    for velha in PASTA_IMG.glob("img-*.png"):
        if velha.name not in nomes:
            velha.unlink()
    doc = {"tipo": "imagem", "versao": 1, "cenarios": cenarios}
    ARQ_JSON.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    linhas = ["//! Gerado por ferramentas/gerar_imagens_comparacao.py — não editar à mão.", "pub const IMAGENS: &[(&str, &[u8])] = &["]
    linhas += [f'    ("{n}", include_bytes!("../comparacao/imagens/{n}")),' for n in nomes]
    linhas.append("];")
    ARQ_RS.write_text("\n".join(linhas) + "\n", encoding="utf-8", newline="\n")
    tam = sum((PASTA_IMG / n).stat().st_size for n in nomes)
    print(f"{len(nomes)} imagens ({tam // 1024} KB no total), {ARQ_JSON.name} e {ARQ_RS.name} gravados")


if __name__ == "__main__":
    main()
