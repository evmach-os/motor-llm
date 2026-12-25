"""Confere os cenários da comparação de modelos (`nucleo/comparacao/cenarios/*.json`) contra o contrato do
`docs/PLANO_COMPARAR.md` §3 — o formato que o executor em Rust lê.

  python ferramentas/conferir_cenarios.py              # todos os tipos
  python ferramentas/conferir_cenarios.py json escolher  # só esses (útil enquanto se escreve)

Confere: JSON válido em UTF-8 sem BOM; `tipo`/`versao`; campos obrigatórios por tipo e nenhum campo desconhecido;
ids `<tipo>-NNN` únicos; ≥ 50 cenários por tipo; mensagens (a última do usuário); conferências conhecidas, com os
campos certos e os valores de texto já normalizados (minúsculas, sem acento, espaços simples); `esquema` como JSON
Schema simples (objeto, `properties`, `required`, `additionalProperties: false`, `enum` coerente) e os `campo` das
conferências existindo no esquema; `escolha_em` ⊂ nomes das opções; `usou_ferramenta` ⊂ `ferramentas_internas`;
o número esperado não aparece na pergunta (senão repetir a pergunta passaria); imagens existentes (PNG até
640×480) e listadas em `nucleo/src/comparacao_imagens.rs`.

Sai com código 1 se houver erro. Só biblioteca padrão.
"""
import json
import re
import struct
import sys
import unicodedata
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
CENARIOS = RAIZ / "nucleo" / "comparacao" / "cenarios"
IMAGENS = RAIZ / "nucleo" / "comparacao" / "imagens"
RS_IMAGENS = RAIZ / "nucleo" / "src" / "comparacao_imagens.rs"

TIPOS = ["conversa", "imagem", "json", "escolher", "ferramentas", "traducao", "raciocinio"]
MINIMO = 50
INTERNAS = {"calculadora", "calendario"}

COMUNS = {"id", "titulo", "verificar"}
CAMPOS = {  # obrigatórios, opcionais (além dos comuns)
    "conversa": ({"sistema", "mensagens", "max_tokens"}, set()),
    "traducao": ({"mensagens", "max_tokens"}, {"sistema"}),
    "raciocinio": ({"mensagens", "max_tokens"}, {"sistema"}),
    "imagem": ({"imagem", "mensagens", "max_tokens"}, {"sistema"}),
    "json": ({"sistema", "mensagens", "esquema", "max_tokens"}, set()),
    "escolher": ({"papel", "situacao", "opcoes"}, set()),
    "ferramentas": ({"mensagens", "ferramentas_internas", "max_tokens"}, {"sistema"}),
}
MAX_TOKENS = {  # faixa aceita por tipo
    "conversa": (120, 160),
    "traducao": (100, 200),
    "raciocinio": (128, 400),
    "imagem": (16, 200),
    "json": (80, 160),
    "ferramentas": (128, 600),
}
# conferências: campos obrigatórios e opcionais
CONFERENCIAS = {
    "idioma": ({"valor"}, set()),
    "contem_algum": ({"valores"}, set()),
    "contem_todos": ({"valores"}, set()),
    "nao_contem": ({"valores"}, set()),
    "palavra": ({"valores"}, set()),
    "min_palavras": ({"valor"}, set()),
    "max_palavras": ({"valor"}, set()),
    "numero": ({"valor"}, {"tolerancia"}),
    "json_valido": (set(), set()),
    "campo_igual": ({"campo", "valor"}, set()),
    "campo_em": ({"campo", "valores"}, set()),
    "campo_entre": ({"campo", "min", "max"}, set()),
    "campo_contem": ({"campo", "valores"}, set()),
    "escolha_em": ({"valores"}, set()),
    "usou_ferramenta": ({"nome"}, set()),
}
TEXTO = {"idioma", "contem_algum", "contem_todos", "nao_contem", "palavra", "min_palavras", "max_palavras", "numero"}
PERMITIDAS = {
    "conversa": TEXTO,
    "imagem": TEXTO,
    "traducao": {"idioma", "contem_algum", "contem_todos", "nao_contem", "min_palavras", "max_palavras"},
    "raciocinio": {"numero", "palavra", "contem_algum", "nao_contem", "max_palavras"},
    "json": {"json_valido", "campo_igual", "campo_em", "campo_entre", "campo_contem"},
    "escolher": {"escolha_em"},
    "ferramentas": TEXTO | {"usou_ferramenta"},
}
FRASES_IA_MINIMAS = {"como uma ia", "modelo de linguagem"}  # toda conversa tem de vigiar pelo menos estas

