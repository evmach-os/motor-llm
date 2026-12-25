"""Gera nucleo/comparacao/cenarios/raciocinio.json. Cada resposta é CALCULADA aqui; os quebra-cabeças de ordem e de
quem-é-quem são resolvidos por força bruta (todas as permutações), conferindo que a resposta é ÚNICA."""
import json
import math
import sys
import unicodedata
from fractions import Fraction
from itertools import permutations
from pathlib import Path

# ferramentas/cenarios/ → raiz do motor-llm → nucleo/comparacao/cenarios/
SAIDA = Path(__file__).resolve().parents[2] / "nucleo" / "comparacao" / "cenarios" / "raciocinio.json"
MAX_TOKENS = 200
FIM = "Responda só com a resposta final."
MAX_PALAVRAS = 15  # nas respostas de palavra: listar todos os candidatos não pode passar


def normalizar(t: str) -> str:
    t = unicodedata.normalize("NFD", t.lower())
    return " ".join("".join(c for c in t if unicodedata.category(c) != "Mn").split())


C: list[dict] = []


def add(titulo: str, pergunta: str, verificar: list):
    C.append({"id": "", "titulo": titulo, "mensagens": [{"papel": "user", "texto": f"{pergunta} {FIM}"}], "max_tokens": MAX_TOKENS,
              "verificar": verificar})


def num(v) -> list:
    if isinstance(v, Fraction):
        assert v.denominator == 1, v
        v = int(v)
    assert isinstance(v, int) and v >= 10, f"resposta {v}: prefira ≥ 10 (algarismo, sem confusão com 'nove')"
    return [{"tipo": "numero", "valor": v}]


def pal(*valores: str) -> list:
    return [{"tipo": "palavra", "valores": [normalizar(v) for v in valores]}, {"tipo": "max_palavras", "valor": MAX_PALAVRAS}]


def hora(h: int, m: int) -> list:
    assert h >= 10, "hora de 2 algarismos (\"5h15\" casaria com \"15h15\")"
    v = [f"{h}h{m:02d}", f"{h}:{m:02d}", f"{h} h {m:02d}", f"{h}h {m:02d}", f"{h} horas e {m}"]
    return [{"tipo": "contem_algum", "valores": [normalizar(x) for x in v]}, {"tipo": "max_palavras", "valor": MAX_PALAVRAS}]


def unico(nomes, restricoes, pergunta):
    """Força bruta: as permutações de `nomes` que satisfazem tudo; devolve a resposta de `pergunta` (única)."""
    respostas = {pergunta(p) for p in permutations(nomes) if all(r(p) for r in restricoes)}
    assert len(respostas) == 1, respostas
    return respostas.pop()


# ─── aritmética em etapas (16) ───
add("maçãs do mercador", "Um mercador tinha 48 maçãs. Vendeu 17 de manhã e 9 à tarde, e depois comprou mais 25. Quantas maçãs ele tem agora?",
    num(48 - 17 - 9 + 25))
add("ferraduras em dois dias", "Uma ferreira faz 6 ferraduras por hora. Trabalhou 7 horas na segunda e 5 horas na terça. Quantas ferraduras fez nos dois dias?",
    num(6 * (7 + 5)))
add("troco de espadas e escudos", "Uma espada custa 35 moedas e um escudo custa 22. Comprei 2 espadas e 3 escudos e paguei com 200 moedas. Quanto recebi de troco?",
    num(200 - 2 * 35 - 3 * 22))
add("espaços livres no baú", "Um baú tem 3 fileiras com 9 espaços cada. Já há 14 itens guardados, um por espaço. Quantos espaços estão livres?",
    num(3 * 9 - 14))
add("minutos de ronda", "Um guarda faz uma ronda de 45 minutos em cada turno e trabalha 4 turnos por dia. Quantos minutos de ronda ele faz em 6 dias?",
    num(45 * 4 * 6))
add("tochas que sobraram", "Tito tem 3 pilhas completas de 64 tochas e mais 17 tochas soltas. Usou 85 tochas na mina. Quantas tochas sobraram?",
    num(3 * 64 + 17 - 85))
