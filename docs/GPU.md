# Execução na GPU

## Hoje: CUDA nativo pelo driver (19/12/2026)

O app roda no Windows nativo e fala com a placa **direto pelo driver da NVIDIA**:
- `cudarc` 0.19, só a camada `sys`, carregada em tempo de execução;
- na máquina de destino basta o driver, sem CUDA Toolkit nem runtime;
- código em `motor/src/cuda.rs`; o residente do Gemma 4 em `motor/src/arquiteturas/gemma4_cuda.rs`; a torre
  de visão em `gemma4_visao.rs`.

| Peça | Como |
|---|---|
| Kernels | `motor/kernels/motor.cu`, 19 kernels:<br>• lineares: `gemv_bf16/q8/f32`, `gemm_f32/bf16/q8`;<br>• normas e RoPE: `rmsnorm`, `somar_norma`, `norma_rope`;<br>• atenção: `atencao_parcial`/`atencao_juntar` (decode dividido), `atencao_lote` (prefill causal com janela), `atencao_cheia` (visão, bidirecional);<br>• visão: `norma_rope2d`, `limitar`;<br>• o resto: `gelu_mul`, `somar_escalar`, `softcap`, `argmax` (decode guloso desce só o id). |
| Compilação | `.\rodar.ps1 -Acao kernels` (nvcc do CUDA 13 + MSVC) → `motor.fatbin` (sm_75, 80, 86, 89, 90, 120 + PTX compute_75), embutido no executável com `include_bytes!` |
| Fila | um stream NON_BLOCKING por placa; o memset também é assíncrono no mesmo stream (no stream legado ele corria contra os kernels e dava lixo) |
| Decode | um token inteiro gravado num **grafo CUDA**, cabeça incluída (uma espera por token) |
| Prefill | em lote, blocos de até 512 tokens (`gemm` + `atencao_lote`), escrevendo direto no KV da placa |
| Pesos | Q8 (padrão: 32 int8 + escala f16 por bloco) ou bf16; residentes na placa, com cache por peso |
| Memória | NVML para a VRAM livre (carregado uma vez); contexto primário contado (`Arc<Ctx>`): todo buffer o segura, e a memória nunca é liberada depois do contexto |
| Placas | `CUDA_DEVICE_ORDER=PCI_BUS_ID`; `gpu:0`, `gpu:1` por modelo |

Números (Gemma 4 E2B na RTX 3080 Ti):

| Medida | Valor |
|---|---|
| Decode Q8, guloso (argmax na placa) | 166–174 tok/s |
| Decode Q8, logits baixados (sorteio, esquema, depuração) | 146–148 tok/s |
| Decode bf16 | 111 tok/s |
| Prefill | 1.684 tok/s |
| Torre de visão (280 tokens) | 652 ms |
| GTX 1660 SUPER, decode Q8 | 52,9 tok/s |

Exatidão:
- contra o oficial, a pior camada fica em 6,9e-6;
- GPU × CPU, 600 tokens + 20 de decode: 2,4e-6, com os mesmos tokens.

Tudo em [DESEMPENHO.md](DESEMPENHO.md). Testes: `motor/tests/cuda.rs` (cada kernel × CPU), `cuda_modelo.rs`
(modelo × CPU) e `visao.rs`.

O Qwen e o LFM3 usam o caminho linear a linear (`Calculo::linear` na placa, o resto na CPU), como na fase
cutile descrita abaixo.

---

> **Histórico — fase cutile/WSL2 (03/11/2026).** O resto deste documento descreve a primeira GPU do
> motor: cutile-rs num container Linux, com `motor/src/gpu.rs`, `residente.rs` e a feature `cutile` (hoje
> desligada). Os números abaixo são daquele ambiente. As lições (gemv medido na bancada, grafo CUDA,
> ativação residente) foram portadas para o backend nativo.

> `-Dispositivo gpu` no `rodar.ps1` (gerar, testes, motor do painel). Código: `motor/src/gpu.rs` (linear a
> linear) e `motor/src/residente.rs` (forward inteiro na placa). Placa: RTX 3080 Ti (sm_86, 12 GB),
> container CUDA 13.4. Medido em 03/11/2026.

## Quando a placa enche

