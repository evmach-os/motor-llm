# Qwen3.5-0.8B — o que o motor executa, passo a passo

> Rastro real: `.\rodar.ps1 -Acao gerar -Dispositivo cpu -Modelo Qwen/Qwen3.5-0.8B -Rastro -Texto "Qual é a capital do Brasil?"`
> (saída completa em `.docs/validacoes/motor-llm-2026-11-03/rastro-Qwen3.5-0.8B.txt`).
> Código oficial que o motor reproduz: `referencias-modelos/Qwen3.5-0.8B/modeling_qwen3_5.py`.

## O modelo em uma tabela

| | |
|---|---|
| Família | Qwen3.5 (Alibaba), `model_type: qwen3_5`, Apache 2.0 |
| Arquivo | 1,75 GB em **bf16**. Traz também uma **torre de visão** e uma camada **MTP** (predição de vários tokens), que o motor ignora: usamos só o texto |
| Camadas | **24**: 18 **Gated DeltaNet** (atenção linear) + 6 atenções completas. Padrão: 3 lineares, 1 completa, repetido |
| Largura (hidden) | 1024 |
| Atenção completa | 8 cabeças de Q × 256 · 2 cabeças de K/V · porta por dimensão |
| Gated DeltaNet | 16 cabeças · chave e valor de 128 · estado de 128×128 por cabeça |
| MLP | SwiGLU com 3584 no meio |
| Vocabulário | 248.320 tokens · saída amarrada ao embedding |

## Os outros tamanhos (2B, 4B, 9B, 27B)

O mesmo arquivo (`arquiteturas/qwen35.rs`) roda os Qwen3.5 densos maiores. Muda o tamanho e mais duas
coisas:

| | 0,8B · 2B | 4B | 9B | 27B |
|---|---|---|---|---|
| Camadas | 24 | 32 | 32 | 64 |
| Hidden | 1024 · 2048 | 2560 | 4096 | 5120 |
| Gated DeltaNet: cabeças de chave × de valor | 16 × 16 | 16 × **32** | 16 × **32** | 16 × **48** |
| Saída | amarrada | amarrada | **`lm_head` própria** | **`lm_head` própria** |

- **Mais cabeças de valor que de chave.** No oficial, Q e K passam por `repeat_interleave`: a cabeça de
  valor `j` usa a cabeça de chave `j / (valor ÷ chave)`. O motor normaliza Q e K uma vez por cabeça de
  chave e as reaproveita. O estado e as portas (β, g) são por cabeça de valor.
- **`lm_head` própria.** Se o checkpoint traz `lm_head.weight`, o motor usa; se não, amarra ao embedding.

Validado contra o oficial no 4B (`.\rodar.ps1 -Acao referencia-teste -Modelo Qwen/Qwen3.5-4B`):
- pior camada: 2,8e-6 na CPU e 4,9e-6 na GPU;
- logits: 1,05e-6;
- geração gulosa idêntica.

Os MoE (`qwen3_5_moe`: 35B-A3B, 122B-A10B, 397B-A17B) são outra arquitetura e não rodam.

**S5-nano (`maritaca-ai/S5-nano`).** Ajuste fino do 4B pela Maritaca: o `config.json` é **idêntico** ao do
Qwen3.5-4B (inclusive a torre de visão e a camada MTP no checkpoint, que o motor ignora). Carrega sem mudança
nenhuma. Contra o oficial (`Qwen3_5ForCausalLM`, f32): pior camada 2,4e-6 (CPU) e 3,9e-6 (placa), logits
8e-7 / 1,1e-6, geração gulosa idêntica; template idêntico ao `apply_chat_template`; JSON por esquema 3/3 e a
ferramenta `clima` chamada certo (`<tool_call>` XML) e usada na resposta (`nucleo/tests/estruturado.rs`).

**Checkpoints do MLX** (`docs/modelos/MLX.md`): o mlx-lm guarda `input_layernorm`, `post_attention_layernorm`,
`q_norm`, `k_norm` e a norma final **já somadas de 1** (o `sanitize` dele soma ao converter). Num checkpoint com
o metadado `format: mlx`, o motor não soma de novo. É o caso do Bonsai ternário da PrismML.

## 1. Subir o processo

Igual aos outros: `rodar.ps1` → container → `gerar`, com `MOTOR_MODELO=/modelos/Qwen3.5-0.8B`.

## 2. Carregar o modelo (~10 s)

1. `config.json` diz `model_type: "qwen3_5"` → `arquiteturas/qwen35.rs`. A config de texto mora em
   `text_config`.
2. Os pesos vêm por `model.safetensors.index.json`, que diz em qual arquivo está cada tensor (aqui, um
   arquivo só, `model.safetensors-00001-of-00001.safetensors`). Todos sob `model.language_model.*`.
3. Por camada (bf16 → f32):
   - **DeltaNet**: `in_proj_qkv` [6144×1024], `in_proj_z` [2048×1024], `in_proj_a`/`in_proj_b` [16×1024],
     filtro da convolução [6144×4], `A_log` e `dt_bias` [16] (o decaimento), norma com porta [128],
     `out_proj` [1024×2048];
   - **atenção**: `q_proj` [**4096**×1024] (Q e porta juntos), `k_proj`/`v_proj` [512×1024], `o_proj`;
   - MLP `gate`/`up` [3584×1024], `down` [1024×3584].
4. As normas do Qwen3.5 multiplicam por **(1 + w)**, não por `w`. O motor já guarda `1 + w` ao carregar,
   e a conta vira a RMSNorm de sempre.
5. **RoPE parcial**: gira só as **primeiras 64** das 256 dimensões de cada cabeça, θ = 10.000.000.