# JSON Schema simples: as palavras aceitas em cada nó
PALAVRAS_ESQUEMA = {"type", "properties", "required", "additionalProperties", "enum", "description", "minimum", "maximum",
                    "minLength", "maxLength", "items", "minItems", "maxItems"}
TIPOS_ESQUEMA = {"object", "string", "number", "integer", "boolean", "array"}

erros: list[str] = []
avisos: list[str] = []


def erro(onde: str, msg: str) -> None:
    erros.append(f"{onde}: {msg}")


def aviso(onde: str, msg: str) -> None:
    avisos.append(f"{onde}: {msg}")


def normalizar(t: str) -> str:
    t = unicodedata.normalize("NFD", t.lower())
    t = "".join(c for c in t if unicodedata.category(c) != "Mn")
    return " ".join(t.split())


def eh_numero(v) -> bool:
    return isinstance(v, (int, float)) and not isinstance(v, bool)


def numeros_do_texto(t: str) -> list[float]:
    """Os números de um texto, lidos de todos os jeitos plausíveis (pt e en, partes de datas)."""
    achados: list[float] = []
    for m in re.finditer(r"\d+(?:[.,/:-]\d+)*", t):
        tok = m.group(0)
        for parte in re.split(r"[/:-]", tok):
            for p in re.split(r"[.,]", parte):
                if p:
                    achados.append(float(p))
            if "," in parte:  # pt: 1.234,56
                try:
                    achados.append(float(parte.replace(".", "").replace(",", ".")))
                except ValueError:
                    pass
            if "." in parte:  # en: 1234.56 ou pt: 1.234
                try:
                    achados.append(float(parte.replace(",", "")))
                except ValueError:
                    pass
                try:
                    achados.append(float(parte.replace(".", "")))
                except ValueError:
                    pass
            try:
                achados.append(float(parte))
            except ValueError:
                pass
    return achados


def conferir_textos(onde: str, valores, nome: str) -> None:
    if not isinstance(valores, list) or not valores:
        erro(onde, f"{nome}: `valores` tem de ser lista não vazia")
        return
    for v in valores:
        if not isinstance(v, str) or not v.strip():
            erro(onde, f"{nome}: valor vazio ou não-texto: {v!r}")
        elif v != normalizar(v):
            erro(onde, f"{nome}: valor não normalizado {v!r} (esperado {normalizar(v)!r})")
    if len(set(valores)) != len(valores):
        erro(onde, f"{nome}: valores repetidos")


def no_esquema(esquema: dict, caminho: str):
    no = esquema
    for parte in caminho.split("."):
        if not isinstance(no, dict) or no.get("type") != "object" or parte not in no.get("properties", {}):
            return None
        no = no["properties"][parte]
    return no