add("arrecadação da taverna", "Uma taverna vende sopa a 4 moedas e pão a 2 moedas. Numa noite vendeu 23 sopas e 41 pães. Quantas moedas arrecadou?",
    num(23 * 4 + 41 * 2))
add("dias de caravana", "Uma caravana anda 18 km por dia. Quantos dias completos de viagem ela precisa para percorrer pelo menos 200 km?",
    num(math.ceil(200 / 18)))
add("economia nas flechas", "Uma flecha avulsa custa 3 moedas e um pacote com 12 flechas custa 30 moedas. Quantas moedas economizo comprando 36 flechas em pacotes em vez de avulsas?",
    num(36 * 3 - (36 // 12) * 30))
a = next(x for x in range(85) if x == 3 * (84 - x))
add("moedas de Ana", "Ana tem o triplo das moedas de Bruno. Juntos, eles têm 84 moedas. Quantas moedas tem Ana?", num(a))
maior = next(x for x in range(76) if (75 - x) >= 0 and x - (75 - x) == 21)
add("soma e diferença", "A soma de dois números é 75 e a diferença entre eles é 21. Qual é o maior dos dois?", num(maior))
add("esmeraldas para batatas", "Um aldeão troca 1 esmeralda por 10 batatas, sem dar troco. Preciso de 185 batatas. Quantas esmeraldas preciso entregar, no mínimo?",
    num(math.ceil(185 / 10)))
anos = next(x for x in range(100) if 40 + x == 2 * (12 + x))
add("idade do pai e do filho", "Um pai tem 40 anos e o filho tem 12. Daqui a quantos anos o pai terá o dobro da idade do filho?", num(anos))
t = next(x for x in range(100) if 75 - 5 * x == 39 - 2 * x)
add("velas do mesmo tamanho", "Uma vela de 75 cm queima 5 cm por hora; outra, de 39 cm, queima 2 cm por hora. As duas são acesas juntas. Depois de quantas horas terão o mesmo tamanho?",
    num(t))
add("aldeões que não são fazendeiros", "Numa vila de 45 aldeões, dois quintos são fazendeiros. Quantos aldeões não são fazendeiros?", num(45 - Fraction(2, 5) * 45))
add("blocos quebrados no tempo", "Um minerador quebra 1 bloco a cada 4 segundos, sem parar. Quantos blocos ele quebra em 3 minutos e 20 segundos?",
    num((3 * 60 + 20) // 4))

# ─── ordenação (8) ───
r = unico("ABCD", [lambda p: p.index("A") < p.index("B"), lambda p: p.index("C") > p.index("B"), lambda p: p.index("D") < p.index("A")],
          lambda p: p[-1])  # do mais velho ao mais novo
assert r == "C"
add("ordem de idade: o mais novo", "Ana é mais velha que Bia. Caio é mais novo que Bia. Davi é mais velho que Ana. Quem é o mais novo dos quatro?", pal("Caio"))
r = unico(["lia", "rui", "teo", "nina"], [lambda p: p.index("lia") < p.index("rui"), lambda p: p.index("teo") > p.index("rui"),
                                          lambda p: p.index("nina") < p.index("lia")], lambda p: p[-1])
assert r == "teo"
add("ordem de chegada: o último", "Numa corrida, Lia chegou antes de Rui, e Teo chegou depois de Rui. Nina chegou antes de Lia. Quem chegou em último?", pal("Teo"))
r = unico(["azul", "vermelha", "verde", "amarela"], [lambda p: p.index("azul") < p.index("vermelha"), lambda p: p.index("verde") > p.index("vermelha"),
                                                     lambda p: p.index("amarela") < p.index("azul")], lambda p: p[1])
assert r == "azul"
add("torres: a segunda mais alta", "A torre azul é mais alta que a vermelha. A verde é mais baixa que a vermelha. A amarela é mais alta que a azul. Qual torre é a segunda mais alta? Diga a cor.",
    pal("azul"))
r = unico(["otto", "gil", "hugo", "ivo"], [lambda p: p.index("otto") < p.index("gil"), lambda p: p.index("gil") < p.index("hugo"),
                                           lambda p: p.index("ivo") > p.index("hugo")], lambda p: p[0])
assert r == "otto"
add("o mais pesado", "Otto é mais pesado que Gil. Gil é mais pesado que Hugo. Ivo é mais leve que Hugo. Quem é o mais pesado?", pal("Otto"))
r = unico(["edu", "fabi", "gael", "hana", "ian"], [lambda p: p.index("edu") < p.index("fabi"), lambda p: p.index("gael") > p.index("fabi"),
                                                   lambda p: p.index("hana") < p.index("edu"), lambda p: p.index("ian") > p.index("gael")], lambda p: p[2])
assert r == "fabi"
add("cavaleiro do meio da fila", "Cinco cavaleiros estão numa fila. Edu está à frente de Fabi; Gael está atrás de Fabi; Hana está à frente de Edu; Ian está atrás de Gael. Quem está no meio da fila?",
    pal("Fabi"))
r = unico(["ouro", "prata", "bronze"], [lambda p: p.index("ouro") < p.index("prata"), lambda p: p.index("bronze") > p.index("prata")], lambda p: p[-1])
assert r == "bronze"
add("baú com menos moedas", "O baú de ouro tem mais moedas que o baú de prata. O baú de bronze tem menos moedas que o de prata. Qual baú tem menos moedas?", pal("bronze"))
r = unico(["marta", "nuno", "olga", "paulo"], [lambda p: p.index("marta") < p.index("nuno"), lambda p: p.index("olga") > p.index("nuno"),
                                               lambda p: p.index("olga") < p.index("paulo")], lambda p: p[2])
assert r == "olga"
add("quem acorda em terceiro", "Marta acorda antes de Nuno. Olga acorda depois de Nuno, mas antes de Paulo. Quem acorda em terceiro lugar?", pal("Olga"))
r = unico(["verde", "roxa", "azul", "vermelha"], [lambda p: p.index("verde") < p.index("roxa"), lambda p: p.index("azul") > p.index("roxa"),
                                                  lambda p: p.index("vermelha") < p.index("verde")], lambda p: p[-1])
assert r == "azul"
add("poção mais fraca", "Há quatro poções. A verde é mais forte que a roxa; a azul é mais fraca que a roxa; a vermelha é mais forte que a verde. Qual é a poção mais fraca? Diga a cor.",
    pal("azul"))

# ─── sequências (8) ───
for seq, prox, titulo in [
    ([2, 6, 18, 54], 54 * 3, "sequência: vezes 3"),
    ([1, 4, 9, 16, 25], 6 ** 2, "sequência: quadrados"),
    ([3, 7, 15, 31], 31 * 2 + 1, "sequência: dobro mais um"),
    ([1, 1, 2, 3, 5, 8, 13], 8 + 13, "sequência: Fibonacci"),
    ([100, 93, 86, 79], 79 - 7, "sequência: menos 7"),
    ([2, 3, 5, 7, 11, 13], 17, "sequência: primos"),
    ([1, 3, 6, 10, 15], 15 + 6, "sequência: triangulares"),
    ([4, 9, 19, 39], 39 * 2 + 1, "sequência: dobro mais um a partir de 4"),
]:
    assert prox not in seq
    add(titulo, f"Qual é o próximo número da sequência {', '.join(map(str, seq))}, …?", num(prox))
assert all(n in (2, 3, 5, 7, 11, 13, 17) for n in [17]) and all(17 % d for d in range(2, 17))

# ─── quem-é-quem (7) ───
# Rui, Lia, Teo × gato, cão, peixe
r = unico(["gato", "cao", "peixe"], [lambda p: p[0] not in ("cao", "peixe"), lambda p: p[1] != "cao"], lambda p: ["Rui", "Lia", "Teo"][p.index("cao")])
assert r == "Teo"
add("quem tem o cão", "Rui, Lia e Teo têm, cada um, um bicho diferente: um gato, um cão e um peixe. Rui não tem o cão nem o peixe. Lia não tem o cão. Quem tem o cão?",
    pal("Teo"))
r = unico(["ferro", "cobre", "ouro"], [lambda p: p[2] != "ferro", lambda p: p[1] == "ouro"], lambda p: ["Bruno", "Celso", "Dora"][p.index("ferro")])
assert r == "Bruno"
add("quem trabalha com ferro", "Bruno, Celso e Dora trabalham cada um com um metal diferente: ferro, cobre e ouro. Dora não trabalha com ferro. Celso trabalha com ouro. Quem trabalha com ferro?",
    pal("Bruno"))
r = unico(["norte", "sul", "leste"], [lambda p: p[1] not in ("norte", "leste"), lambda p: p[0] != "norte"], lambda p: ["Alano", "Beto", "Caio"][p.index("norte")])
assert r == "Caio"
add("quem vigia o portão norte", "Alano, Beto e Caio vigiam, cada um, um portão diferente: o norte, o sul e o leste. Beto não vigia o norte nem o leste. Alano não vigia o norte. Quem vigia o portão norte?",
    pal("Caio"))
r = unico(["vermelho", "azul", "verde", "amarelo"], [lambda p: p[0] == "azul", lambda p: p[1] not in ("vermelho", "verde"), lambda p: p[3] != "verde"],
          lambda p: p[2])  # Gina, Hélio, Ivo, Júlia
assert r == "verde"
add("cor que Ivo escolheu", "Gina, Hélio, Ivo e Júlia escolheram cores diferentes: vermelho, azul, verde e amarelo. Gina escolheu azul. Hélio não escolheu vermelho nem verde. Júlia não escolheu verde. Que cor Ivo escolheu?",
    pal("verde"))
r = unico([8, 10, 12], [lambda p: p[0] != 8, lambda p: p[2] > p[0]], lambda p: ["Clara", "Diana", "Elisa"][p.index(10)])  # Clara, Diana, Elisa
assert r == "Clara"
add("quem tem 10 anos", "Três irmãs — Clara, Diana e Elisa — têm 8, 10 e 12 anos, não nessa ordem. Clara não é a mais nova. Elisa é mais velha que Clara. Quem tem 10 anos?",
    pal("Clara"))
r = unico(["padeiro", "ferreiro", "pescador"], [lambda p: p[0] != "ferreiro", lambda p: p[2] == "padeiro", lambda p: p[1] != "pescador"],
          lambda p: ["Abel", "Bento", "Ciro"][p.index("pescador")])  # "o ferreiro é mais alto que Abel" ⇒ Abel não é o ferreiro
assert r == "Abel"
add("quem é o pescador", "Na vila há um padeiro, um ferreiro e um pescador: Abel, Bento e Ciro, não nessa ordem. O ferreiro é mais alto que Abel. Ciro é o padeiro. Bento não é o pescador. Quem é o pescador?",
    pal("Abel"))
r = unico(["ouro", "pedras", "vazio"], [lambda p: p[0] != "vazio", lambda p: p[1] == "pedras"], lambda p: ["verde", "azul", "vermelho"][p.index("ouro")])
assert r == "verde"
add("baú com ouro", "Há três baús — verde, azul e vermelho. Um tem ouro, um tem pedras e um está vazio. O baú verde não está vazio. O baú azul tem pedras. Qual baú tem ouro? Diga a cor.",
    pal("verde"))

# ─── relógio e tempo (7) ───
def soma_hora(h, m, dh, dm):
    tot = (h * 60 + m + dh * 60 + dm) % (24 * 60)
    return divmod(tot, 60)


add("fim da viagem", "Uma viagem começa às 8h50 e dura 2 horas e 45 minutos. A que horas termina?", hora(*soma_hora(8, 50, 2, 45)))
add("fechamento da feira", "A feira abre às 7h20 e fica aberta por 9 horas e 55 minutos. A que horas fecha?", hora(*soma_hora(7, 20, 9, 55)))
add("minutos entre dois horários", "Quantos minutos se passam entre 9h47 e 13h12 do mesmo dia?", num((13 * 60 + 12) - (9 * 60 + 47)))
dias = ["segunda", "terça", "quarta", "quinta", "sexta", "sábado", "domingo"]
d = dias[(0 + 100) % 7]
assert d == "quarta"
add("dia da semana daqui a 100 dias", "Se hoje é segunda-feira, que dia da semana será daqui a 100 dias?", pal("quarta", "quarta-feira"))
hoje = (dias.index("quinta") + 1) % 7
d = dias[(hoje + 3) % 7]
assert d == "segunda"
add("dia da semana daqui a 3 dias", "Se ontem foi quinta-feira, que dia da semana será daqui a 3 dias?", pal("segunda", "segunda-feira"))
add("relógio adiantado", "Um relógio adianta 3 minutos por dia. Foi acertado ao meio-dia de um domingo. Quantos minutos estará adiantado ao meio-dia do domingo seguinte?",
    num(3 * 7))
add("fim do espetáculo", "Um espetáculo de 2 horas e 35 minutos começou às 19h50. A que horas terminou?", hora(*soma_hora(19, 50, 2, 35)))

# ─── proporção (5) ───
por_ferreiro_dia = Fraction(12, 3 * 4)
add("espadas por ferreiro e dia", "Se 3 ferreiros fazem 12 espadas em 4 dias, quantas espadas 5 ferreiros fazem em 6 dias, no mesmo ritmo?", num(por_ferreiro_dia * 5 * 6))
add("farinha para pães", "Uma receita usa 500 g de farinha para 4 pães. Quantos gramas de farinha são precisos para 14 pães?", num(Fraction(500, 4) * 14))
add("escala do mapa", "Num mapa, 1 cm equivale a 25 km. Duas cidades estão a 7,4 cm uma da outra no mapa. Qual é a distância real, em km?", num(Fraction(74, 10) * 25))
add("feno para cavalos", "Seis cavalos comem um fardo de feno em 10 dias. Em quantos dias 4 cavalos comem o mesmo fardo, no mesmo ritmo?", num(Fraction(6 * 10, 4)))
add("duas torneiras", "Uma torneira enche um barril em 30 minutos e outra enche o mesmo barril em 20 minutos. Abertas juntas, em quantos minutos enchem o barril?",
    num(1 / (Fraction(1, 30) + Fraction(1, 20))))

# ─── contagem com condições (5) ───
add("múltiplos de 3 ou de 5", "Quantos números de 1 a 50 são múltiplos de 3 ou de 5?", num(sum(1 for n in range(1, 51) if n % 3 == 0 or n % 5 == 0)))
add("apertos de mão", "Numa reunião com 12 pessoas, cada uma aperta a mão de todas as outras uma única vez. Quantos apertos de mão acontecem?", num(math.comb(12, 2)))
add("números com o algarismo 7", "Quantos números de 1 a 100 têm pelo menos um algarismo 7?", num(sum(1 for n in range(1, 101) if "7" in str(n))))
add("aprendizes sem espada nem arco", "Numa turma de 40 aprendizes, 22 sabem usar espada, 17 sabem usar arco e 9 sabem usar os dois. Quantos não sabem usar nenhum dos dois?",
    num(40 - (22 + 17 - 9)))
add("combinações de roupa", "Tenho 3 camisas e 4 calças, todas diferentes. Quantas combinações diferentes de uma camisa com uma calça posso vestir?", num(3 * 4))

for i, c in enumerate(C, start=1):
    c["id"] = f"raciocinio-{i:03d}"
doc = {"tipo": "raciocinio", "versao": 1, "cenarios": C}
SAIDA.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8")
print(f"{len(C)} cenários em {SAIDA}")
for c in C:
    print(c["id"], c["titulo"], "→", [x.get("valor", x.get("valores")) for x in c["verificar"] if x["tipo"] != "max_palavras"])