O modelo não cai mais: os pesos já estão na RAM, então ele continua por lá (`nucleo/src/instancia.rs`, `com_reserva`).

1. Falta memória na placa: o motor solta a memória das conversas paradas e das decisões, e tenta de novo na placa.
2. Ainda falta: as contas passam para a CPU, mais devagar. No meio de uma resposta, o motor relê a conversa e segue do ponto em
   que estava; o texto que já saiu não se repete (`nucleo/src/geracao.rs`).
3. A cada 60 s, no próximo pedido, ele confere se o modelo cabe na placa com 1 GB de folga e volta sozinho.

A tela **Modelos** avisa enquanto isso durar, e as métricas do pedido dizem `cpu`. Vale para os modelos de texto e visão. Imagem,
3D e voz têm as próprias regras. Teste: `cargo test --release -p nucleo --test placa_cheia`, que simula a placa cheia no meio de uma
resposta do Gemma 4 E2B.

## O que roda na placa

Há dois caminhos na GPU:

| Caminho | Modelos | Na GPU | Na CPU |
|---|---|---|---|
| **residente** (`residente.rs`, §Forward residente) | **Gemma 4** (normal, e QAT com o SRQ desligado) | o forward inteiro: lineares, normas, RoPE, KV cache, atenção, GELU, PLE, cabeça, softcap — gravado num grafo CUDA | embedding do token (uma linha), cos/sen do RoPE, amostragem |
| **linear a linear** (`gpu.rs`) | LFM3, Qwen3.5, Gemma QAT com SRQ; e quando alguém precisa ver cada linear (simulação de precisão, perfil) | todas as lineares (≈ 95% das contas) e a cabeça | RMSNorm, RoPE, atenção, convolução curta, regra delta do Qwen, SRQ do Gemma, amostragem |

Quem escolhe é o modelo: o `Calculo` da GPU responde `gpu()`, e o Gemma usa o caminho residente se os
kernels cobrem o checkpoint (`cabe_residente`). `MOTOR_SEM_RESIDENTE=1` força o linear a linear.

- **Pesos residentes:** cada matriz sobe uma vez, no primeiro uso, e fica na placa. Identificação: endereço
  na RAM + "impressão digital" (tamanho + 16 amostras), porque o endereço sozinho deixava a GPU usar um peso
  velho quando outra matriz era alocada no mesmo lugar (visto no teste).
- **Inteiros do Gemma** (2/4/8 bits): desquantizados ao subir. O SRQ é aplicado na CPU, antes e depois.
- **Aquecimento ao carregar:** um forward descartável sobe os pesos e compila os kernels (JIT). Leva
  ~5 s (Qwen), ~9 s (LFM3) e ~15 s (Gemma).

## Os kernels

| Kernel | Quando | O que faz |
|---|---|---|
| `gemm` | prefill (vários tokens) | `Z = X·Y` em tiles 16×16×8 com `mma` (tensor cores). Calcula `x·Wᵀ` como `(W·xᵀ)ᵀ`: o peso entra como está no arquivo, sem transpor 1,7 bilhão de valores; só a ativação (pequena) é transposta |
| `gemv` | decode (1 token) | matriz × vetor em tiles 16×128: fatia de W × fatia de x (repetida nas 16 linhas) → `reduce_sum`. Lê cada peso uma vez e não completa nada até 16 colunas — o `gemm` baixava 16 MB por token na cabeça do Qwen para usar 1 MB |

## Três otimizações, e o porquê de cada uma

O decode na GPU começou **mais lento** que na CPU (7,1 × 8,3 tok/s no Qwen). O custo não era a conta, era
o vai-e-volta: ~187 lineares por token, cada uma com 4 sincronizações CPU↔GPU.

| Passo | Qwen decode | Por quê |
|---|---|---|
| lineares na GPU (gemm, 4 sincronizações por chamada) | 7,1 tok/s | ~0,75 ms de espera por chamada |
| + `gemv` + tudo encadeado numa sincronização só | 17,3 tok/s | 1 ida e volta por chamada, sem completar até 16 colunas |
| + **fusão** das lineares que leem a mesma entrada (q/k/v/porta, gate/up, qkv/z/a/b do DeltaNet) | **26,4 tok/s** | ~187 → ~97 chamadas por token |

