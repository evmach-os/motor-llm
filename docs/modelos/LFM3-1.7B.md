# LFM3-1.7B — o que o motor executa, passo a passo

> Rastro real: `.\rodar.ps1 -Acao gerar -Dispositivo cpu -Modelo LiquidAI/LFM3-1.7B -Rastro -Texto "Qual é a capital do Brasil?"`
> (saída completa em `.docs/validacoes/motor-llm-2026-11-03/rastro-LFM3-1.7B.txt`).
> Código oficial que o motor reproduz: [`modeling_lfm3.py`](https://huggingface.co/LiquidAI/LFM3-1.7B/blob/f382538cba9c99c6706a608e91c567c7b530b751/modeling_lfm3.py), da Liquid AI.

## O modelo em uma tabela

| | |
|---|---|
| Família | LFM3 (Liquid AI), `model_type: lfm3` |
| Parâmetros | 1,73 bilhão, em **bf16** no arquivo (3,46 GB) |
| Camadas | **24**: 13 convoluções curtas · 5 atenções com janela de 256 · 6 atenções globais |
| Ordem das camadas | conv, conv, **global**, conv, *janela*, conv, **global**, conv, *janela*, … (alternando) |
| Largura (hidden) | 2048 |
| Atenção | 16 cabeças de Q × 128 · 4 cabeças de K/V (GQA: cada K/V serve 4 Q) |
| MLP | SwiGLU com 7680 no meio |
| Vocabulário | 128.000 tokens · contexto até 256K |
| Saída | **amarrada** ao embedding (a mesma matriz entra e sai) |

## 1. Subir o processo

`rodar.ps1` sobe o container (Ubuntu + CUDA 13.4 + Rust), com o volume `/modelos` e
`MOTOR_MODELO=/modelos/LFM3-1.7B`, e roda `motor/src/bin/gerar.rs`.

## 2. Carregar o modelo (~13 s)

`arquiteturas::carregar` (`motor/src/arquiteturas/mod.rs`):

1. Lê `config.json` e vê `model_type: "lfm3"` → usa `arquiteturas/lfm3.rs`.
2. Abre `model.safetensors` por **mmap** (`pesos.rs`): o arquivo é mapeado na memória, nada é lido
   ainda. Do cabeçalho JSON sai a lista dos 286 tensores (nome, tipo, forma, posição).
3. Para cada camada, pede os tensores dela e converte **bf16 → f32**:
   - camada conv: `in_proj` [6144×2048], `out_proj` [2048×2048], o filtro da convolução [2048×7];
   - camada de atenção: `q_proj` [2048×2048], `k_proj`/`v_proj` [512×2048], `o_proj`, `gate_proj` [16×2048],
     `q_norm`/`k_norm` [128];
   - todas: MLP `w1`/`w3` [7680×2048], `w2` [2048×7680] e quatro normas [2048].
4. Calcula as **frequências do RoPE** de cada tipo de atenção. Global: θ = 1.000.000, só metade das
   frequências gira (as outras 32 são zero, "cauda zerada"). Janela: θ = 10.000, todas as 64 giram.
5. Embedding [128000×2048] e a norma final.

Resultado: **~7 GB de f32 na RAM**.

Em seguida carrega o `tokenizer.json` e descobre os **tokens de fim**: `[124900]` = `<|im_end|>`.

## 3. Receber o prompt

Hoje o `gerar` é de disparo único: o prompt chega como argumento de linha de comando. Ainda não há um
laço de conversa esperando a próxima mensagem.

## 4. Montar o chat (template Jinja)

`prompt_chat` (`motor/src/lib.rs`) renderiza o `chat_template.jinja` **do próprio modelo**, com a
mensagem do usuário e `add_generation_prompt = true`:

```
<|startoftext|><|im_start|>user\nQual é a capital do Brasil?<|im_end|>\n<|im_start|>assistant\n<think>
```

O template termina abrindo `<think>`: o modelo **começa raciocinando**. O `{% generation %}` do
template, extensão do transformers, vira um `if true` antes de renderizar.

## 5. Tokenizar

Tokenizador **BPE em bytes** (*byte-level BPE*, o mesmo esquema do GPT-2). O texto vira bytes UTF-8, e
pares frequentes de bytes são fundidos em tokens pelas regras do `tokenizer.json`. Por isso aparecem
`Ġ` (= espaço antes da palavra), `Ċ` (= quebra de linha) e `Ã©` (= os 2 bytes do "é").

| # | id | token | | # | id | token |
|---|---|---|---|---|---|---|
| 0 | 124894 | `<\|startoftext\|>` | | 9 | 14605 | `ĠBrasil` |
| 1 | 124899 | `<\|im_start\|>` | | 10 | 39 | `?` |
| 2 | 5922 | `user` | | 11 | 124900 | `<\|im_end\|>` |
| 3 | 207 | `Ċ` | | 12 | 207 | `Ċ` |
| 4 | 24777 | `Qual` | | 13 | 124899 | `<\|im_start\|>` |
| 5 | 1024 | `ĠÃ©` | | 14 | 63514 | `assistant` |
| 6 | 267 | `Ġa` | | 15 | 207 | `Ċ` |
| 7 | 5205 | `Ġcapital` | | 16 | 124901 | `<think>` |
| 8 | 611 | `Ġdo` | | | | |

**17 tokens.** Os especiais (`<|im_start|>` etc.) são **um** token cada, não texto.

## 6. Preparar a memória da geração (estado)

`novo_estado` cria, por camada:
- **conv**: um histórico com as últimas 6 entradas da convolução (largura 7 − 1), começando em zero;
- **atenção**: o **KV cache**, vazio.

## 7. Prefill: o prompt inteiro de uma vez (17 tokens, ~2,8 s na CPU)

`forward` em `arquiteturas/lfm3.rs`, com `t = 17`:

1. **Embedding**: cada id vira a sua linha da tabela → `x` [17×2048].
2. **Para cada uma das 24 camadas**:
   1. `operator_norm` (RMSNorm) em `x`.
   2. O **operador** da camada:
      - **convolução curta** (`Lfm3ShortConv`):
        1. `in_proj` → [17×6144], fatiado em **B**, **C** e **x** (2048 cada);
        2. `B ⊙ x` (produto elemento a elemento) → as 6 linhas do histórico vão na frente;
        3. **convolução causal de largura 7** por canal: cada token mistura a si mesmo e os 6 anteriores;
        4. `C ⊙ conv`, depois `out_proj` → [17×2048];
        5. guarda as últimas 6 linhas no histórico;
      - **atenção** (`Lfm3Attention`):
        1. `q_proj` [17×2048] (16 cabeças), `k_proj`/`v_proj` [17×512] (4 cabeças);
        2. **QK-norm**: RMSNorm em cada cabeça de Q e de K;
        3. **RoPE**: gira pares de dimensões conforme a posição (0…16);
        4. K e V vão para o **KV cache**;
        5. para cada token e cabeça: notas `q·k / √128` contra as posições anteriores (causal). Na
           camada de janela, só as últimas 256. Depois softmax e soma ponderada dos V;
        6. **porta**: `sigmoid(gate_proj(x))`, um número por cabeça, multiplica a saída da cabeça;
        7. `o_proj` → [17×2048].
   3. `post_operator_norm` (o "sanduíche") e **soma residual**: `x = x + saída`.
   4. `ffn_norm` → **MLP**: `w2( silu(w1·x) ⊙ w3·x )`, com 7680 no meio → `post_ffn_norm` → residual.
3. **Norma final** (`embedding_norm`) só no último token.
4. **Logits**: `h · Eᵀ` — o vetor final contra as 128.000 linhas do embedding → 128.000 notas.

## 8. Escolher o próximo token

Guloso: o de maior nota (`argmax`). Primeiros passos do rastro:

| passo | 1º | 2º | 3º |
|---|---|---|---|
| 0 | `The` 82,4% | `We` 15,1% | `*` 2,2% |
| 1 | `Ġuser` 100% | `Ġquestion` | `Ġquery` |
| 2 | `Ġasks` 89,2% | `Ġis` 10,7% | `Ġasked` |
| 5 | `Qual` 100% | `What` | `Quais` |

O modelo pensa **em inglês** dentro do `<think>`, mesmo com a pergunta em português.

## 9. Decode: um token por vez (~4,9 tokens/s na CPU)

Cada token escolhido volta como entrada com `t = 1`, na posição seguinte (17, 18, …):
- **conv**: usa as 6 entradas do histórico e as atualiza. Custo **fixo**, não cresce com a conversa;
- **atenção global**: lê todo o KV cache, que **cresce 1 linha por token**;
- **atenção de janela**: lê só as últimas 256 posições.

Só 6 das 24 camadas pagam memória crescente. É o motivo do desenho híbrido: contexto longo barato.

## 10. Parar e mostrar

- Para quando sai `<|im_end|>` (id 124900) ou ao atingir `--tokens`.
- A cada token, decodifica a lista inteira e imprime só o pedaço novo. Um token pode ser meio caractere
  UTF-8 (o `Ã©` são 2 bytes), então imprimir token a token quebraria acentos.

## Números (CPU, Xeon E5-2680 v4, 6 núcleos, f32)

| Etapa | Tempo |
|---|---|
| Carregar | ~13 s |
| Prefill (17 tokens) | 2,8 s (6,2 tok/s) |
| Decode | 4,9 tok/s |

## Validação contra o oficial

`.\rodar.ps1 -Acao testes`: 24 camadas com erro relativo ≤ 1,0e-5, logits 4,6e-6 e geração gulosa de
24 tokens **idêntica** ao `transformers`.
