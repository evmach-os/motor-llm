"""Gera LICENCAS-DEPENDENCIAS.txt: as bibliotecas que vão no programa, com o texto da licença de cada uma.

Uso, na raiz do repositório:  python ferramentas/gerar-licencas.py
Lê o que o cargo e o pnpm já baixou. Rode de novo quando mudar uma dependência.
"""
import collections
import hashlib
import json
import pathlib
import shutil
import subprocess
import sys

RAIZ = pathlib.Path(__file__).resolve().parent.parent
CARGO = RAIZ / '.'
COM_NODE = True
NOMES = ("licen", "copying", "notice", "unlicense", "copyright")


def rodar(comando, pasta):
    comando = [shutil.which(comando[0]) or comando[0], *comando[1:]]
    r = subprocess.run(comando, cwd=pasta, capture_output=True, text=True, encoding="utf-8")
    if r.returncode:
        sys.exit(f"{' '.join(comando)}: {r.stderr[-800:]}")
    return json.loads(r.stdout)


def textos(pasta):
    achados = [f for f in sorted(pathlib.Path(pasta).iterdir()) if f.is_file() and f.name.lower().startswith(NOMES) and f.suffix.lower() not in (".rs", ".js", ".html")]
    return ["\n".join(l.rstrip() for l in f.read_text(encoding="utf-8", errors="replace").strip().splitlines()) for f in achados]


def do_cargo():
    d = rodar(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"], CARGO)
    pacotes = {p["id"]: p for p in d["packages"]}
    nos = {n["id"]: n for n in d["resolve"]["nodes"]}
    # só o que entra no executável: sem as dependências de teste e de compilação
    vistos, fila = set(), list(d["workspace_members"])
    while fila:
        atual = fila.pop()
        if atual in vistos:
            continue
        vistos.add(atual)
        fila += [x["pkg"] for x in nos[atual]["deps"] if any(k["kind"] is None for k in x["dep_kinds"])]
    for i in vistos - set(d["workspace_members"]):
        p = pacotes[i]
        yield p["name"], p["version"], p["license"] or "ver o texto", p["repository"] or "", textos(pathlib.Path(p["manifest_path"]).parent)


def do_node():
    for licenca, pacotes in rodar(["corepack", "pnpm", "licenses", "list", "--prod", "--json"], RAIZ).items():
        for p in pacotes:
            for versao, pasta in zip(p["versions"], p["paths"]):
                if "eslint" not in p["name"]:
                    yield p["name"], versao, licenca, p.get("homepage") or "", textos(pasta)


itens = sorted(set((n, v, l, u, tuple(t)) for n, v, l, u, t in [*do_cargo(), *(do_node() if COM_NODE else [])]))
quem = collections.OrderedDict()
for nome, versao, _, _, ts in itens:
    for t in ts:
        quem.setdefault(hashlib.sha256(t.encode()).hexdigest(), (t, []))[1].append(f"{nome} {versao}")
linha = "=" * 100
saida = ["LICENÇAS DAS DEPENDÊNCIAS", "", "Gerado por ferramentas/gerar-licencas.py. Onde há mais de uma licença com OR, vale qualquer uma delas.", ""]
saida += [f"- {n} {v} — {l}{' — ' + u if u else ''}" for n, v, l, u, _ in itens]
for t, nomes in quem.values():
    saida += ["", linha, "Vale para: " + ", ".join(nomes), linha, "", t]
(RAIZ / "LICENCAS-DEPENDENCIAS.txt").write_text("\n".join(saida) + "\n", encoding="utf-8", newline="\n")
sem = [f"{n} {v} ({l})" for n, v, l, _, t in itens if not t]
print(f"{len(itens)} bibliotecas, {len(quem)} textos. Sem arquivo de licença no pacote: {', '.join(sem) or 'nenhuma'}")