Tokens de fim: `[248044, 248046]`. O 248046 (`<|im_end|>`) só aparece no `tokenizer_config.json`.

## 3. Receber o prompt

Disparo único, pela linha de comando (como nos outros).

## 4. Montar o chat (template Jinja)

```
<|im_start|>user\nQual é a capital do Brasil?<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n
```

O template **fecha o `<think>` vazio**: no padrão, o modelo responde **sem raciocinar**. Compare com o
LFM3, que abre `<think>` e pensa.

## 5. Tokenizar

**BPE em bytes**, como o LFM3 (`Ġ` = espaço, `Ċ` = quebra de linha). **19 tokens**:

`<|im_start|>` · `user` · `Ċ` · `Qual` · `ĠÃ©` · `Ġa` · `Ġcapital` · `Ġdo` · `ĠBrasil` · `?` · `<|im_end|>` ·
`Ċ` · `<|im_start|>` · `assistant` · `Ċ` · `<think>` · `ĊĊ` · `</think>` · `ĊĊ`

## 6. Preparar a memória (estado)

- **DeltaNet** (18 camadas): histórico da convolução (3 linhas × 6144) e uma **matriz-estado de
  16 × 128 × 128** por camada, começando em zero. ⚠️ **Não cresce nunca**, nem com 1 milhão de tokens.
- **Atenção completa** (6 camadas): KV cache, vazio.

## 7. Prefill (19 tokens, ~1,2 s na CPU)

1. **Embedding** → `x` [19×1024].
2. **Para cada camada**: `input_layernorm` → misturador → residual → `post_attention_layernorm` →
   MLP (`down(silu(gate·x) ⊙ up·x)`) → residual.
   - **Gated DeltaNet** (`Qwen3_5GatedDeltaNet`), a parte nova:
     1. `in_proj_qkv` → [19×6144] = Q (2048) | K (2048) | V (2048); também `z` [19×2048], `a` e `b` [19×16];
     2. **convolução causal de largura 4** sobre os 6144 canais, seguida de **SiLU**;
     3. corta em 16 cabeças de 128; **normaliza Q e K** (norma L2 = 1) e divide Q por √128;
     4. por cabeça: `β = sigmoid(b)` (quanto escrever) e `g = −exp(A_log) · softplus(a + dt_bias)`
        (quanto esquecer);
     5. **para cada token, em ordem** (a "regra delta"):
        ```
        S ← S · e^g                    esquece um pouco (decaimento)
        lembrado ← Sᵀ·k                o que a memória já devolve para esta chave
        S ← S + k ⊗ β·(v − lembrado)   corrige só a DIFERENÇA (por isso "delta")
        saída ← Sᵀ·q                   lê a memória com a pergunta
        ```
     6. **RMSNorm com porta**: `norma(saída) · silu(z)`, depois `out_proj` → [19×1024].

     É a ideia da seção 5.3 do estudo: em vez de guardar **todos** os K/V e comparar com cada um
     (custo que cresce), a camada mantém **uma memória de tamanho fixo** e a atualiza.
   - **Atenção completa** (`Qwen3_5Attention`):
     1. `q_proj` → [19×4096]: por cabeça, 256 de **Q** e 256 de **porta**;
     2. QK-norm (1 + w) → RoPE nas primeiras 64 dimensões → K/V para o cache;
     3. notas `q·k / √256`, causal, softmax, soma dos V (GQA: 2 cabeças de K/V servem 8 de Q);
     4. saída ⊙ `sigmoid(porta)`, **dimensão a dimensão**. No LFM3 a porta é um número por cabeça;
     5. `o_proj` → [19×1024].
3. Norma final (1 + w) → logits contra as 248.320 linhas do embedding.

## 8. Escolher o próximo token

| passo | 1º | 2º | 3º |
|---|---|---|---|
| 0 | `A` 99,2% | `O` 0,5% | `NÃ£o` |
| 5 | `Ġ**` 62,1% | `Ġo` 27,7% | `Ġa` 8,5% |
| 6 | `Br` **44,5%** | `SÃ£o` **21,9%** | `Sal` **20,7%** |
| 7 | `as` 99,8% | | |
| 8 | `ÃŃlia` 98,7% | | |

No passo 6 o modelo **hesita** entre Brasília, São Paulo e Salvador. Com 0,8B parâmetros, o
conhecimento é frágil: com um prompt um pouco diferente ("Responda em uma frase."), o guloso escolheu
"São Paulo". O oficial erra igual: na referência, ele diz "Rio de Janeiro".

## 9. Decode (~8 tokens/s na CPU)

- **DeltaNet**: aplica a regra delta uma vez, sobre o estado de 128×128. Custo **constante**.
- **Atenção completa**: lê o KV cache inteiro, que cresce 1 linha por token. São só 6 das 24 camadas.

## 10. Parar e mostrar

Para em `<|im_end|>` (248046) ou `<|endoftext|>` (248044).

## Números (CPU, 6 núcleos, f32)

| Etapa | Tempo |
|---|---|
| Carregar | ~10 s |
| Prefill (19 tokens) | 1,2 s (15,5 tok/s) |
| Decode | ~8 tok/s |

É o mais rápido dos três: menos parâmetros, e 3 de cada 4 camadas não têm KV cache.

## Validação contra o oficial

24 camadas com erro relativo ≤ 1,4e-6, logits 8,9e-7, geração gulosa de 24 tokens **idêntica**.
O oficial usa a versão **em blocos** da regra delta no prefill; o motor usa a **recorrente**, token a
token. São matematicamente iguais, e a diferença numérica é de 10⁻⁶.