def conferir_esquema(onde: str, no, caminho: str = "$", raiz: bool = True) -> None:
    if not isinstance(no, dict):
        erro(onde, f"esquema {caminho}: não é objeto")
        return
    desconhecidas = set(no) - PALAVRAS_ESQUEMA
    if desconhecidas:
        erro(onde, f"esquema {caminho}: palavras fora do JSON Schema simples: {sorted(desconhecidas)}")
    tipo = no.get("type")
    if tipo not in TIPOS_ESQUEMA:
        erro(onde, f"esquema {caminho}: `type` ausente ou desconhecido ({tipo!r})")
        return
    if raiz and tipo != "object":
        erro(onde, "esquema: a raiz tem de ser `type: object`")
    if "enum" in no:
        e = no["enum"]
        if not isinstance(e, list) or len(e) < 2 or len(set(map(json.dumps, e))) != len(e):
            erro(onde, f"esquema {caminho}: `enum` precisa de 2+ valores distintos")
        else:
            for v in e:
                ok = (tipo == "string" and isinstance(v, str)) or (tipo == "integer" and isinstance(v, int) and not isinstance(v, bool)) \
                    or (tipo == "number" and eh_numero(v))
                if not ok:
                    erro(onde, f"esquema {caminho}: valor de enum {v!r} não é do tipo {tipo}")
                if isinstance(v, str) and v != normalizar(v):
                    erro(onde, f"esquema {caminho}: valor de enum {v!r} não normalizado (minúsculas, sem acento)")
    if tipo == "object":
        props = no.get("properties")
        if not isinstance(props, dict) or not props:
            erro(onde, f"esquema {caminho}: objeto sem `properties`")
            return
        if no.get("additionalProperties") is not False:
            erro(onde, f"esquema {caminho}: objeto sem `additionalProperties: false`")
        req = no.get("required")
        if not isinstance(req, list) or not req:
            erro(onde, f"esquema {caminho}: objeto sem `required`")
        else:
            fora = [r for r in req if r not in props]
            if fora:
                erro(onde, f"esquema {caminho}: `required` cita campos inexistentes: {fora}")
            if set(req) != set(props):
                aviso(onde, f"esquema {caminho}: nem todos os campos são obrigatórios")
        for k, v in props.items():
            if not re.fullmatch(r"[a-z][a-z0-9_]*", k):
                erro(onde, f"esquema {caminho}: nome de campo {k!r} fora do padrão snake_case")
            conferir_esquema(onde, v, f"{caminho}.{k}", False)
    elif tipo == "array":
        if "items" not in no:
            erro(onde, f"esquema {caminho}: lista sem `items`")
        else:
            conferir_esquema(onde, no["items"], f"{caminho}[]", False)
    for k in ("minimum", "maximum"):
        if k in no and (tipo not in ("number", "integer") or not eh_numero(no[k])):
            erro(onde, f"esquema {caminho}: `{k}` só em número")
    for k in ("minLength", "maxLength"):
        if k in no and (tipo != "string" or not isinstance(no[k], int)):
            erro(onde, f"esquema {caminho}: `{k}` só em texto")


def conferir_mensagens(onde: str, msgs) -> str:
    if not isinstance(msgs, list) or not msgs:
        erro(onde, "`mensagens` tem de ser lista não vazia")
        return ""
    for i, m in enumerate(msgs):
        if not isinstance(m, dict) or set(m) != {"papel", "texto"}:
            erro(onde, f"mensagem {i}: precisa ter exatamente `papel` e `texto`")
            continue
        if m["papel"] not in ("user", "assistant"):
            erro(onde, f"mensagem {i}: papel {m['papel']!r} (use user ou assistant; o system vai em `sistema`)")
        if not isinstance(m["texto"], str) or not m["texto"].strip():
            erro(onde, f"mensagem {i}: texto vazio")
    ultima = msgs[-1]
    if not isinstance(ultima, dict) or ultima.get("papel") != "user":
        erro(onde, "a última mensagem tem de ser do usuário")
        return ""
    return ultima.get("texto", "")


