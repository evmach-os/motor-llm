# Gemma 4 E2B (QAT mobile) — o que o motor executa, passo a passo

> Rastro real: `.\rodar.ps1 -Acao gerar -Dispositivo cpu -Modelo google/gemma-4-E2B-it-qat-mobile-transformers -Rastro -Texto "Qual é a capital do Brasil?"`
> (saída completa em `.docs/validacoes/motor-llm-2026-11-03/rastro-gemma-4-E2B-it-qat-mobile-transformers.txt`).
> Código oficial que o motor reproduz: `referencias-modelos/gemma-4-E2B-it-qat-mobile-transformers/`
> (`modeling_gemma4.py` + `gemma_quant.py`).

## O modelo em uma tabela

| | |
|---|---|
| Família | Gemma 4 (Google), `model_type: gemma4`, Apache 2.0 |
| "E2B" | **2B efetivos**. Há bem mais parâmetros, mas boa parte é o **embedding por camada**, que é só consultado (como um dicionário), não multiplicado |
| "QAT mobile" | pesos **já quantizados**, treinados sabendo que seriam inteiros (*quantization-aware training*): **2, 4 e 8 bits**. Arquivo de 2,46 GB, com visão e áudio |
| Camadas | **35**: 28 de janela (512) + 7 globais. Padrão: 4 de janela, 1 global |
| Largura (hidden) | 1536 |
| Atenção | 8 cabeças de Q · **1** cabeça de K/V · cabeça de **256** (janela) ou **512** (global) |
| KV compartilhado | as **últimas 20 camadas não calculam K/V**: reaproveitam o da camada 13 (janela) ou da 14 (global) |
| MLP | GELU-tanh, 6144 no meio. **12288** nas camadas 15–34 ("double wide") |
| Vocabulário | 262.144 · cabeça de saída **separada** do embedding · *softcap* 30 nos logits |

## 1. Subir o processo

`rodar.ps1` → container → `gerar`, com `MOTOR_MODELO=/modelos/gemma-4-E2B-it-qat-mobile-transformers`.

## 2. Carregar o modelo (~15 s)

1. `model_type: "gemma4"` → `arquiteturas/gemma4.rs` (config em `text_config`).
2. Os pesos **não viram f32**: ficam empacotados, como no arquivo, e são desquantizados **na hora da
   conta** (`comum::Linear`, `Formato::Int`). Em f32, só o texto passaria de 10 GB.

   | Peso | Bits | Como está guardado |
   |---|---|---|
   | atenção (q, k, v, o) | 4 | 2 valores por byte, nibble baixo primeiro, `[0,15] → [−8,7]` |
   | MLP camadas 0–14 | 4 | idem |
   | MLP camadas 15–34 | **2** | 4 valores por byte, `[0,3] → [−2,1]` |
   | embedding e cabeça de saída | **2** | idem, uma escala por linha |
   | embedding por camada | 4 | uma escala para cada bloco de 256 |
   | porta/projeção por camada | 8 | inteiro com sinal direto |

   Cada linha tem uma **escala** (f32): `peso real = inteiro × escala`. O formato é pequeno:
   `_unpack_int4/_unpack_int2` em `gemma_quant.py`.
3. Cada linear quantizada traz também duas escalas de **SRQ** (*Static Range Quantization*): a entrada e
   a saída são **arredondadas** para uma grade de 256 níveis, simulando o celular, que faz a conta
   em int8. Ver "Por que o SRQ complica a validação", no fim.
4. Para as camadas 15–34, o motor **não carrega** `k_proj`/`v_proj`, que estão no arquivo mas o modelo
   ignora, e anota de qual camada cada uma lê o KV.
5. RoPE: janela θ = 10.000, todas as 128 frequências. Global θ = 1.000.000 em modo **"proportional"**:
   só 64 das 256 frequências giram, cauda zerada, como o RoPE parcial do LFM3.

Tokens de fim: `[1, 50, 106]` (`<eos>`, …, `<turn|>`).

## 3. Receber o prompt

Disparo único, pela linha de comando.

## 4. Montar o chat (template Jinja)

```
<bos><|turn>user\nQual é a capital do Brasil?<turn|>\n<|turn>model\n
```

O Gemma chama o assistente de `model`. ⚠️ O `<bos>` é **essencial**: sem ele, como no teste cru de
referência, o modelo entra em repetição ("capital do Brasil é capital do Brasil é…").

## 5. Tokenizar

BPE no estilo **SentencePiece**: o espaço vira `▁` grudado no começo da palavra, e há fallback para
bytes. **16 tokens**:

`<bos>` · `<|turn>` · `user` · `\n` · `Qual` · `▁é` · `▁a` · `▁capital` · `▁do` · `▁Brasil` · `?` · `<turn|>` · `\n` ·
`<|turn>` · `model` · `\n`

Repare que `▁é` é um token só. No BPE em bytes do LFM3/Qwen, o "é" aparecia como `Ã©`.

## 6. Preparar a memória (estado)