A fusão só junta lineares com a mesma escala de SRQ na entrada. No Gemma QAT cada linear tem a sua, e por
isso ela não se aplica a ele com o SRQ ligado. Com o SRQ desligado, ela se aplica e o teste de referência
confere.

## Resultado

| Modelo | Prefill CPU → GPU | Decode CPU → GPU |
|---|---|---|
| LFM3-1.7B | 4,5 → **49,7 tok/s (11×)** | 3,6 → **20,6 tok/s (5,8×)** |
| Qwen3.5-0.8B | 18,5 → **83,4 tok/s (4,5×)** | 8,3 → **26,4 tok/s (3,2×)** |
| Gemma 4 E2B (SRQ ligado) | 6,8 → **13,3 tok/s (2×)** | 1,13 → **6,3 tok/s (5,6×)** |

`gerar` com 60 tokens, prompt "Explique em três frases o que é uma GPU." Na GPU, os primeiros ~10 tokens
são mais lentos (~90 ms × ~40 ms no Qwen): a placa sai do modo de economia e sobe o clock. O gráfico de tempo
do painel mostra isso.

## Validação

| O quê | Resultado |
|---|---|
| `tests/gpu.rs` — linear f32 (gemm e gemv, 7 formas), inteiros 8/4/2 bits + SRQ, fusão f32, fusão de inteiros + SRQ, cabeça amarrada, sempre contra a CPU | 5/5 · erro ≤ 6e-7; inteiros 100% no mesmo degrau |
| LFM3 na GPU × oficial | pior camada 1,2e-5 · geração gulosa idêntica |
| Qwen3.5 na GPU × oficial | pior camada 1,7e-6 · idêntica |
| Gemma 4 na GPU × oficial (SRQ desligado) | pior camada 2,0e-6 · idêntica |
| CPU × oficial, depois das mudanças (regressão) | LFM3 1,0e-5 · Qwen 1,4e-6 · Gemma 2,6e-6 — iguais a antes |
| Painel com motor em GPU | 19/19 (P-19: GPU × CPU camada a camada, pior 1,6e-6, mesmo token mais provável) |

## bf16 (pesos pela metade)

Desde 03/11/2026 os pesos ficam **em bf16** na RAM e na placa — como vêm no arquivo. A conta continua em f32:
na CPU cada linha é convertida na hora; na GPU os kernels `gemv_bf16`/`gemm_bf16` leem a fatia em bf16 e a
convertem (`convert_tile`) antes de multiplicar. bf16 → f32 é exato, então **os resultados são idênticos** aos
de antes (regressão: os 3 modelos, CPU e GPU, com o mesmo erro até a última casa).

| GPU, f32 → bf16 | Prefill | Decode | Memória dos pesos |
|---|---|---|---|
| LFM3-1.7B | 49,7 → **93,4 tok/s** | 20,6 → **27,6 tok/s** | ~7 → **~3,5 GB** |
| Qwen3.5-0.8B | 83,4 → **89,5 tok/s** | 26,4 → **28,1 tok/s** | ~3 → **~1,7 GB** |
| Gemma 4 E2B-it (normal) | — (não cabia em f32) | **5,7 tok/s** | **~9 GB RAM, ~4,4 GB placa** |

O LFM3 ganha mais porque relê mais pesos por token (o decode é limitado pela leitura); o Qwen já era limitado
pelo custo fixo das idas e voltas. O bf16 é o que permitiu rodar o [Gemma 4 E2B-it](modelos/gemma-4-E2B-it.md).

A cabeça de saída amarrada ao embedding virou uma linear como as outras, apontando para a mesma matriz bf16
(sem cópia). Efeito colateral correto: o "comparar precisão bf16" do painel passou a incluir a cabeça na
simulação (antes ela escapava) — o KL do Qwen foi de 2,0e-4 para 6,8e-4.

## Forward residente (Gemma 4)

O caminho linear a linear paga ~0,3 ms fixos por linear (subir a entrada, alocar a saída, sincronizar,
baixar). No Gemma são 212 lineares por token, com a CPU fazendo o resto entre uma e outra. A carga chega
em rajadas e a placa nem sai do modo de economia: 5,7 tok/s. A investigação está em
[`PERFIL_GPU_GEMMA.md`](PERFIL_GPU_GEMMA.md).

