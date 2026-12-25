# Gemma 4 E2B-it (versão normal, bf16) — o que o motor executa

> Rastro real: `.\rodar.ps1 -Acao gerar -Modelo google/gemma-4-E2B-it -Dispositivo gpu -Rastro -Tokens 14 -Texto "Qual é a capital do Brasil?"`
> (saída completa em `.docs/validacoes/motor-llm-2026-11-03/rastro-gemma-4-E2B-it.txt`).
> Código oficial: `referencias-modelos/gemma-4-E2B-it/modeling_gemma4.py` (o do `transformers` 5.22.1).

**Arquitetura, template, tokenização e o caminho camada a camada são os mesmos da versão QAT** — o passo a
passo completo está em [gemma-4-E2B-it-qat-mobile-transformers.md](gemma-4-E2B-it-qat-mobile-transformers.md).
Este documento traz só o que muda.

## O que muda em relação à versão QAT mobile

| | QAT mobile | **Normal (este)** |
|---|---|---|
| Downloads/mês no Hugging Face | 3,2 mil | **3,27 milhões** — é o Gemma que o mercado usa |
| Pesos | inteiros de 2/4/8 bits + escala por linha | **bf16** comum |
| SRQ (arredondamento das ativações) | sim — o modelo fica caótico (1e-7 vira 1e-1) | **não** — validação direta, número a número |
| Cabeça de saída | `lm_head` próprio (2 bits) | **amarrada ao embedding** (`tie_word_embeddings`) |
| Arquivo | 2,46 GB | 9,54 GB (com visão e áudio; o texto ocupa ~9 GB) |
| Pode virar base de fine-tuning | não (já é quantizado) | **sim** |

## Memória — por que precisou do bf16

| Parte | Valores | Em f32 | **Em bf16 (como o motor guarda agora)** |
|---|---|---|---|
| embedding por camada (PLE) | 262.144 × 35 × 256 = 2,35 bi | 9,4 GB | **4,7 GB** — só se lê 1 linha por token |
| lineares das 35 camadas | ~1,8 bi | 7,2 GB | **3,6 GB** |
| embedding = cabeça de saída | 262.144 × 1.536 = 0,4 bi | 1,6 GB | **0,8 GB**, compartilhado (sem cópia) |
| **total** | | **~18 GB** — não cabia nos 20 GB do WSL com o resto | **~9 GB na RAM** (medido: VM em ~11 GB com o `local-env`) |

Na GPU sobem só as lineares e a cabeça, em bf16: ~4,4 GB dos 12 GB da 3080 Ti. O PLE fica na RAM (é
consulta, não conta).

## Passo a passo — só as diferenças

- **Carregar (~27 s):** cada peso é lido do `model.safetensors` como os 16 bits do bf16, sem converter. A cabeça
  de saída é criada apontando para a MESMA matriz do embedding.
- **Embedding:** cada linha é convertida bf16 → f32 na hora (os 16 bits do bf16 são os 16 de cima do f32 — exato)
  e multiplicada por √1536.
- **Lineares:** sem SRQ, q/k/v e gate/up se fundem numa chamada (na QAT não se fundiam, por causa das escalas de
  SRQ diferentes).
- **Logits:** `h · Eᵀ` pela própria matriz do embedding → softcap `30·tanh(l/30)`.

## Escolha do próximo token (rastro)

| passo | 1º | 2º |
|---|---|---|
| 0 | `A` 100,0% | `**` |
| 5 | `▁**` 100,0% | `▁o` |
| 6 | `Bras` 100,0% | `▁Brasília` |
| 9 | `<turn\|>` 100,0% → fim | |

"A capital do Brasil é **Brasília**." — certeza de 100% em cada passo (a QAT ficava em 94–99,9%).

## Validação contra o oficial

A referência oficial em f32 não cabia na memória do jeito direto; a ferramenta carrega em bf16 e converte
para f32 tudo menos o PLE (bf16 → f32 exato, escala ×16 exata), e REFAZ em f32 a escala do embedding (√1536 =
39,19 virava 39,25 em bf16) e as frequências do RoPE. Ver `ferramentas/referencia.py`, modo ECONOMIA.

| | Pior camada (35) | Logits | Geração gulosa |
|---|---|---|---|
| CPU | 2,7e-6 | 5,2e-7 | idêntica |
| GPU (bf16) | 3,6e-6 | 1,1e-6 | idêntica |

## Velocidade

| | Prompt | Decode |
|---|---|---|
| CPU | 11,0 tok/s | 2,45 tok/s |
| GPU linear a linear (`MOTOR_SEM_RESIDENTE=1`) | 22,3 tok/s | 5,7 tok/s |
| **GPU residente (padrão)** | **52,6 tok/s** | **42–43 tok/s** |
| GPU residente + memória da placa travada (`nvidia-smi -lmc 9251`) | 56–64 tok/s | **59–60 tok/s** |

Na GPU, o Gemma roda o **forward inteiro na placa** (`motor/src/residente.rs`, [GPU.md](../GPU.md)
§Forward residente). A ordem do passo a passo acima é a mesma, mas cada etapa é um kernel na fila da
placa, e não uma função na CPU:

1. a CPU lê a linha do embedding e a linha do PLE do token, calcula os cos/sen do RoPE de cada camada e as
   posições (linha do KV, faixa `[ini, fim)` da janela), e sobe tudo;
2. o **grafo CUDA** com o corpo do token roda inteiro: PLE do token, depois as 35 camadas (pré-norma →
   q/k/v fundidas → norma+RoPE, k e v direto na linha `pos` do KV cache da placa → atenção → o → pós-norma
   + residual → MLP → PLE da camada → `layer_scalar`);
3. no último token do pedido: norma final → cabeça (262 mil saídas) → softcap → os logits descem. É a única
   espera.

O caminho linear a linear era lento por causa da logística (212 idas e voltas à placa por token, a CPU
fazendo o resto entre elas, a placa presa no modo de economia). A investigação está em
[`../PERFIL_GPU_GEMMA.md`](../PERFIL_GPU_GEMMA.md).
