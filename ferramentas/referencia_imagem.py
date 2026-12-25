"""Valores de referência ("golden") da VISÃO do Gemma 4 pela implementação OFICIAL (transformers, f32, CPU).

Monta uma imagem sintética fixa (formas coloridas e texto), passa pelo processador oficial e pelo modelo, e grava
em <modelo>/referencia-imagem/:
  imagem.png       a imagem de teste
  entrada.json     prompt, ids, nº de soft tokens, top5, geração gulosa (ids e texto)
  pixels.f32       os patches REAIS (sem o preenchimento) depois do pré-processamento: n × 768, f32 LE
  posicoes.i32     (x, y) de cada patch real: n × 2, i32 LE
  visao.f32        a saída da torre + embed_vision (o que entra no lugar dos tokens de imagem): soft × 1536
  logits.f32       logits do último token do prompt

O motor em Rust compara contra isto (motor/tests/visao.rs). Ferramenta só de validação.

  python ferramentas/referencia_imagem.py <pasta do modelo>
"""
import json
import os
import struct
import sys

import torch
from PIL import Image, ImageDraw
from transformers import AutoModelForImageTextToText, AutoTokenizer
from transformers.models.gemma4.image_processing_pil_gemma4 import Gemma4ImageProcessorPil

MODELO = sys.argv[1]
SAIDA = os.path.join(MODELO, "referencia-imagem")
os.makedirs(SAIDA, exist_ok=True)


def imagem_de_teste() -> Image.Image:
    # 640 × 400: céu azul, chão verde, sol amarelo, casa vermelha e o texto "EVMACH 42"
    im = Image.new("RGB", (640, 400), (110, 170, 235))
    d = ImageDraw.Draw(im)
    d.rectangle([0, 280, 640, 400], fill=(60, 150, 70))
    d.ellipse([500, 40, 590, 130], fill=(250, 220, 40))
    d.rectangle([150, 170, 330, 300], fill=(200, 40, 40))
    d.polygon([(130, 175), (240, 90), (350, 175)], fill=(120, 60, 30))
    d.rectangle([215, 230, 260, 300], fill=(90, 50, 20))
    d.text((380, 300), "EVMACH 42", fill=(255, 255, 255))
    return im


def gravar_f32(nome, t):
    t = t.detach().float().contiguous().view(-1).tolist()
    with open(os.path.join(SAIDA, nome), "wb") as f:
        f.write(struct.pack(f"<{len(t)}f", *t))


torch.manual_seed(0)
imagem = imagem_de_teste()
imagem.save(os.path.join(SAIDA, "imagem.png"))

# O processador completo (AutoProcessor) exige o torchvision só por causa do vídeo: aqui montamos a entrada
# como ele monta — o processador de imagem (backend PIL) + o template + a expansão do <|image|> em
# boi + image_token × soft + eoi.
tokenizador = AutoTokenizer.from_pretrained(MODELO)
proc_imagem = Gemma4ImageProcessorPil()
modelo = AutoModelForImageTextToText.from_pretrained(MODELO, dtype=torch.float32)
modelo.eval()
print("classe:", type(modelo).__name__)

mensagens = [{"role": "user", "content": [{"type": "image"}, {"type": "text", "text": "Descreva a imagem em uma frase."}]}]
texto = tokenizador.apply_chat_template(mensagens, add_generation_prompt=True, tokenize=False)
img = proc_imagem(images=[imagem], return_tensors="pt")
n_soft = int(img["num_soft_tokens_per_image"][0])
texto = texto.replace(tokenizador.image_token, tokenizador.boi_token + tokenizador.image_token * n_soft + tokenizador.eoi_token, 1)
ids_t = tokenizador(texto, add_special_tokens=False, return_tensors="pt")["input_ids"]
entradas = {
    "input_ids": ids_t,
    "attention_mask": torch.ones_like(ids_t),
    "pixel_values": img["pixel_values"],
    "image_position_ids": img["image_position_ids"],
}
ids = entradas["input_ids"][0].tolist()
pixels = entradas["pixel_values"][0]
posicoes = entradas["image_position_ids"][0]
reais = (posicoes != -1).all(dim=-1)
gravar_f32("pixels.f32", pixels[reais])
with open(os.path.join(SAIDA, "posicoes.i32"), "wb") as f:
    p = posicoes[reais].to(torch.int32).contiguous().view(-1).tolist()
    f.write(struct.pack(f"<{len(p)}i", *p))

with torch.no_grad():
    feats = modelo.model.get_image_features(entradas["pixel_values"], entradas["image_position_ids"], return_dict=True)
    visao = torch.cat(feats.pooler_output, dim=0)
    gravar_f32("visao.f32", visao)
    saida = modelo(**entradas)
    logits = saida.logits[0, -1]
    gravar_f32("logits.f32", logits)
    gerado = modelo.generate(**entradas, max_new_tokens=24, do_sample=False)
novos = gerado[0, len(ids):].tolist()

with open(os.path.join(SAIDA, "entrada.json"), "w", encoding="utf-8") as f:
    json.dump(
        {
            "prompt": tokenizador.decode(ids),
            "ids": ids,
            "patches_reais": int(reais.sum()),
            "soft_tokens": int(visao.shape[0]),
            "top5": torch.topk(logits, 5).indices.tolist(),
            "gerado_ids": novos,
            "gerado_texto": tokenizador.decode(novos, skip_special_tokens=True),
        },
        f,
        ensure_ascii=False,
        indent=2,
    )
print("patches reais:", int(reais.sum()), "· soft tokens:", visao.shape[0], "· ids:", len(ids))
print("gerado:", repr(tokenizador.decode(novos, skip_special_tokens=True)))
print("ok →", SAIDA)