No caminho residente a ativação não sai da placa. Por token, sobem o embedding (1.536 valores), a linha do
PLE (8.960), os cos/sen do RoPE e as posições. Descem os logits. Uma espera por token.

| Peça | Como |
|---|---|
| kernels (`residente.rs`) | recebem **ponteiros** da placa e escrevem no lugar, sem alocar: `gemv` bf16/f32, RMSNorm por linha (com pré-escala), residual + pós-norma (+ `layer_scalar`), norma + RoPE por cabeça (o `v` usa peso 1, cos 1, sen 0), atenção de 1 token com softmax online e janela, GELU-tanh·u, soma escalada, softcap |
| KV cache | na placa, `[cap, nkv·d]` por camada não compartilhada; começa em 256 posições e dobra quando falta (copia na placa) |
| fila | tudo enfileirado com `async_on` numa stream só, em ordem |
| **grafo CUDA** | o corpo do token (PLE + 35 camadas, ~600 kernels) é gravado uma vez e repetido com um `cuGraphLaunch`. Lançar ~600 kernels custava 11,8 ms de CPU por token; com o grafo, 0,9 ms. Para caber num grafo, nenhum argumento pode mudar entre tokens: a linha do KV e a faixa `[ini, fim)` da atenção são lidas de um buffer de posições na placa. O grafo é gravado de novo quando o KV cache cresce (os ponteiros mudam) |
| prompt | token a token, pelo mesmo caminho. A cabeça (262 mil saídas) só roda no último |
| observador (teste de referência, painel "camadas") | sem grafo: sincroniza em cada parte para medir e baixa a saída de cada camada |
| cache do JIT | em disco (`MOTOR_CACHE_JIT`, padrão `/target/cutile-jit`): o segundo processo não recompila os kernels (aquecimento 35 → ~10 s) |

### Duas armadilhas do cutile que custaram caro

- **Especialização por divisibilidade.** O cutile compila uma variante do kernel para cada combinação de
  "maior potência de 2 que divide" cada argumento inteiro (e cada ponteiro). Com `ini`/`fim` da atenção
  como inteiros, cada posição nova caía numa combinação nova e disparava um JIT de segundos: o prompt de 20
  tokens levou 12,9 s. Posições agora vêm da memória (em f32, exatas até 2²⁴), e os buffers são alinhados a
  16 bytes.
- **Tile genérico.** `Tile<f32, {[BM]}>` com `BM` genérico não compila (o JIT mistura `[BM]` e `[16]`). As
  variantes do `gemv` têm o tamanho do bloco fixo no código (8 e 16), e só a fatia e o split-K são genéricos.

### gemv: medir antes de escolher

`examples/gemv_bancada.rs` mede cada forma do Gemma × variantes (bloco de saídas × fatia da entrada ×
split-K), com 200 chamadas por rodada e o melhor de 3. Resultado, em GB/s de pesos lidos:

| Forma | 16×128 (o kernel antigo) | escolhido | ganho |
|---|---|---|---|
| gate+up 1536 × 24576 | 172 | 8×512 → 342 | 2× |
| down 12288 × 1536 | 61 | 8×512, split-K 2 → 237 | 3,9× |
| down 6144 × 1536 | 58 | 8×512, split-K 2 → 212 | 3,7× |
| o 4096 × 1536 | 103 | 8×512 → 224 | 2,2× |
| cabeça 1536 × 262144 | 302 | 8×512 → ~410 | 1,4× |

O bloco de 8 saídas põe o dobro de blocos em voo. As matrizes de entrada longa e saída estreita (`down`)
tinham só 192 blocos percorrendo 12 mil colunas cada um, em série. Dividir a entrada em 2 e somar as partes
num segundo kernel resolve isso. A regra está em `variante_gemv`.

### Resultado (Gemma 4 E2B-it, bf16, RTX 3080 Ti)

| | Linear a linear | Residente | |
|---|---|---|---|
| decode | 5,7 tok/s (109–180 ms/token, variando) | **42–43 tok/s** (23,4 ms/token, estável em 3 rodadas de 400 tokens) | **7,5×** |
| prompt | 22,3 tok/s | **52,6 tok/s** | 2,4× |
| CPU por token | ~110 ms (normas, atenção, GELU, logística) | **0,9 ms** (enfileirar + lançar o grafo) | |
| estado da placa no decode | P5/P3, 10–40% de uso | P3, ~70% de uso | |
| **com a memória travada em P2** (`nvidia-smi -lmc 9251`) | — | **59–60 tok/s** decode · 56–64 tok/s prompt | **10,5×** |

