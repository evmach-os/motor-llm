"""Gera nucleo/comparacao/cenarios/ferramentas.json — contas e datas com resposta CALCULADA aqui (aritmética exata,
datetime e as mesmas regras de feriado do nucleo/src/internas.rs)."""
import datetime as dt
import json
import math
import sys
import unicodedata
from decimal import ROUND_HALF_UP, Decimal
from fractions import Fraction
from pathlib import Path

# ferramentas/cenarios/ → raiz do motor-llm → nucleo/comparacao/cenarios/
SAIDA = Path(__file__).resolve().parents[2] / "nucleo" / "comparacao" / "cenarios" / "ferramentas.json"
MAX_TOKENS = 320
CALC, CAL = "calculadora", "calendario"

DIAS = ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"]
MESES = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"]


def normalizar(t: str) -> str:
    t = unicodedata.normalize("NFD", t.lower())
    return " ".join("".join(c for c in t if unicodedata.category(c) != "Mn").split())


def D(s: str) -> dt.date:
    return dt.date.fromisoformat(s)


def br(d: dt.date) -> str:
    return f"{d.day:02d}/{d.month:02d}/{d.year}"


def extenso(d: dt.date) -> str:
    return f"{d.day} de {MESES[d.month - 1]} de {d.year}"


def pascoa(ano: int) -> dt.date:
    a, b, c = ano % 19, ano // 100, ano % 100
    d, e = b // 4, b % 4
    f = (b + 8) // 25
    g = (b - f + 1) // 3
    h = (19 * a + b - d - g + 15) % 30
    i, k = c // 4, c % 4
    l = (32 + 2 * e + 2 * i - h - k) % 7
    m = (a + 11 * h + 22 * l) // 451
    mes = (h + l - 7 * m + 114) // 31
    dia = (h + l - 7 * m + 114) % 31 + 1
    return dt.date(ano, mes, dia)


def feriados(ano: int) -> list[tuple[dt.date, str, str]]:
    p = pascoa(ano)
    v = [
        (dt.date(ano, 1, 1), "Confraternização Universal", "feriado nacional"),
        (p - dt.timedelta(48), "Carnaval (segunda-feira)", "ponto facultativo"),
        (p - dt.timedelta(47), "Carnaval (terça-feira)", "ponto facultativo"),
        (p - dt.timedelta(2), "Paixão de Cristo", "feriado nacional"),
        (p, "Páscoa", "domingo"),
        (dt.date(ano, 4, 21), "Tiradentes", "feriado nacional"),
        (dt.date(ano, 5, 1), "Dia do Trabalho", "feriado nacional"),
        (p + dt.timedelta(60), "Corpus Christi", "ponto facultativo"),
        (dt.date(ano, 9, 7), "Independência", "feriado nacional"),
        (dt.date(ano, 10, 12), "Nossa Senhora Aparecida", "feriado nacional"),
        (dt.date(ano, 11, 2), "Finados", "feriado nacional"),
        (dt.date(ano, 11, 15), "Proclamação da República", "feriado nacional"),
        (dt.date(ano, 12, 25), "Natal", "feriado nacional"),
    ]
    if ano >= 2024:
        v.append((dt.date(ano, 11, 20), "Consciência Negra", "feriado nacional"))
    return sorted(v)


def proximo_feriado(base: dt.date) -> tuple[dt.date, str]:
    for d, nome, tipo in feriados(base.year) + feriados(base.year + 1):
        if d >= base and tipo == "feriado nacional":
            return d, nome
    raise ValueError


# ─── conferências ───

def usou(*nomes):
    return [{"tipo": "usou_ferramenta", "nome": n} for n in nomes]


def numero(v, tol=0):
    if isinstance(v, Fraction):
        v = float(v)
    if isinstance(v, float) and v.is_integer():
        v = int(v)
    c = {"tipo": "numero", "valor": v}
    if tol:
        c["tolerancia"] = tol
    return c