- camadas 0–14: KV cache vazio;
- camadas 15–34: **nada**. Elas leem o cache da 13 ou da 14.

O KV cache total é de 15 camadas, não 35, e cada uma tem **1** cabeça de K/V. É um dos truques para
caber no celular.

## 7. Prefill (16 tokens, ~2,2 s na CPU)

1. **Embedding**: desquantiza a linha de cada token (2 bits × escala) e multiplica por √1536 → `x` [16×1536].
2. **Embedding por camada (PLE)**, calculado uma vez para todas as camadas:
   1. **parte do token**: linha do `embed_tokens_per_layer` (4 bits) → [16 × 35 × 256], × √256 = 16;
   2. **parte do contexto**: `per_layer_model_projection(x)` (f32) × 1536^−½ → [16 × 35 × 256] →
      RMSNorm em cada bloco de 256;
   3. as duas somadas × 1/√2 → **um vetor de 256 por token, para cada uma das 35 camadas**.
3. **Para cada uma das 35 camadas** (`Gemma4TextDecoderLayer`):
   1. `input_layernorm` → **atenção**:
      1. `q_proj` → [16 × 8·d] (d = 256 ou 512) → `q_norm` → RoPE;
      2. **camadas 0–14**: `k_proj`/`v_proj` → [16 × d] (1 cabeça), `k_norm` + RoPE em K,
         `v_norm` (sem peso) em V, e os dois vão para o cache desta camada;
      3. **camadas 15–34**: pulam o passo 2 e usam o cache da camada 13 ou 14;
      4. notas `q·k` com **escala 1** (não divide por √d: Q e K já saem normados), causal,
         janela de 512 nas de janela, softmax, soma dos V;
      5. `o_proj` → [16×1536];
   2. `post_attention_layernorm` → **residual**;
   3. `pre_feedforward_layernorm` → MLP `down(gelu_tanh(gate·x) ⊙ up·x)` → `post_feedforward_layernorm` → residual;
   4. **entrada por camada**: `per_layer_input_gate(x)` → [16×256] → GELU → ⊙ **PLE desta camada** →
      `per_layer_projection` → [16×1536] → `post_per_layer_input_norm` → residual;
   5. tudo × `layer_scalar` (um número aprendido por camada).

   Em **toda** linear quantizada: entrada arredondada pelo SRQ → desquantiza linha a linha e faz o
   produto → saída arredondada pelo SRQ.
4. Norma final → `lm_head` (2 bits, 262.144 saídas) → **softcap**: `30 · tanh(logit / 30)`. Isso
   impede notas absurdas e limita tudo a ±30.

## 8. Escolher o próximo token

| passo | 1º | 2º | 3º |
|---|---|---|---|
| 0 | `A` 99,9% | `O` | `Capital` |
| 5 | `▁**` 94,8% | `▁o` 2,5% | `▁Brasília` 1,7% |
| 6 | `Bras` 99,9% | `São` 0,1% | |
| 9 | `<turn\|>` 77,9% | `<eos>` 21,6% | → **fim** |

Resposta: "A capital do Brasil é **Brasília**.", e para sozinho no `<turn|>`.

## 9. Decode (~1,3 tokens/s na CPU)

É o mais lento dos três **na CPU**: cada token desquantiza de novo todos os pesos que usa. O pior é a
cabeça de saída, 262.144 × 1536 a 2 bits. No celular, para o qual ele foi feito, a conta é em
inteiro e não há esse custo. Na GPU, o caminho é um kernel que lê os bits direto (etapa 5 do plano).

## 10. Parar e mostrar

Para em `<turn|>` (106), `<eos>` (1) ou 50.

## Por que o SRQ complica a validação

O SRQ arredonda a saída de cada linear para uma grade com degraus de ~1% do valor. Se uma conta der
`2,4999…` num lugar e `2,5000…` em outro, a diferença de 10⁻⁶ vira **um degrau inteiro**, e isso se
propaga pelas camadas. Medido (`cargo run --example sensibilidade`): uma perturbação de **10⁻⁷** nas
entradas faz **o próprio motor** se afastar de si mesmo em ~10⁻¹ nas camadas e 5×10⁻² nos logits.
O oficial e o nosso somam em ordens diferentes, então divergem nessa mesma medida. **Não é defeito**:
é a natureza do modelo quantizado.

Por isso a validação é em duas partes:

| O quê | Como | Resultado |
|---|---|---|
| Arquitetura + desquantização | SRQ desligado nos dois lados (`-SemSrq`) | 35 camadas ≤ **2,6e-6**, geração idêntica |
| O SRQ em si | teste unitário contra a regra oficial (arredonda para o par, recorta em ±128) | ✅ |
| Com SRQ ligado | comparação direta | top-3 iguais, primeiros tokens iguais; diverge depois, como esperado |

## Números (CPU, 6 núcleos)

| Etapa | Tempo |
|---|---|
| Carregar | ~15 s |
| Prefill (16 tokens) | 2,2 s (7,3 tok/s) |
| Decode | ~1,3 tok/s |