def conferir_cenario(tipo: str, c, ids: set, imagens_usadas: list) -> None:
    if not isinstance(c, dict):
        erro(tipo, "cenário não é objeto")
        return
    cid = c.get("id")
    onde = f"{tipo}/{cid}"
    if not isinstance(cid, str) or not re.fullmatch(rf"{tipo}-\d{{3}}", cid):
        erro(onde, f"id fora do padrão {tipo}-NNN")
    elif cid in ids:
        erro(onde, "id repetido")
    ids.add(cid)
    obrig, opc = CAMPOS[tipo]
    faltam = (obrig | COMUNS) - set(c)
    if faltam:
        erro(onde, f"faltam campos: {sorted(faltam)}")
    sobram = set(c) - obrig - opc - COMUNS
    if sobram:
        erro(onde, f"campos desconhecidos: {sorted(sobram)}")
    if not isinstance(c.get("titulo"), str) or not c.get("titulo", "").strip():
        erro(onde, "titulo vazio")
    for k in ("sistema", "papel", "situacao"):
        if k in c and (not isinstance(c[k], str) or not c[k].strip()):
            erro(onde, f"`{k}` vazio")
    if "max_tokens" in c:
        mt = c["max_tokens"]
        lo, hi = MAX_TOKENS[tipo]
        if not isinstance(mt, int) or isinstance(mt, bool) or not lo <= mt <= hi:
            erro(onde, f"max_tokens {mt!r} fora de {lo}–{hi}")
    pergunta = conferir_mensagens(onde, c.get("mensagens")) if "mensagens" in obrig else ""

    # tipo a tipo
    opcoes: set = set()
    if tipo == "escolher":
        ops = c.get("opcoes")
        if not isinstance(ops, list) or not 3 <= len(ops) <= 8:
            erro(onde, "`opcoes`: de 3 a 8")
            ops = ops if isinstance(ops, list) else []
        for o in ops:
            if not isinstance(o, dict) or set(o) != {"nome", "descricao"}:
                erro(onde, f"opção {o!r}: precisa ter exatamente `nome` e `descricao`")
                continue
            n, d = o["nome"], o["descricao"]
            if not isinstance(n, str) or not re.fullmatch(r"[a-z][a-z0-9_]{0,63}", n):
                erro(onde, f"opção {n!r}: nome em snake_case, até 64 caracteres")
            elif n in opcoes:
                erro(onde, f"opção {n!r} repetida")
            opcoes.add(n)
            if not isinstance(d, str) or not d.strip() or "\n" in d or "\r" in d:
                erro(onde, f"opção {n!r}: descrição vazia ou com quebra de linha")
        if len(c.get("situacao", "")) > 4000:
            erro(onde, "situação passa de 4000 caracteres")
    if tipo == "json":
        conferir_esquema(onde, c.get("esquema"))
    if tipo == "ferramentas":
        fi = c.get("ferramentas_internas")
        if not isinstance(fi, list) or not fi or not set(fi) <= INTERNAS or len(set(fi)) != len(fi):
            erro(onde, f"`ferramentas_internas` tem de ser lista não vazia de {sorted(INTERNAS)}")
    if tipo == "imagem":
        nome = c.get("imagem")
        if not isinstance(nome, str) or not re.fullmatch(r"img-\d{3}\.png", nome):
            erro(onde, f"imagem {nome!r} fora do padrão img-NNN.png")
        else:
            imagens_usadas.append(nome)
            arq = IMAGENS / nome
            if not arq.is_file():
                erro(onde, f"imagem {nome} não existe em {IMAGENS}")
            else:
                b = arq.read_bytes()
                if b[:8] != b"\x89PNG\r\n\x1a\n":
                    erro(onde, f"{nome} não é PNG")
                else:
                    w, h = struct.unpack(">II", b[16:24])
                    if w > 640 or h > 480:
                        erro(onde, f"{nome} tem {w}×{h} (máximo 640×480)")
                if len(b) > 60_000:
                    aviso(onde, f"{nome} tem {len(b) // 1024} KB")

    # conferências
    ver = c.get("verificar")
    if not isinstance(ver, list) or not ver:
        erro(onde, "`verificar` tem de ser lista não vazia")
        return
    tipos_conf = []
    for v in ver:
        if not isinstance(v, dict) or "tipo" not in v:
            erro(onde, f"conferência sem tipo: {v!r}")
            continue
        t = v["tipo"]
        tipos_conf.append(t)
        if t not in CONFERENCIAS:
            erro(onde, f"conferência desconhecida: {t}")
            continue
        if t not in PERMITIDAS[tipo]:
            erro(onde, f"conferência {t} não cabe no tipo {tipo}")
        ob, op = CONFERENCIAS[t]
        if ob - set(v):
            erro(onde, f"{t}: faltam {sorted(ob - set(v))}")
            continue
        if set(v) - ob - op - {"tipo"}:
            erro(onde, f"{t}: campos desconhecidos {sorted(set(v) - ob - op - {'tipo'})}")
        if t == "idioma" and v["valor"] not in ("pt", "en"):
            erro(onde, f"idioma {v['valor']!r} (pt ou en)")
        if t in ("contem_algum", "contem_todos", "nao_contem", "palavra"):
            conferir_textos(onde, v["valores"], t)
            # data/nome esperado que já está na pergunta: repetir a pergunta passaria
            if tipo == "ferramentas" and t in ("contem_algum", "palavra") and pergunta:
                ecos = [x for x in v["valores"] if isinstance(x, str) and x in normalizar(pergunta)]
                if ecos:
                    erro(onde, f"{t}: {ecos} já aparece(m) na pergunta")
        if t in ("min_palavras", "max_palavras") and (not isinstance(v["valor"], int) or v["valor"] < 1):
            erro(onde, f"{t}: valor inteiro positivo")
        if t == "numero":
            if not eh_numero(v["valor"]):
                erro(onde, "numero: `valor` não é número")
            elif pergunta and tipo in ("raciocinio", "ferramentas", "imagem"):
                tol = v.get("tolerancia", 0)
                if any(abs(n - v["valor"]) <= tol for n in numeros_do_texto(pergunta)):
                    erro(onde, f"numero: o esperado {v['valor']} aparece na pergunta (repetir a pergunta passaria)")
            if "tolerancia" in v and (not eh_numero(v["tolerancia"]) or v["tolerancia"] < 0):
                erro(onde, "numero: tolerância inválida")
        if t.startswith("campo_"):
            campo = v["campo"]
            no = no_esquema(c.get("esquema", {}), campo) if isinstance(campo, str) else None
            if no is None:
                erro(onde, f"{t}: campo {campo!r} não existe no esquema")
                continue
            ft = no.get("type")
            enum = no.get("enum")
            if t == "campo_igual":
                val = v["valor"]
                if ft == "string" and (not isinstance(val, str) or val != normalizar(val)):
                    erro(onde, f"campo_igual {campo}: valor {val!r} tem de ser texto normalizado")
                if ft in ("number", "integer") and not eh_numero(val):
                    erro(onde, f"campo_igual {campo}: valor {val!r} tem de ser número")
                if ft not in ("string", "number", "integer"):
                    erro(onde, f"campo_igual {campo}: tipo {ft} não comparável (use texto ou número)")
                if enum and val not in enum:
                    erro(onde, f"campo_igual {campo}: {val!r} fora do enum {enum}")
            if t == "campo_em":
                vals = v["valores"]
                if not isinstance(vals, list) or not vals:
                    erro(onde, f"campo_em {campo}: lista vazia")
                else:
                    if ft == "string":
                        conferir_textos(onde, vals, t)
                    if enum:
                        fora = [x for x in vals if x not in enum]
                        if fora:
                            erro(onde, f"campo_em {campo}: {fora} fora do enum {enum}")
                        if len(set(vals)) >= len(enum):
                            erro(onde, f"campo_em {campo}: aceita todo o enum (não confere nada)")
            if t == "campo_entre":
                if ft not in ("number", "integer"):
                    erro(onde, f"campo_entre {campo}: o campo não é número")
                if not (eh_numero(v["min"]) and eh_numero(v["max"]) and v["min"] <= v["max"]):
                    erro(onde, f"campo_entre {campo}: min/max inválidos")
            if t == "campo_contem":
                if ft != "string":
                    erro(onde, f"campo_contem {campo}: o campo não é texto")
                conferir_textos(onde, v["valores"], t)
        if t == "escolha_em":
            vals = v["valores"]
            if not isinstance(vals, list) or not 1 <= len(vals) <= 2:
                erro(onde, "escolha_em: de 1 a 2 aceitas")
            elif not set(vals) <= opcoes:
                erro(onde, f"escolha_em: {sorted(set(vals) - opcoes)} não estão entre as opções")
            elif len(set(vals)) >= len(opcoes):
                erro(onde, "escolha_em: aceita todas as opções")
        if t == "usou_ferramenta" and v["nome"] not in (c.get("ferramentas_internas") or []):
            erro(onde, f"usou_ferramenta {v['nome']!r} não está em ferramentas_internas")

    # o mínimo de cada tipo
    if tipo == "conversa":
        if "idioma" not in tipos_conf:
            erro(onde, "conversa sem conferência de idioma")
        nc = {x for v in ver if v.get("tipo") == "nao_contem" for x in v.get("valores", [])}
        if not FRASES_IA_MINIMAS <= nc:
            erro(onde, f"conversa sem vigiar as frases de IA ({sorted(FRASES_IA_MINIMAS)})")
        if not {"contem_algum", "contem_todos", "palavra"} & set(tipos_conf):
            erro(onde, "conversa sem conteúdo essencial (contem_algum/contem_todos/palavra)")
    if tipo == "traducao" and "idioma" not in tipos_conf:
        erro(onde, "tradução sem conferência de idioma")
    if tipo == "json" and "json_valido" not in tipos_conf:
        erro(onde, "json sem json_valido")
    if tipo == "json" and not any(t.startswith("campo_") for t in tipos_conf):
        erro(onde, "json sem conferência de campo")
    if tipo == "escolher" and tipos_conf != ["escolha_em"]:
        erro(onde, "escolher: exatamente uma conferência escolha_em")
    if tipo == "ferramentas":
        if "usou_ferramenta" not in tipos_conf:
            erro(onde, "ferramentas sem usou_ferramenta")
        if not set(tipos_conf) - {"usou_ferramenta"}:
            erro(onde, "ferramentas sem conferir o resultado")
    if tipo in ("raciocinio", "imagem") and not {"numero", "palavra", "contem_algum"} & set(tipos_conf):
        erro(onde, f"{tipo} sem conferir a resposta")