def arred(x, casas=2) -> float:
    q = Decimal(1).scaleb(-casas)
    if isinstance(x, Fraction):
        x = Decimal(x.numerator) / Decimal(x.denominator)
    return float(Decimal(str(x)).quantize(q, rounding=ROUND_HALF_UP))


def data_aceita(d: dt.date, *extras: str):
    """Formatos aceitos para uma data com dia de 2 algarismos (evita "3 de maio" casar com "23 de maio")."""
    assert d.day >= 10, f"{d}: escolha uma data com dia de 2 algarismos"
    v = [f"{d.day:02d}/{d.month:02d}", f"{d.day}/{d.month}/{d.year}", d.isoformat(), f"{d.day} de {MESES[d.month - 1]}"]
    v += list(extras)
    return {"tipo": "contem_algum", "valores": list(dict.fromkeys(normalizar(x) for x in v))}


def dia_da_semana(d: dt.date):
    certo = DIAS[d.weekday()]
    radical = certo.split("-")[0]
    outros = [x for x in DIAS if x != certo]
    return [{"tipo": "contem_algum", "valores": [normalizar(radical)]},
            {"tipo": "nao_contem", "valores": [normalizar(x) for x in outros]}]


# ─── os cenários ───
C: list[dict] = []


def add(titulo: str, pergunta: str, ferramentas: list[str], verificar: list, sistema: str | None = None):
    c = {"id": "", "titulo": titulo}
    if sistema:
        c["sistema"] = sistema
    c["mensagens"] = [{"papel": "user", "texto": pergunta}]
    c["ferramentas_internas"] = ferramentas
    c["max_tokens"] = MAX_TOKENS
    c["verificar"] = verificar
    C.append(c)


TESOUREIRO = "Você é Odila Brasa, tesoureira da Guilda dos Mercadores de Vale Cinzento. Fala de forma direta e curta, em português."
ESCRIBA = "Você é Fausto Pena, escriba do castelo de Rocha Alta. Cuida do calendário de festas e prazos do reino (que usa o calendário comum). Responda curto, em português."
PARCEIRO = "Você é Tito, parceiro do jogador num mundo de blocos. Responda curto, em português."

