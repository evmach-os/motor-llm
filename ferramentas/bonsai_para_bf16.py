"""Referência do Bonsai ternário (PrismML, `prism_hadamard_qwen35`): converte o pack MLX de 2 bits num Qwen3.5
"comum" em bf16, que o transformers oficial roda — para comparar com o motor carregando o MLX direto.

Feito à parte do motor, só com numpy/torch (sem MLX), a partir da documentação do próprio pack
(`runtime/codec.py`, `runtime/runtime.py`, `runtime/artifact.py`, `hadamard.json`):

  1. desempacota cada matriz quantizada (`.weight` u32 com 16 valores de 2 bits por palavra, o 1º nos bits
     baixos; `.scales`/`.biases` por grupo de 128): w = escala·q + bias (`codec.unpack`);
  2. desfaz a rotação: o runtime multiplica a ENTRADA da linear por H·diag(sinais) (`fwht`, Hadamard de
     Sylvester normalizada em blocos de 512) e o embedding sai por diag(sinais)·H. Nas duas, cada linha da
     matriz guardada vira sinais ⊙ H(linha);
  3. as normas que o mlx-lm guarda somadas de 1 (input/post_attention_layernorm, q_norm, k_norm, norm final)
     voltam ao formato do transformers (que soma 1 na conta);
  4. grava `model.safetensors` (lineares e embedding em bf16, o resto em f32) e um `config.json` de `qwen3_5`.

    python ferramentas/bonsai_para_bf16.py <pasta do Bonsai> <pasta de saída>

Ferramenta só de validação: o motor não usa Python.
"""
import json
import os
import shutil
import sys

import numpy as np
import torch
from safetensors.numpy import load_file
from safetensors.torch import save_file

ORIGEM, DESTINO = sys.argv[1], sys.argv[2]
cfg = json.load(open(os.path.join(ORIGEM, "config.json"), encoding="utf-8"))
assert cfg["model_type"] == "prism_hadamard_qwen35", cfg["model_type"]
q = cfg["quantization"]
assert (q["bits"], q["group_size"], q.get("mode", "affine")) == (2, 128, "affine"), q
had = json.load(open(os.path.join(ORIGEM, cfg["hadamard_config"]), encoding="utf-8"))
assert had["prism.hadamard.transform"] == "normalized-sylvester-walsh-hadamard"
BLOCO = had["prism.hadamard.block_size"]
GIRADOS = set(had["prism.hadamard.weight_names"]) | set(had["prism.hadamard.inverse_weight_names"])

w = load_file(os.path.join(ORIGEM, "model.safetensors"))


def fwht(x, bloco):
    """Hadamard de Sylvester normalizada em cada bloco da última dimensão (como `mx.hadamard_transform`)."""
    linhas, n = x.shape
    y = x.reshape(linhas * (n // bloco), bloco).copy()
    h = 1
    while h < bloco:
        y = y.reshape(-1, bloco // (2 * h), 2, h)
        a, b = y[:, :, 0, :].copy(), y[:, :, 1, :].copy()
        y[:, :, 0, :], y[:, :, 1, :] = a + b, a - b
        h *= 2
    return (y.reshape(linhas, n) * np.float32(1.0 / np.sqrt(bloco))).astype(np.float32)


def desquantizar(nome):
    pal, esc, bia = w[nome + ".weight"], w[nome + ".scales"].astype(np.float32), w[nome + ".biases"].astype(np.float32)
    linhas = pal.shape[0]
    saida = np.empty((linhas, pal.shape[1] * 16), dtype=np.float32)
    passo = 8192  # em fatias de linhas: o embedding tem 248 mil
    for i in range(0, linhas, passo):
        p = pal[i:i + passo]
        v = np.empty((p.shape[0], p.shape[1] * 16), dtype=np.float32)
        for lane in range(16):
            v[:, lane::16] = (p >> np.uint32(2 * lane)) & np.uint32(3)
        g = v.reshape(p.shape[0], -1, 128) * esc[i:i + passo, :, None] + bia[i:i + passo, :, None]
        g = g.reshape(p.shape[0], -1)
        if nome + ".weight" in GIRADOS:
            g = fwht(g, BLOCO) * w[nome + ".signs"].astype(np.float32)[None, :]
        saida[i:i + passo] = g
    return saida


NORMAS_MAIS_UM = (".input_layernorm.weight", ".post_attention_layernorm.weight", ".q_norm.weight", ".k_norm.weight")
saida = {}
for nome in sorted(w):
    if not nome.startswith("language_model."):
        continue  # torre de visão: fica de fora (o motor ainda não tem visão no Qwen3.5)
    hf = "model.language_model." + nome[len("language_model.model."):]
    if nome.endswith((".scales", ".biases", ".signs")):
        continue
    if nome.endswith(".weight") and nome[:-len(".weight")] + ".scales" in w:
        saida[hf] = torch.from_numpy(desquantizar(nome[:-len(".weight")])).to(torch.bfloat16)
        print("desempacotado", hf, tuple(saida[hf].shape), "(girado)" if nome in GIRADOS else "")
        continue
    t = w[nome].astype(np.float32)
    if nome.endswith(NORMAS_MAIS_UM) or nome == "language_model.model.norm.weight":
        t = t - np.float32(1.0)
    if nome.endswith("conv1d.weight"):
        t = t.reshape(t.shape[0], 1, -1)  # MLX [C, K, 1] → transformers [C, 1, K] (mesma ordem na memória)
    saida[hf] = torch.from_numpy(np.ascontiguousarray(t))

os.makedirs(DESTINO, exist_ok=True)
save_file(saida, os.path.join(DESTINO, "model.safetensors"), metadata={"format": "pt"})
fora = {"schema_version", "modules", "quantization", "requires_runtime", "hadamard_config", "tensor_namespace",
        "gdn_activation_layout", "components", "base_model_type", "tied_output"}
novo = {k: v for k, v in cfg.items() if k not in fora}
novo["model_type"] = "qwen3_5"
novo["architectures"] = ["Qwen3_5ForConditionalGeneration"]
json.dump(novo, open(os.path.join(DESTINO, "config.json"), "w", encoding="utf-8"), indent=2)
for f in ("tokenizer.json", "tokenizer_config.json", "chat_template.jinja", "generation_config.json"):
    if os.path.exists(os.path.join(ORIGEM, f)):
        shutil.copy(os.path.join(ORIGEM, f), DESTINO)
print("ok →", DESTINO)
