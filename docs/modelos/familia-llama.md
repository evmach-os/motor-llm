# A família do Llama: o que o motor executa

> Código: `motor/src/arquiteturas/llama.rs`.
> Código oficial que o motor reproduz, no transformers 5.22: `models/llama/modeling_llama.py`,
> `models/granite/modeling_granite.py`, `models/granitemoehybrid/modeling_granitemoehybrid.py`,
> `models/ministral3/modeling_ministral3.py`, `models/qwen3/modeling_qwen3.py`,
> `models/qwen3_moe/modeling_qwen3_moe.py` e as escalas de RoPE de
> `modeling_rope_utils.py`.

## O esqueleto comum

Todas são um transformer denso. Cada camada faz:

1. **Atenção:** RMSNorm → q, k, v → RoPE → atenção causal com GQA (KV cache) → o_proj → soma no residual.
2. **MLP:** RMSNorm → `baixo(silu(porta·x) ⊙ cima·x)` → soma no residual.

No fim: RMSNorm → cabeça de saída. A cabeça é própria (`lm_head`) ou amarrada ao embedding.

Na GPU, as lineares sobem para a placa uma a uma ("linear a linear"). A atenção e as normas ficam na CPU.
Por isso o processamento do prompt é mais lento que nos Gemma, que rodam inteiros na placa.

## O que muda em cada uma

| `model_type` | Modelos | Diferença |
|---|---|---|
| `llama` | Llama 3.1/3.2, Llama-3.1-Nemotron-Nano, Manacá 1B (LNCC) | RoPE `llama3`: frequências baixas divididas pelo fator, médias interpoladas (`_compute_llama3_parameters`). Com `attention_bias`/`mlp_bias` (Manacá), as sete lineares da camada têm bias |
| `granite` | Granite 4.2 3B/8B | O embedding sai × `embedding_multiplier`. A atenção usa `attention_multiplier` no lugar de d^-½. Cada soma no residual entra × `residual_multiplier`. Os logits saem ÷ `logits_scaling` |
| `granitemoehybrid` | Granite 4.0 1B/350M | Os multiplicadores do Granite, mais uma MLP fundida: `shared_mlp.input_linear` traz a porta e o "cima" numa matriz só, metade cada. **Só a variante toda de atenção**: os híbridos com Mamba (`-h-`) e os com especialistas são recusados na conferência |
| `qwen3` | Qwen3 denso (0,6B–32B, 2507), Tucano 3 (Polygl0t) | **RMSNorm por cabeça no Q e no K** (`q_norm`, `k_norm`, peso direto, dimensão `head_dim`), aplicada depois da projeção e **antes** do RoPE. `head_dim` explícito (128 no 4B, com hidden 2560). Janela por camada como a `Qwen3Config`: só com `use_sliding_window`, nas camadas de `layer_types` ou de índice ≥ `max_window_layers`. O Tucano 3 usa RoPE `linear` (frequências ÷ `factor` = 4). A MLP nunca tem bias; a atenção segue `attention_bias` |
| `qwen3_moe` | Qwen3 30B-A3B e misturas menores | A atenção do `qwen3`. Nas camadas esparsas a MLP vira N especialistas: o roteador (`mlp.gate`) dá uma nota a cada um, os `num_experts_per_tok` maiores rodam e a saída é a soma pesada (pesos somando 1 só com `norm_topk_prob`). São densas as camadas de `mlp_only_layers` e as que `decoder_sparse_step` pula. **Os especialistas ficam na RAM e rodam na CPU**, mesmo com o modelo na placa |
| `mistral3` → `ministral3` | Ministral 3 3B/8B | O texto mora em `text_config` e os pesos em `language_model.model.*`; a torre de visão é ignorada. RoPE YaRN: frequências entre extrapoladas e interpoladas, com cos e sin × o fator de atenção. A consulta sai × `1 + β·ln(1 + ⌊pos / 16384⌋)` (escala do Llama 4; vale 1 até a posição 16384) |

## Validação contra o oficial

Comando: `.\rodar.ps1 -Acao referencia` e depois `-Acao referencia-teste`, em f32. A comparação é camada a
camada, no último token do prompt "A capital do Brasil é".

| Modelo | Pior camada (CPU) | Pior camada (placa) | Geração gulosa |
|---|---|---|---|
| Llama 3.2 1B (`unsloth/`, cópia idêntica à da Meta) | 2,5e-6 | 6,3e-6 | idêntica |
| Granite 4.0 1B | 5,9e-6 | 5,2e-6 | idêntica (o oficial também responde "São Paulo") |
| Granite 4.2 3B | 2,6e-6 | 4,9e-6 | idêntica |
| Ministral 3 3B | 7,4e-6 | 9,9e-6 | idêntica |

| Tucano 3 1,5B Instruct (`qwen3`, RoPE linear ×4) | 1,6e-6 | 2,8e-6 | idêntica |
| Tucano 3 4B Instruct (`qwen3`) | 2,7e-6 | 4,3e-6 | idêntica |
| Manacá 1B Instruct (`llama` com bias) | 1,7e-6 | 1,9e-6 | idêntica |
| Qwen3-MOE 4×0,6B (`qwen3_moe`, transformers 5.27) | 2,0e-6 | 2,9e-6 | idêntica |
| `tiny-random/qwen3-moe` (uma camada densa e uma esparsa) | 5,6e-7 | — | idêntica |