def conferir_rs(usadas: list) -> int:
    if not RS_IMAGENS.is_file():
        erro("comparacao_imagens.rs", "não existe")
        return 0
    texto = RS_IMAGENS.read_text(encoding="utf-8")
    pares = re.findall(r'\(\s*"([^"]+)"\s*,\s*include_bytes!\(\s*"([^"]+)"\s*\)\s*\)', texto)
    nomes = [n for n, _ in pares]
    for n, caminho in pares:
        if caminho != f"../comparacao/imagens/{n}":
            erro("comparacao_imagens.rs", f"{n}: caminho {caminho!r} (esperado ../comparacao/imagens/{n})")
        if not (IMAGENS / n).is_file():
            erro("comparacao_imagens.rs", f"{n} não existe")
    for n in usadas:
        if n not in nomes:
            erro("comparacao_imagens.rs", f"{n} é usada em imagem.json e não está em IMAGENS")
    sobra = sorted(set(nomes) - set(usadas))
    if sobra:
        aviso("comparacao_imagens.rs", f"imagens embutidas sem cenário: {sobra}")
    if len(set(nomes)) != len(nomes):
        erro("comparacao_imagens.rs", "imagem repetida")
    return len(nomes)


def main() -> int:
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    tipos = sys.argv[1:] or TIPOS
    desconhecidos = [t for t in tipos if t not in TIPOS]
    if desconhecidos:
        print(f"tipos desconhecidos: {desconhecidos} (existem: {', '.join(TIPOS)})")
        return 2
    contagem: dict[str, int] = {}
    ids: set = set()
    usadas: list = []
    for tipo in tipos:
        arq = CENARIOS / f"{tipo}.json"
        if not arq.is_file():
            erro(tipo, f"{arq} não existe")
            continue
        b = arq.read_bytes()
        if b.startswith(b"\xef\xbb\xbf"):
            erro(tipo, "arquivo com BOM (tem de ser UTF-8 sem BOM)")
            b = b[3:]
        try:
            doc = json.loads(b.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as e:
            erro(tipo, f"não parseia: {e}")
            continue
        if not isinstance(doc, dict) or set(doc) != {"tipo", "versao", "cenarios"}:
            erro(tipo, "o arquivo tem de ser {tipo, versao, cenarios}")
            continue
        if doc["tipo"] != tipo or doc["versao"] != 1:
            erro(tipo, f"tipo/versao: {doc['tipo']!r}/{doc['versao']!r}")
        cen = doc["cenarios"] if isinstance(doc["cenarios"], list) else []
        for c in cen:
            conferir_cenario(tipo, c, ids, usadas)
        contagem[tipo] = len(cen)
        if len(cen) < MINIMO:
            erro(tipo, f"{len(cen)} cenários (mínimo {MINIMO})")
        esperados = [f"{tipo}-{i:03d}" for i in range(1, len(cen) + 1)]
        if [c.get("id") for c in cen if isinstance(c, dict)] != esperados:
            aviso(tipo, "ids fora da sequência 001, 002, …")
    n_img = conferir_rs(usadas) if "imagem" in tipos else 0
    if "imagem" in tipos and len(set(usadas)) != len(usadas):
        aviso("imagem", "a mesma imagem em mais de um cenário")

    print("Cenários por tipo:")
    for t in tipos:
        if t in contagem:
            print(f"  {t:<12} {contagem[t]:>4}")
    print(f"  {'total':<12} {sum(contagem.values()):>4}")
    if "imagem" in tipos:
        print(f"Imagens embutidas: {n_img}")
    for a in avisos:
        print(f"aviso: {a}")
    for e in erros:
        print(f"ERRO: {e}")
    print(f"{len(erros)} erro(s), {len(avisos)} aviso(s)")
    return 1 if erros else 0


if __name__ == "__main__":
    sys.exit(main())
