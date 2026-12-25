"""Valores de referência ("golden") pela implementação OFICIAL (transformers), para qualquer modelo suportado.

Roda em f32 na CPU, uma vez por modelo, e grava em /modelos/<modelo>/referencia/:
  entrada.json   prompt, ids, top5 e geração gulosa (ids e texto)
  camadas.f32    saída do embedding e de cada camada de TEXTO no último token: (1 + n) × hidden, f32 LE
  logits.f32     logits do último token do prompt

Modelos com código próprio (auto_map no config, ex.: LFM3) usam o Python de referencias-modelos/<modelo>/.
Modelos nativos do transformers (Qwen3.5, Gemma 4) usam o código do próprio pacote.
O motor em Rust compara contra isto. Ferramenta só de validação: o motor não usa Python.
"""
import json
import os
import shutil
import sys
import tempfile

import torch
import transformers
from transformers import AutoTokenizer

MODELO = sys.argv[1] if len(sys.argv) > 1 else "/modelos/LFM3-1.7B"
# --sem-srq: desliga o arredondamento de ativação (SRQ) dos modelos QAT. Com SRQ o modelo é caótico — 1e-7
# de diferença na ordem das somas vira degraus inteiros — e a comparação camada a camada perde sentido.
# Sem ele a conta é f32 pura: valida arquitetura e desquantização. Grava em referencia-sem-srq/.
SEM_SRQ = "--sem-srq" in sys.argv
if SEM_SRQ:
    import transformers.integrations.gemma_quant as gq
    gq.apply_srq = lambda x, scale, bits=8: x
NOME = os.path.basename(MODELO.rstrip("/"))
CODIGO = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "referencias-modelos", NOME)
PROMPT = "A capital do Brasil é"
NOVOS = 24

with open(os.path.join(MODELO, "config.json")) as f:
    cfg = json.load(f)
codigo_proprio = "auto_map" in cfg

# Pasta temporária = arquivos do modelo (links) + código Python oficial, quando o modelo tem código próprio.
# No Windows, link simbólico exige privilégio: usa hardlink, que só funciona no mesmo disco — por isso a
# pasta temporária fica ao lado do modelo. Sem hardlink (outro sistema de arquivos), copia.
tmp = tempfile.mkdtemp(dir=os.path.dirname(os.path.abspath(MODELO)), prefix=".ref-")
for f in os.listdir(MODELO):
    origem = os.path.join(MODELO, f)
    if f.startswith("referencia") or os.path.isdir(origem):
        continue
    try:
        os.link(origem, os.path.join(tmp, f))
    except OSError:
        shutil.copy(origem, tmp)
if codigo_proprio:
    if not os.path.isdir(CODIGO):
        sys.exit(f"falta o código oficial em {CODIGO}: para o LFM3, rode ferramentas/baixar-referencia-lfm3.ps1")
    for f in os.listdir(CODIGO):
        if f.endswith(".py"):
            shutil.copy(os.path.join(CODIGO, f), tmp)

torch.manual_seed(0)
tok = AutoTokenizer.from_pretrained(tmp, trust_remote_code=codigo_proprio)

# ECONOMIA (Gemma 4 em bf16, ex.: gemma-4-E2B-it): em f32 o modelo passa de 20 GB — só o embedding por camada
# (262 mil × 35 × 256 = 2,35 bilhões de valores) ocupa 9,4 GB. Carregamos em bf16 e convertemos para f32 TUDO
# menos essa tabela: ela é só consultada (uma linha por token), bf16 → f32 é exato, a escala dela é ×16 (exata
# em bf16) e somá-la ao resto em f32 promove para f32 — a conta continua sendo a do f32 oficial.
tc = cfg.get("text_config") or cfg
ECONOMIA = "quantization_config" not in cfg and bool(tc.get("hidden_size_per_layer_input"))
dtype_carga = torch.bfloat16 if ECONOMIA else torch.float32

# A classe com cabeça de linguagem: CausalLM para os de texto; os multimodais (Qwen3.5, Gemma 4) vêm
# por ImageTextToText / MultimodalLM — usamos só a parte de texto.
modelo = None
for nome in ("AutoModelForCausalLM", "AutoModelForImageTextToText", "AutoModelForMultimodalLM"):
    cls = getattr(transformers, nome, None)
    if cls is None:
        continue
    try:
        modelo = cls.from_pretrained(tmp, trust_remote_code=codigo_proprio, dtype=dtype_carga)
        print("classe:", type(modelo).__name__, "via", nome)
        break
    except (ValueError, KeyError) as e:
        print(f"{nome}: não serve ({str(e)[:120]})")