Logits (CPU / placa): Tucano 3 1,5B 1,1e-6 / 1,9e-6; Tucano 3 4B 2,0e-6 / 2,3e-6; Manacá 9,2e-7 / 2,2e-6.

**Armadilha:** a referência captura a saída do `embed_tokens`, que vem **antes** do `embedding_multiplier`
(×12 no Granite 4.0). Por isso o motor reporta o embedding antes de multiplicar. Antes da correção, a etapa
"embedding" acusava erro de 11, com todas as camadas batendo.

## Qwen3 e Tucano 3

O Qwen3 denso entrou como variante da família (no mesmo `llama.rs`, não num arquivo próprio: muda só a norma por cabeça no Q e no K, a janela por camada e o RoPE linear).
O `qwen3_moe` roda (ver abaixo). O `qwen3_5_moe_text` (Tucano 3 35B-A3B) e os já quantizados (`-FP8`, GGUF) são recusados na
conferência pelo `config.json`.

- **Qwen3 com especialistas (`qwen3_moe`):** no 30B-A3B, 29 dos 30,5 bilhões de pesos são de especialistas. Em Q8 ele
  pede cerca de 32 GB de **RAM** e pouco da placa (só atenção e cabeça). Este tamanho **não foi rodado**: a máquina
  de desenvolvimento não comporta; o que foi conferido é o 4×0,6B, com a mesma arquitetura. Velocidade dele em
  Q8: 17,4 tok/s na CPU e 26,5 tok/s com a placa.
- **Tokenizador do Tucano 3:** próprio (BPE com Metaspace + ByteFallback, 51 440 tokens), no `tokenizer.json`. O
  repositório traz um `tucano3_tokenizer.py` que só reexporta o `TokenizersBackend`: no transformers 5.22 o
  `AutoTokenizer` já usa o pipeline do `tokenizer.json` sem ele — e é o que o motor lê. `<tool_call>`,
  `</tool_call>`, `<think>` e `</think>` são tokens do vocabulário (não especiais): os marcadores de
  `nucleo/src/contexto.rs` os acham.
- **Template:** o do Tucano 3 usa `{%- generation %}` (controle de espaço só de um lado). O motor trocava só as
  formas `{%- generation -%}` e `{% generation %}`: o template não compilava. Agora as quatro combinações
  viram `if true`. Conferido com o `apply_chat_template` oficial (`ferramentas/comparar_template.py`): Tucano 3
  1,5B e 4B **idênticos** caractere a caractere (3 828 caracteres, com ferramentas e resultado).
- **Template no `tokenizer_config.json`:** o Qwen3 oficial (0,6B, 8B…) não tem `chat_template.jinja`; o template
  mora no `tokenizer_config.json`. O motor lê dele quando não há o `.jinja` (texto, ou a lista com o `default`).
  Sem template nenhum, a carga diz o porquê.
- **Pensamento:** o Tucano 3 *Instruct* nunca abre `<think>` (o template só descarta um `</think>` do histórico):
  a capacidade "pensamento" sai desligada pelo template (`catalogo::ajustar_pelo_template`). O Qwen3 oficial
  (`enable_thinking`) e o Tucano 3 *Think* (abre `<think>` na resposta) ficam com ela.
- **Ferramentas:** o template pede o XML do Qwen 3.5 (`<tool_call>\n<function=…>\n<parameter=…>`). Os
  modelos, na geração gulosa, nem sempre seguem:
  - o 1,5B escreveu `<parameter>` como `<cidade>Curitiba</cidade>` → o leitor aceita `<chave>valor</chave>`
    quando a chave é do esquema da ferramenta;
  - o 4B, com o prompt bruto do oficial, escreveu `<function=clima>…</function>` **sem** o `<tool_call>` em
    volta → modelos de template XML agora têm a resposta lida como a do Llama (inteira, se for só o XML);
  - o 4B, com a conversa do teste `estruturado`, escreveu `<function>clima</function>\n<parameter>cidade</parameter>\nCuritiba\n</function>`
    — **o transformers oficial em f32 escreve exatamente o mesmo**. É do modelo; o motor não tenta ler isso.

  Resultado no teste `nucleo/tests/estruturado.rs` (`MOTOR_MODELO_ESTRUTURADO=<pasta>`): 1,5B chama
  `clima {"cidade":"Curitiba"}` e responde com o resultado; o 4B não chama.
- **JSON por esquema:** 10/10 válidas nos dois (1,5B a 42 tok/s; 4B a 13–26 tok/s com a placa dividida com o app
  do dono).

## Manacá 1B Instruct (LNCC)

Llama com bias em q, k, v, o, porta, cima e baixo (`attention_bias` e `mlp_bias`), 24 camadas, tokenizador
SentencePiece unigram de 64 mil com normalização `nmt_nfkc_cf` — **que passa tudo para minúsculas**: a resposta
sai toda em minúsculas (o oficial também). Licença **CC BY-NC 4.0** (não comercial).

O repositório do Hugging Face **não traz template de chat**. O formato do treino é o Alpaca-PT, publicado no
GitHub do LNCC (`docs/serving/alpacapt.jinja`). Para usar no motor, a pasta baixada recebe um
`chat_template.jinja` com esse template, o `bos_token` na frente (o README tokeniza com `add_bos_token`; o motor
não acrescenta tokens especiais) e o system, se houver, antes da primeira instrução. Sem esse arquivo, a carga
falha dizendo que o modelo não traz template. O template não recebe ferramentas: a capacidade sai desligada.