# ── calculadora (26) ──
add("multiplicação grande", "Quanto é 48763 × 9284? Responda só com o resultado.", [CALC], usou(CALC) + [numero(48763 * 9284)])
add("multiplicação de seis por três algarismos", "Calcule 987654 × 321.", [CALC], usou(CALC) + [numero(987654 * 321)])
add("porcentagem simples", "Quanto é 15% de 2840 moedas de ouro?", [CALC], usou(CALC) + [numero(2840 * 15 // 100)], TESOUREIRO)
v = arred(1500 * Decimal("1.03") ** 12)
add("juros compostos mensais", "Deixei 1500 moedas no banco dos anões, que rende 3% ao mês com juros compostos. Quanto terei depois de 12 meses? Dê o valor com duas casas decimais.",
    [CALC], usou(CALC) + [numero(v, 0.01)], TESOUREIRO)
v = arred(10000 * Decimal("1.12") ** 5)
add("juros compostos anuais", "Um investimento de R$ 10.000,00 rende 12% ao ano, com juros compostos. Qual será o saldo depois de 5 anos? Use duas casas decimais.",
    [CALC], usou(CALC) + [numero(v, 0.01)])
add("raiz quadrada exata", "Qual é a raiz quadrada de 7921?", [CALC], usou(CALC) + [numero(math.isqrt(7921))])
add("raiz quadrada com casas", "Qual é a raiz quadrada de 2, com 4 casas decimais?", [CALC], usou(CALC) + [numero(arred(math.sqrt(2), 4), 0.0001)])
add("divisão com casas", "Quanto é 98765 dividido por 43? Dê o resultado com duas casas decimais.", [CALC],
    usou(CALC) + [numero(arred(Fraction(98765, 43), 2), 0.01)])
add("litros de poção", "Uma receita de poção pede 2,75 litros por caldeirão. Quantos litros preciso para 37 caldeirões?", [CALC],
    usou(CALC) + [numero(float(Decimal("2.75") * 37), 0.001)], "Você é Mirela, alquimista da vila Bruma Verde. Responda curto, em português.")
add("desconto na armadura", "Uma armadura custa 1250 moedas e está com 18% de desconto. Quanto vou pagar?", [CALC],
    usou(CALC) + [numero(1250 * 82 // 100)], TESOUREIRO)
add("aumento percentual", "O preço do ferro subiu de 840 para 1029 moedas. De quantos por cento foi o aumento?", [CALC],
    usou(CALC) + [numero(float(Fraction(1029 - 840, 840) * 100), 0.01)], TESOUREIRO)
add("média de pontuações", "Qual é a média de 87, 93, 78, 91 e 66?", [CALC], usou(CALC) + [numero(float(Fraction(87 + 93 + 78 + 91 + 66, 5)), 0.01)])
add("potência de 3", "Quanto é 3 elevado a 15?", [CALC], usou(CALC) + [numero(3 ** 15)])
add("potência de 2", "Quanto é 2 elevado a 40?", [CALC], usou(CALC) + [numero(2 ** 40)])
add("juros simples", "Um empréstimo de 5000 moedas a juros simples de 2,5% ao mês, por 18 meses. Quanto de juros será pago no total?", [CALC],
    usou(CALC) + [numero(int(5000 * Decimal("0.025") * 18))], TESOUREIRO)
add("partilha do tesouro", "Um tesouro de 4873 moedas será dividido igualmente entre 7 aventureiros. Quanto recebe cada um? Use duas casas decimais.",
    [CALC], usou(CALC) + [numero(arred(Fraction(4873, 7), 2), 0.01)], TESOUREIRO)
add("resto da divisão", "Tenho 4873 moedas e faço pilhas de 64. Quantas moedas sobram fora das pilhas completas?", [CALC],
    usou(CALC) + [numero(4873 % 64)], PARCEIRO)
add("pilhas completas", "Tenho 3517 blocos de pedra. Quantas pilhas completas de 64 blocos consigo formar?", [CALC],
    usou(CALC) + [numero(3517 // 64)], PARCEIRO)
add("área do círculo", "Qual é a área de um círculo de raio 12,5 metros? Use pi e dê o resultado com duas casas decimais.", [CALC],
    usou(CALC) + [numero(arred(math.pi * 12.5 ** 2, 2), 0.01)])
add("volume da sala", "Quero escavar uma sala de 23 blocos de comprimento, 17 de largura e 9 de altura. Quantos blocos vou tirar?", [CALC],
    usou(CALC) + [numero(23 * 17 * 9)], PARCEIRO)
add("distância em linha reta", "Estou na posição (0, 0) e a vila está em (120, 209), em blocos. Qual é a distância em linha reta até a vila?", [CALC],
    usou(CALC) + [numero(math.isqrt(120 ** 2 + 209 ** 2))], PARCEIRO)
assert math.isqrt(120 ** 2 + 209 ** 2) ** 2 == 120 ** 2 + 209 ** 2
add("expressão composta", "Calcule (1847 + 2938) × 17 − 4562.", [CALC], usou(CALC) + [numero((1847 + 2938) * 17 - 4562)])
add("chance em três tentativas", "Cada golpe tem 35% de chance de acertar. Em 3 golpes, qual é a chance, em porcentagem, de acertar pelo menos um? Use duas casas decimais.",
    [CALC], usou(CALC) + [numero(arred((1 - Decimal("0.65") ** 3) * 100, 2), 0.01)])
add("câmbio de moedas", "Um dragão de ouro vale 37,5 moedas de prata. Quantas moedas de prata valem 286 dragões de ouro?", [CALC],
    usou(CALC) + [numero(int(Decimal("37.5") * 286))], TESOUREIRO)
add("porcentagem com decimais", "Quanto é 17,5% de R$ 3.480,00?", [CALC], usou(CALC) + [numero(int(Decimal("3480") * Decimal("0.175")))])
add("desconto em cascata", "Uma capa custa 800 moedas. O mercador dá 10% de desconto e, sobre o novo preço, mais 5%. Quanto pago no fim?", [CALC],
    usou(CALC) + [numero(int(800 * Decimal("0.9") * Decimal("0.95")))], TESOUREIRO)
add("multiplicação de decimais", "Quanto é 384,25 × 47,8?", [CALC], usou(CALC) + [numero(float(Decimal("384.25") * Decimal("47.8")), 0.01)])

# ── calendário (20) ──
for data, titulo in [("2027-03-15", "dia da semana de data em 2027"), ("2028-02-29", "dia da semana do dia bissexto"),
                     ("2031-07-18", "dia da semana em 2031"), ("1999-12-31", "dia da semana no fim do século"),
                     ("2050-01-01", "dia da semana em 2050")]:
    d = D(data)
    add(titulo, f"Em que dia da semana cai {br(d)}?", [CAL], usou(CAL) + dia_da_semana(d))
d = D("2027-12-25")
add("dia da semana do Natal", "Em que dia da semana cai o Natal de 2027?", [CAL], usou(CAL) + dia_da_semana(d), ESCRIBA)

for a, b, titulo in [("2027-03-15", "2027-11-02", "dias entre duas datas do mesmo ano"), ("2026-12-20", "2028-03-01", "dias entre datas com ano bissexto"),
                     ("2027-01-31", "2027-08-17", "dias de um prazo"), ("2029-05-10", "2031-02-14", "dias entre datas distantes")]:
    da, db = D(a), D(b)
    add(titulo, f"Quantos dias há de {br(da)} até {br(db)}?", [CAL], usou(CAL) + [numero((db - da).days)])

for base, n, titulo in [("2027-03-15", 100, "somar 100 dias"), ("2027-07-20", -90, "voltar 90 dias"), ("2028-01-10", 250, "somar 250 dias"),
                        ("2026-12-20", 60, "prazo de 60 dias"), ("2027-10-15", 365, "somar 365 dias passando por 29 de fevereiro")]:
    db = D(base)
    r = db + dt.timedelta(n)
    if n > 0:
        q = f"Que data será {n} dias depois de {br(db)}?"
    else:
        q = f"Que data foi {-n} dias antes de {br(db)}?"
    add(titulo, q, [CAL], usou(CAL) + [data_aceita(r)])

add("Páscoa de 2028", "Em que data cai o domingo de Páscoa de 2028?", [CAL], usou(CAL) + [data_aceita(pascoa(2028))], ESCRIBA)
add("Carnaval de 2031", "Em que data cai a terça-feira de Carnaval de 2031?", [CAL], usou(CAL) + [data_aceita(pascoa(2031) - dt.timedelta(47))])
add("Corpus Christi de 2027", "Em que data cai Corpus Christi em 2027?", [CAL], usou(CAL) + [data_aceita(pascoa(2027) + dt.timedelta(60))], ESCRIBA)
add("Sexta-feira Santa de 2030", "Em que data cai a Sexta-feira Santa (Paixão de Cristo) de 2030?", [CAL],
    usou(CAL) + [data_aceita(pascoa(2030) - dt.timedelta(2))])
base = D("2027-11-03")
f, nome = proximo_feriado(base)
assert nome == "Proclamação da República"
add("próximo feriado em novembro", f"Qual é o próximo feriado nacional a partir de {br(base)}? Diga o nome e a data.", [CAL],
    usou(CAL) + [data_aceita(f, "proclamacao")])
base = D("2028-09-10")
f, nome = proximo_feriado(base)
assert nome == "Nossa Senhora Aparecida"
add("próximo feriado em setembro", f"Qual é o próximo feriado nacional a partir de {br(base)}? Diga o nome e a data.", [CAL],
    usou(CAL) + [data_aceita(f, "aparecida")], ESCRIBA)
uteis = sum(1 for d, _, t in feriados(2030) if t == "feriado nacional" and d.weekday() < 5)
assert uteis == 6  # 6 não é dia nem mês de nenhum feriado de 2030: listar as datas não acerta por acaso
add("feriados em dia útil", "Quantos feriados nacionais de 2030 caem de segunda a sexta-feira? Não conte pontos facultativos (Carnaval, Corpus Christi) nem a Páscoa.",
    [CAL], usou(CAL) + [numero(uteis)])

# ── as duas juntas (6) ──
da, db = D("2027-03-10"), D("2027-08-22")
dias = (db - da).days
add("aluguel por dia entre duas datas", f"Aluguei um cavalo de {br(da)} até {br(db)} a 137,45 moedas por dia (conte os dias pela diferença entre as datas). Quanto vou pagar no total? Use duas casas decimais.",
    [CALC, CAL], usou(CAL, CALC) + [numero(float(Decimal("137.45") * dias), 0.01)], TESOUREIRO)
da, db = D("2027-05-03"), D("2027-05-31")
dias = (db - da).days
v = arred(2000 * Decimal("1.01") ** dias)
add("dívida com juros diários entre datas", f"Uma dívida de 2000 moedas cresce 1% ao dia, com juros compostos, de {br(da)} até {br(db)}. Quanto será a dívida em {br(db)}? Use duas casas decimais.",
    [CALC, CAL], usou(CAL, CALC) + [numero(v, 0.01)], TESOUREIRO)
da, db = D("2027-02-14"), D("2027-12-25")
dias = (db - da).days
add("economia diária até o Natal", f"Vou guardar 47,85 moedas por dia de {br(da)} até {br(db)} (conte os dias pela diferença entre as datas). Quanto terei juntado? Use duas casas decimais.",
    [CALC, CAL], usou(CAL, CALC) + [numero(float(Decimal("47.85") * dias), 0.01)])
da = D("2027-04-06")
dias = (D("2027-12-25") - da).days
add("dias e horas até o Natal", f"Quantos dias faltam de {br(da)} até o Natal de 2027? E quantas horas isso dá?", [CALC, CAL],
    usou(CAL, CALC) + [numero(dias), numero(dias * 24)], ESCRIBA)
d0 = D("2028-01-27")
r = d0 + dt.timedelta(12 * 17)
add("viagem de 17 trechos de 12 dias", f"Uma caravana sai em {br(d0)} e faz 17 trechos de 12 dias cada. Em que data ela chega?", [CALC, CAL],
    usou(CAL) + [data_aceita(r)], "Você é Bento Rodas, chefe de caravanas. Responda curto, em português.")
da, db = D("2027-06-12"), D("2028-03-19")
dias = (db - da).days
add("ração por dia entre datas", f"Um soldado come 0,85 kg de ração por dia. Quantos quilos ele consome de {br(da)} até {br(db)} (conte os dias pela diferença entre as datas)? Use duas casas decimais.",
    [CALC, CAL], usou(CAL, CALC) + [numero(float(Decimal("0.85") * dias), 0.01)])

for i, c in enumerate(C, start=1):
    c["id"] = f"ferramentas-{i:03d}"
doc = {"tipo": "ferramentas", "versao": 1, "cenarios": C}
SAIDA.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8")
print(f"{len(C)} cenários em {SAIDA}")
for c in C:
    esp = [x.get("valor", x.get("valores")) for x in c["verificar"] if x["tipo"] != "usou_ferramenta"]
    print(c["id"], c["mensagens"][0]["texto"][:70], "→", esp)
