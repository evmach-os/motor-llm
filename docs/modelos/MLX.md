# Pesos do MLX: quantização "affine" e o Bonsai ternário

> Código: `motor/src/mlx.rs` (desempacotar, Hadamard, nomes) e `motor/src/pesos.rs` (onde entra na carga).
> Validação: `ferramentas/bonsai_para_bf16.py` + `.\rodar.ps1 -Acao referencia` / `referencia-teste`.

## O formato

O MLX (Apple) publica modelos quantizados no `config.json`:

```json
"quantization": { "bits": 8, "group_size": 64, "mode": "affine" }
```

Cada matriz quantizada vem em três tensores: `<nome>.weight` em `uint32` (`32/bits` valores por palavra, o
primeiro nos bits baixos, ao longo da entrada), `<nome>.scales` e `<nome>.biases` (um por grupo de
`group_size` entradas). O valor é `w = escala · q + bias`. O `config.json` pode trocar bits e grupo de um
módulo (`"<módulo>": {"bits": 8, "group_size": 64}`) ou deixá-lo sem quantizar (`false`). Tensor sem
`.scales` (normas, a torre de visão em FP16) passa direto.

## Decisões

| # | Decisão | Por quê |
|---|---|---|
| M1 | **Desempacotar na carga**, dentro da `Pesos`: `forma`, `dtype`, `tensor` e `bf16` de um `.weight` quantizado já devolvem a matriz desempacotada, em **bf16** | as arquiteturas não mudam: o caminho normal converte para Q8 ou guarda o original. bf16 porque o erro do arredondamento é muito menor que o da quantização de 2/4/8 bits, e a memória fica a do original |
| M2 | Só o modo `affine` de **2, 4 ou 8 bits** (os que dividem a palavra de 32 bits); 3/5/6 bits e os modos `mxfp4`/`nvfp4` são recusados na conferência, dizendo por quê | é o que os modelos pedidos usam; o resto fica recusado antes do download, não quebrado depois |
| M3 | A conta `escala · q + bias` em **f32** (como o `quantized_matmul` do MLX acumula), arredondada uma vez para bf16 | sem arredondamento intermediário |
| M4 | **Nomes do mlx-vlm** respondem pelos do transformers: `language_model.model.*` ↔ `model.language_model.*`, `vision_tower.*` e `multi_modal_projector.*` sem o `model.`, `language_model.lm_head` ↔ `lm_head` | o mesmo carregador lê o original e o MLX |
| M5 | Checkpoint com o metadado `format: mlx`: o Qwen3.5 **não soma 1** nas normas `(1 + w)` | o `sanitize` do mlx-lm guarda essas normas já somadas (conferido: no Bonsai a média da `input_layernorm` é 1,14; no Qwen3.5-4B original, 0,14) |
| M6 | Conv1d do MLX vem `[canais, largura, 1]` (o transformers, `[canais, 1, largura]`): mesma ordem na memória — o LFM3 tira a largura do tamanho, não da forma | |
| M7 | Bonsai (`prism_hadamard_qwen35`): a **rotação de Hadamard é desfeita nos pesos na carga** e o modelo vira um Qwen3.5 comum (`qwen35.rs`) | ver abaixo |

## Bonsai ternário (PrismML, `prism-ml/Ternary-Bonsai-2-4B-mlx-2bit`)

Um Qwen3.5-4B (24 camadas de atenção linear + 8 completas, arquitetura inalterada) com pesos ternários em MLX de
2 bits (grupo 128, escala FP16, `bias = −escala`) e uma rotação de Hadamard embutida. Pelo runtime deles
(`runtime/runtime.py`, `runtime/artifact.py`, `hadamard.json`):

- cada linear marcada aplica, na **entrada**, `fwht(x) = H·(sinais ⊙ x)` antes do `quantized_matmul`
  (Hadamard de Sylvester normalizada, `1/√512`, em blocos de 512; sinais ±1 em `<módulo>.signs`, um por
  largura de entrada: 2560, 4096 e 9216);
- o embedding sai pela inversa: `sinais ⊙ H(linha)`;
- a cabeça de saída é amarrada ao embedding e usa as mesmas linhas, com a transformada direta.

Em todos os casos a conta equivale a trocar cada **linha** da matriz guardada por `sinais ⊙ H(linha)`
(`W·H·D·x = (D·H·Wᵀ)ᵀ·x`, com `H` simétrica). É o que a `Pesos` faz quando há `hadamard_config` no
`config.json` e o `.signs` do módulo. As 201 matrizes giradas (200 lineares + o embedding) são as do
manifesto. `in_proj_a`/`in_proj_b` vêm em f32, sem quantizar nem girar.

Fora, de propósito: a **torre de visão** do Bonsai (FP16, Qwen3.5 — o Qwen3.5 do motor ainda é só texto) e o
`mtp/` (cabeça de rascunho, não baixada).

### Validação

`ferramentas/bonsai_para_bf16.py` refaz tudo à parte do motor, só com numpy/torch: desempacota, desfaz a
rotação, devolve as normas ao formato do transformers (−1) e grava um Qwen3.5 comum em bf16. O transformers
oficial (f32, CPU) roda esse checkpoint; o motor carrega o **MLX direto** e compara camada a camada:

| | CPU |
|---|---|
| embedding | 0 (idêntico bit a bit: mesma conta, mesmo arredondamento) |
| pior camada | 2,2e-6 |
| logits | 6,2e-7 |
| geração gulosa | idêntica: " a cidade de Brasília, localizada no centro-oeste do país. O governo federal é representado pelo Presidente da República," |

Que o oficial gere texto coerente sobre o checkpoint convertido prova, por fora do motor, que desempacotar +
desfazer a rotação + as normas estão certos; o motor bater com ele prova que a carga direta do MLX faz a mesma
coisa. Gera português coerente na placa e na CPU (`gerar`). Template idêntico ao `apply_chat_template`.

## LFM3-VL-2B-MLX-8bit

O mesmo LFM3-VL-2B (`docs/modelos/LFM3-VL-2B.md`) em MLX de 8 bits, grupo 64 (só o texto; a torre de visão e o
projetor vêm em bf16, sem quantizar). Comparado com a referência oficial do **original** (bf16 → f32):

| | MLX 8 bits × oficial do original |
|---|---|
| embedding | 7,9e-3 (o erro da quantização de 8 bits) |
| pior camada | 7,2e-2 |
| logits | 4,7e-2 |
| top-5 | a mesma ordem |
| geração gulosa | idêntica |

E com o chat ("Explique em três frases o que é uma GPU.", Q8, CPU) as duas versões escrevem o mesmo texto nos 60
tokens.
