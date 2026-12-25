# LFM3-VL-2B (Liquid AI) — por enquanto só o texto

> Código: `motor/src/arquiteturas/lfm3.rs` (o mesmo do LFM3-1.7B). Código oficial:
> [LFM3-VL-2B](https://huggingface.co/LiquidAI/LFM3-VL-2B/tree/2c4698d322e04fd09df81e41d9a21dbe88b438ea), da Liquid AI (`modeling_lfm3_vl.py`, `modeling_lfm3.py`, `image_processing_lfm3_vl.py`).

`model_type: lfm3_vl`, 1,9B, bf16. O texto é o LFM3 (`text_config`: 24 camadas, convolução curta + atenção
completa/janela, normas "sanduíche") com os pesos em `model.language_model.*`. O motor lê o texto pelo mesmo
`lfm3.rs`; a torre de visão (`model.vision_tower.*`) e o projetor (`model.multi_modal_projector.*`) **ainda não
são lidos**: a capacidade `imagem` fica desligada.

## Validação do texto

Contra o oficial (`Lfm3VlForConditionalGeneration`, f32, CPU), prompt "A capital do Brasil é":

| | CPU |
|---|---|
| pior camada | 4,8e-6 |
| logits | 4,5e-6 |
| top-5 | o mesmo |
| geração gulosa | idêntica |

O prompt cru (sem template e sem o `<|startoftext|>`) faz o modelo repetir " é" — o oficial também: a
comparação vale igual. Com o template de chat ele responde em português (`gerar`). Template idêntico ao
`apply_chat_template` (2 846 caracteres). A versão MLX de 8 bits está em `docs/modelos/MLX.md`.

## O que falta para a imagem

A torre é própria da Liquid (não é a SigLIP do LFM2-VL): `Lfm3VlVisionModel` com 14 camadas — 8 de convolução
espacial 3×3 com porta (`conv.in_proj` → B, C, x; `spatial_conv` depthwise) e 6 de atenção com GQA (16/8
cabeças de 64), RMSNorm por cabeça (`q_layernorm`/`k_layernorm`) e **RoPE axial 2D** (metade das frequências
para a linha, metade para a coluna, θ = 10⁶) —, `patchifier` linear sobre blocos 16×16×3×2 (o 2 é o eixo de
tempo do vídeo), e o projetor (LayerNorm de 1024, 2×2 vizinhos juntados em 4096 — `downsample_factor` —, `linear_1` → GELU →
`linear_2`). O processador de imagem (`image_processing_lfm3_vl.py`) redimensiona para múltiplos do patch e
divide em ladrilhos. Para entrar no motor, no padrão do Gemma 4 (`gemma4_visao.rs`, `motor/src/imagem.rs`,
`nucleo/src/multimodal.rs`): pré-processamento idêntico ao do Python, a torre e o projetor, os "soft tokens" no
lugar dos `<image>` do prompt e a validação da torre contra o oficial com uma imagem.