Evolução no mesmo dia: só residente, 25 tok/s → gemv afinado, 29–36 → grafo CUDA, 42–43 → memória da
placa travada em 9.251 MHz, 59–60.

**O clock da memória da placa.** Mesmo com a carga densa, o driver deixa a placa em P3 (memória a 5.001
MHz) durante o decode. "Preferir desempenho máximo" no Painel de Controle NVIDIA **não mudou nada** (medido:
39–40 tok/s, P3). O que muda é travar o clock da memória como administrador:

```powershell
nvidia-smi -i 0 -lmc 9251    # trava a memória no clock de P2 — vale para a máquina toda, até reiniciar
nvidia-smi -i 0 -rmc         # volta ao normal
```

Com a trava, a placa fica em P2 o tempo todo e o decode vai a 59–60 tok/s (estável em 3 rodadas de 400
tokens). O custo é que a memória da placa não desce de clock nem parada: mais consumo e calor em repouso.

**A imagem não consegue exigir isso.** De dentro do container (WSL2) o driver recusa
(`Unable to set Memory locked clocks … Unknown Error`). Só o Windows, como administrador, muda o clock. Por
isso o `rodar.ps1` faz isso sozinho, por tarefas agendadas do Windows:

```powershell
.\rodar.ps1 -Acao placa-instalar   # UMA vez: pede o UAC e registra \EvMach-Prototipos\placa-travar-memoria e
                                   # placa-soltar-memoria (nvidia-smi -lmc <teto do P2> / -rmc)
.\rodar.ps1 -Acao placa-remover    # apaga as duas (e solta o clock)
```

Instaladas, `motor`, `gerar`, `testes` e `shell` na GPU travam o clock antes de subir, e `parar` solta. Uma
tarefa registrada com privilégio elevado pode ser disparada pelo próprio usuário sem UAC, então não se pede
nada depois da instalação. Sem as tarefas, o `rodar.ps1` avisa e segue com o clock livre (~42 tok/s). O
clock vem da lista de suportados (o segundo maior é o teto do P2: 9251 na RTX 3080 Ti) ou de
`-ClockMemoria`.

### Validação

| O quê | Resultado |
|---|---|
| `tests/residente.rs`: cada kernel contra a função da CPU que ele substitui, nas formas do Gemma | 22 conferências, erro ≤ 7,5e-7 |
| `tests/residente_modelo.rs`: prompt de 250 tokens + 16 de decode, GPU (grafo) × CPU a cada passo, passando de 256 posições (o KV cresce e o grafo é regravado) | logits ≤ 5,5e-6, mesmo token mais provável em todos os passos |
| Gemma 4 E2B-it residente × oficial (transformers) | pior camada 1,8e-6 · logits 3,4e-7 · top-5 e geração gulosa idênticos |
| Gemma QAT residente (SRQ desligado) × oficial | pior camada 1,5e-6 · logits 2,0e-6 · idênticos |
| LFM3 (linear a linear, regressão) × oficial | pior camada 1,2e-5 · idêntica |
| Painel com motor em GPU | 21/21 (P-19: GPU × CPU, pior camada 1,4e-6) |

### O que falta

- **Sem a trava de clock, a placa fica em P3** (memória a 5.001 MHz) e o decode em ~42 tok/s. Com
  `nvidia-smi -lmc 9251`, 59–60 tok/s (§Resultado). Não há como pedir P2 de dentro do container.
- **Prompt em lote.** Hoje o prompt entra token a token (52 tok/s). Um prefill em lote precisa de `gemm` e
  atenção causal de vários tokens escrevendo nos buffers residentes.
- **LFM3 e Qwen3.5** ainda vão pelo linear a linear. Faltam kernels de convolução curta (LFM3) e da regra
  delta (Qwen), e o mesmo esqueleto (buffers + grafo).
- **Atenção com mais paralelismo.** Um bloco por cabeça (8 blocos) serve para contextos curtos. Para
  contextos longos, dividir as posições entre blocos (flash-decoding).