if modelo is None:
    sys.exit("nenhuma classe de modelo carregou")

if ECONOMIA:
    import gc
    # visão e áudio não entram no texto: liberam ~1,2 GB
    for raiz in (modelo, getattr(modelo, "model", None)):
        for torre in ("vision_tower", "audio_tower", "embed_vision", "embed_audio"):
            if raiz is not None and getattr(raiz, torre, None) is not None:
                setattr(raiz, torre, None)
    gc.collect()
    for n, p in modelo.named_parameters():
        if "embed_tokens_per_layer" not in n:
            p.data = p.data.float()
    for n, b in modelo.named_buffers():
        if b.is_floating_point() and "embed_tokens_per_layer" not in n:
            b.data = b.data.float()
    # o que nasceu em bf16 ao CRIAR o modelo arredondado precisa ser refeito em f32:
    for m in modelo.modules():
        # escala do embedding: √1536 = 39,1918… vira 39,25 em bf16 (o próprio modeling_gemma4.py avisa)
        if hasattr(m, "scalar_embed_scale") and hasattr(m, "embed_scale"):
            m.embed_scale = torch.tensor(m.scalar_embed_scale, dtype=torch.float32)
        # frequências do RoPE: recalculadas em f32
        if type(m).__name__.endswith("RotaryEmbedding") and hasattr(m, "config"):
            m.__init__(m.config)
    gc.collect()
    print("economia: pesos em f32, embedding por camada em bf16 (exato), torres de visão/áudio descartadas")
modelo.eval()

# As camadas de TEXTO: a ModuleList "layers" com o número de camadas do texto, fora de visão/áudio/mtp.
n_texto = (cfg.get("text_config") or cfg)["num_hidden_layers"]
fora = ("vision", "visual", "audio", "mtp")
camadas = [m for n, m in modelo.named_modules()
           if n.endswith("layers") and isinstance(m, torch.nn.ModuleList) and len(m) == n_texto
           and not any(x in n for x in fora)]
embed = [m for n, m in modelo.named_modules()
         if n.endswith("embed_tokens") and not any(x in n for x in fora)]
assert len(camadas) == 1 and len(embed) == 1, f"camadas {len(camadas)} / embed {len(embed)}"
camadas, embed = camadas[0], embed[0]

ids = tok(PROMPT, return_tensors="pt").input_ids
print("ids:", ids[0].tolist())

capturas = []
def guardar(_m, _i, saida):
    h = saida[0] if isinstance(saida, tuple) else saida
    capturas.append(h[0, -1].detach().float().clone())

ganchos = [embed.register_forward_hook(guardar)] + [c.register_forward_hook(guardar) for c in camadas]
with torch.no_grad():
    logits = modelo(input_ids=ids).logits[0, -1].float()
for g in ganchos:
    g.remove()
assert len(capturas) == 1 + n_texto, f"capturas {len(capturas)}"

with torch.no_grad():
    gerado = modelo.generate(input_ids=ids, max_new_tokens=NOVOS, do_sample=False, repetition_penalty=1.0,
                             temperature=None, top_p=None, top_k=None)
novos = gerado[0, ids.shape[1]:].tolist()

saida = os.path.join(MODELO, "referencia-sem-srq" if SEM_SRQ else "referencia")
os.makedirs(saida, exist_ok=True)
torch.stack(capturas).numpy().astype("<f4").tofile(os.path.join(saida, "camadas.f32"))
logits.numpy().astype("<f4").tofile(os.path.join(saida, "logits.f32"))
with open(os.path.join(saida, "entrada.json"), "w", encoding="utf-8") as f:
    json.dump({
        "prompt": PROMPT,
        "ids": ids[0].tolist(),
        "camadas": len(capturas),
        "top5": torch.topk(logits, 5).indices.tolist(),
        "gerado_ids": novos,
        "gerado_texto": tok.decode(novos),
    }, f, ensure_ascii=False, indent=2)

print("top5:", [(i, tok.decode([i])) for i in torch.topk(logits, 5).indices.tolist()])
print("gerado:", repr(tok.decode(novos)))
print("ok →", saida)

# a pasta temporária fica ao lado do modelo: não deixar lixo
shutil.rmtree(tmp, ignore_errors=True)
