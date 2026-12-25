"""Fidelidade do template: renderiza pelo transformers (só o tokenizador) o mesmo JSON que o motor renderizou
(`nucleo/examples/comparar_template.rs`) e compara caractere a caractere. Ferramenta só de validação.

  python ferramentas/comparar_template.py <pasta do modelo> <entrada.json> <saida do motor.txt>
"""
import json
import sys

from transformers import AutoTokenizer

pasta, entrada, motor = sys.argv[1:4]
d = json.load(open(entrada, encoding="utf-8"))
tok = AutoTokenizer.from_pretrained(pasta)
hf = tok.apply_chat_template(d["messages"], tools=d["tools"], tokenize=False, add_generation_prompt=True, enable_thinking=False)
nosso = open(motor, encoding="utf-8").read()
if hf == nosso:
    print(f"IGUAL ({len(hf)} caracteres)")
    sys.exit(0)
i = next((k for k, (x, y) in enumerate(zip(hf, nosso)) if x != y), min(len(hf), len(nosso)))
print(f"DIFERENTE a partir do caractere {i} (oficial {len(hf)}, motor {len(nosso)})")
print("oficial:", repr(hf[max(0, i - 80):i + 120]))
print("motor  :", repr(nosso[max(0, i - 80):i + 120]))
sys.exit(1)
