"""Fidelidade do Escolher: calcula pelo transformers oficial (f32, CPU) a probabilidade de cada opção no mesmo prompt
— a mesma árvore de tokens: normaliza entre as opções em cada ponto de desempate — e compara com o motor
(`nucleo/examples/comparar_escolher.rs`). Ferramenta só de validação.

  python ferramentas/comparar_escolher.py <pasta do modelo> <entrada.json> [tolerância]

Tolerância (maior diferença aceita numa probabilidade): 0,001 com o motor nos pesos originais (o cálculo tem de
bater); com os pesos em Q8 (o padrão), a compressão move até ~0,04 sem mudar a ordem.
"""
import json
import sys

import torch
from transformers import AutoModelForCausalLM, AutoTokenizer

pasta, entrada = sys.argv[1:3]
tolerancia = float(sys.argv[3]) if len(sys.argv) > 3 else 0.001
casos = json.load(open(entrada, encoding="utf-8"))
tok = AutoTokenizer.from_pretrained(pasta)
modelo = AutoModelForCausalLM.from_pretrained(pasta, dtype=torch.float32)
modelo.eval()


@torch.no_grad()
def logits_do_fim(ids):
    return modelo(torch.tensor([ids])).logits[0, -1].float()


def pontuar(seqs, raiz, prefixo, acumulada, probs, indices):
    # filhos de `prefixo` (comprimento `raiz`) entre as sequências ainda vivas
    l = logits_do_fim(prefixo)
    filhos = {}
    for i in indices:
        filhos.setdefault(seqs[i][raiz], []).append(i)
    toks = list(filhos)
    p = torch.softmax(l[toks], dim=0)
    for t, pt in zip(toks, p.tolist()):
        grupo = filhos[t]
        if len(grupo) == 1:
            probs[grupo[0]] += acumulada * pt
            continue
        # desce enquanto todas do grupo seguem iguais
        prof = raiz + 1
        while all(len(seqs[i]) > prof for i in grupo) and len({seqs[i][prof] for i in grupo}) == 1:
            prof += 1
        pontuar(seqs, prof, seqs[grupo[0]][:prof], acumulada * pt, probs, grupo)


pior = 0.0
for c in casos:
    seqs = [tok(c["prompt"] + n + '"', add_special_tokens=False)["input_ids"] for n in c["opcoes"]]
    raiz = min(len(s) for s in seqs)
    for s in seqs[1:]:
        raiz = min(raiz, next((k for k, (a, b) in enumerate(zip(seqs[0], s)) if a != b), min(len(seqs[0]), len(s))))
    probs = [0.0] * len(seqs)
    pontuar(seqs, raiz, seqs[0][:raiz], 1.0, probs, list(range(len(seqs))))
    dif = max(abs(a - b) for a, b in zip(probs, c["motor"]))
    pior = max(pior, dif)
    print("oficial:", [f"{n} {p:.4f}" for n, p in zip(c["opcoes"], probs)])
    print("motor  :", [f"{n} {p:.4f}" for n, p in zip(c["opcoes"], c["motor"])], f"(maior diferença {dif:.4f})")
print(f"maior diferença em todos: {pior:.4f} (tolerância {tolerancia})")
sys.exit(0 if pior <= tolerancia else 1)
