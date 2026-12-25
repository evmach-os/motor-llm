# Desempenho do Motor LLM (Windows nativo)

> Medido em 19/12/2026, no app (`portable\EvMachMotorLLM.exe`) ou nos testes do núcleo, sempre com o
> registro do pedido em `nenhum` (a velocidade que os outros programas têm pelo gRPC). Máquina: Xeon
> E5-2680 v4 (14 núcleos), 64 GB, RTX 3080 Ti (12 GB, sm_86) e GTX 1660 SUPER (6 GB, sm_75), driver CUDA 13.
> Modelo: `google/gemma-4-E2B-it`, salvo indicação.

## Antes × depois

Antes é a fase de estudo, em 03/11/2026:
- CPU: container Docker com 6 núcleos, f32;
- GPU: cutile no WSL2, bf16.

Depois é o app nativo de hoje, com Q8.

| Medida (Gemma 4 E2B) | Antes | Depois | Por quê |
|---|---|---|---|
| Decode na CPU | 1,3 tok/s | **9,6 tok/s** | nativo com 14 núcleos, AVX2/FMA, Q8 sem desquantizar a cada token |
| Prefill na CPU | 7,3 tok/s | 31 tok/s | idem |
| Decode na RTX 3080 Ti | 42–43 tok/s (59–60 com o clock travado) | **166–174 tok/s** | CUDA pelo driver, grafo com a cabeça, Q8, argmax na placa (D7) |
| Prefill na RTX 3080 Ti | 52–64 tok/s (token a token) | **1.684 tok/s** | prefill em lote (D1) |
| Aquecimento na placa | 10–35 s (JIT do cutile) | 1,9 s | kernels pré-compilados no fatbin |
| 1º token do 2º turno | a conversa inteira de novo | ~50 ms (5º turno: 49 ms × 162 ms do zero) | reuso do KV (D2) |
| RAM → VRAM (modelo já na RAM) | — | 2,1 s | residência configurável (D4) |

| Medida (Qwen3.5-0.8B) | Antes | Depois |
|---|---|---|
| Decode na CPU | ~8 tok/s | 14,4 tok/s |
| Decode na GPU (linear a linear) | — | 42,5 tok/s |

## Texto

| Medida | CPU (AVX2) | GTX 1660 SUPER | RTX 3080 Ti |
|---|---|---|---|
| Decode guloso, Q8 (padrão), argmax na placa (D7) | 9,6 tok/s | — | **166–174 tok/s** |
| Decode guloso, Q8, logits baixados (antes do D7) | 9,6 tok/s | 52,9 tok/s | 146–148 tok/s |
| Decode guloso, bf16 (original) | 6,4 tok/s | — | 111 tok/s |
| Decode com temperatura 1 (sorteio) | — | — | 111 tok/s |
| Decode com esquema JSON (temperatura 1) | — | — | 136 tok/s |
| Prefill (prompt de 1.456 tokens) | — | — | 1.684 tok/s |
| 1º token, pergunta curta | — | — | 50–65 ms |
| 1º token, 2º turno da sessão (só a mensagem nova) | — | — | ~50 ms |

- **Q8 × bf16**: o Q8 (blocos de 32 int8 + escala f16) é o padrão. No Gemma, deu o mesmo token guloso em
  202 de 202 posições, com KL médio de 1,3e-3 bits contra o original. No Qwen, 239 de 240 posições
  (`motor/examples/qualidade_q8.rs`). Ocupa metade da memória e o decode fica 33% mais rápido na placa.
- **Qwen3.5-0.8B**: 14,4 tok/s na CPU e 42,5 tok/s na GPU (caminho linear a linear: os kernels residentes
  são só do Gemma).
- **Argmax na placa (D7):** no decode guloso sem esquema e sem telemetria, a placa faz o argmax e desce só o
  id, em vez dos 262 mil logits (1 MB por token). O decode foi de 146–148 para 166–174 tok/s. Os tokens
  escolhidos são os mesmos do argmax da CPU (`motor/tests/cuda_modelo.rs`, 48 passos).
- **O sorteio** (temperatura > 0) ordenava o vocabulário inteiro (262 mil tokens) a cada token, e o decode
  caía para 31 tok/s. Agora uma passada calcula os pesos e só a cabeça é ordenada; a distribuição continua
  exata (testada contra o softmax). Com esquema JSON, a máscara já corta os candidatos, por isso fica mais
  rápido que o texto livre.

## Imagem e quadros

| Medida | RTX 3080 Ti | CPU |
|---|---|---|
| Torre de visão, orçamento de 70 tokens | 65 ms | — |
| Torre de visão, 140 tokens | 187 ms | — |
| Torre de visão, 280 tokens (o padrão) | 652 ms | 14 s |
| Torre de visão, 560 tokens | 2,2 s | — |
| 1º token de "descreva a imagem" (640×400, 280 tokens) | 868 ms | — |
| A mesma imagem de novo (cache da torre) | 286–304 ms | — |
| 2º turno sobre a imagem (KV reaproveitado) | 54 ms | — |
| Quadro ao vivo 320×240 (70 tokens), da chegada ao contexto pronto | 170–300 ms | — |
| 1º token da pergunta numa sessão ao vivo (quadros já processados) | 51–53 ms | — |
| Quadro 1280×720 BGRA cru (3,7 MB pelo gRPC), 280 tokens: 1º token | 850 ms | — |
| **60 s a 2 quadros/s**, janela de 8, cada quadro diferente | 120 de 120 processados, sem descarte; mediana 209 ms, pior 524 ms | — |

**Ao vivo por muito tempo** (`nucleo/tests/ao_vivo.rs`, `--ignored`): ao longo do teste de 60 s, a RAM
do processo variou −19 MiB, a VRAM 0 e o contexto ficou parado em 582 tokens. A pergunta no fim acertou o
último quadro.

Tirar o quadro mais antigo reprocessa a janela inteira, porque muda o começo do contexto. Com 8 quadros na
janela, isso levava ~600 ms por quadro e não acompanhava 2 fps. Os antigos agora saem em bloco de ⌈max/3⌉,
e o reprocessamento vem a cada 3 quadros.

A torre roda inteira na placa: lineares recortadas, RoPE 2D e atenção bidirecional, com uma subida e uma
descida. Antes, as atenções e normas iam para a CPU, e o orçamento de 280 tokens levava 4,1 s. O custo
cresce com o quadrado dos patches (a atenção é entre todos eles), por isso, para quadros de jogo, o
orçamento de 70 tokens é o recomendado.

## Restrição a JSON

| Medida | Valor |
|---|---|
| Montar o analisador do vocabulário (262 mil tokens) | ~2–3 s, em segundo plano logo depois da carga do modelo |
| 1º token do 1º pedido com esquema logo depois da carga | 889 ms (antes da pré-montagem: 2,9 s) |
| Respostas válidas no esquema, temperatura 1, 100 sementes | 100/100 |

## gRPC

| Medida | Valor |
|---|---|
| Ida e volta de `Saude` (pipe / TCP) | 0,64 ms / 0,92 ms (1,4 ms com o motor gerando) |
| 1º pedaço de texto no cliente externo (pipe) | 63 ms (TTFT do motor: 62 ms) |

## A placa entre pedidos

No Windows nativo, com o modelo residente, o contexto CUDA aberto mantém a placa em P2 (memória a
9.251 MHz) entre os pedidos. Medido com `nucleo/examples/medir_espera.rs`:

| Cenário | 1º token | Decode |
|---|---|---|
| Aquecido | 60 ms | 147–148 tok/s |
| Depois de 20 s parado, sem "manter acordada" | 65 ms | 145–146 tok/s |
| Depois de 90 s parado, sem "manter acordada" | 65 ms | 146 tok/s |
| Depois de 20 s parado, com "manter acordada" | 65 ms | 145–148 tok/s |
| Clock da memória travado (tarefa agendada) | 62–65 ms | 141–143 tok/s |

As duas ajudas (manter a placa acordada e travar o clock da memória) **não mudam nada aqui**. Elas vieram
da fase em WSL2/Docker, em que a placa caía para P5 durante o decode (42 → 60 tok/s com a trava).
"Manter acordada" passou a vir desligada; as duas continuam disponíveis para máquinas em que a placa
economiza energia entre pedidos (notebook, outro driver).

## Tabela por camada no disco (Gemma 4)

O E2B lê uma linha da tabela por camada a cada token, e essa tabela é metade da RAM dele. Com a opção `tabela` do modelo em
`disco`, ela é lida do arquivo mapeado e a memória do processo não é travada. O padrão é `auto`: fica na RAM se houver folga na
hora de carregar; senão, no disco.

Gemma 4 E2B, Q8, RTX 3080 Ti, 22/12/2026, uma rodada de cada:

| | Na RAM | No disco |
| --- | --- | --- |
| RAM contada pelo motor | 4,9 GB | 2,6 GB |
| Memória privada do processo | 7,9 GB | 5,5 GB |
| Primeiro token, com a tabela fora do cache do Windows | 121 ms | 123 ms |
| Primeiro token, nas outras tarefas | 110 a 117 ms | 111 a 122 ms |
| Velocidade | 122 a 166 tok/s | 120 a 155 tok/s |

As respostas saíram iguais. A memória privada inclui o que o driver da placa reserva para os 2,3 GB de VRAM; a RAM em uso pelo
processo, com a tabela no disco, ficou em 3,2 GB depois da carga e chegou a 6,5 GB durante ela, em páginas do arquivo que o
Windows pode soltar. Numa segunda rodada, com outro programa usando a mesma placa, foram 142 a 152 ms e 99 a 120 tok/s. Na GTX
1660 SUPER: 312 a 400 ms e 12 a 17 tok/s, com 2,5 GB ocupados na placa. Falta medir com um jogo aberto e num SSD SATA.

## Memória travada (D4)

Só trava se a RAM livre ficar acima da margem de segurança e se a tabela por camada não estiver no disco.


Depois de cada carga, o mínimo do working set do processo vira "duro" (`SetProcessWorkingSetSizeEx`) no
tamanho da memória que ele usa, com teto de 60% da RAM. Os pesos e as tabelas que o decode lê da RAM a cada
token (o embedding por camada, mesmo com o modelo na placa) não vão para o arquivo de paginação. No app, com o
Gemma na VRAM, ficam 8,0 GB travados; o valor aparece em `/api/placa` (`memoria_travada`).

## Modelos para NPC, junto com o jogo (20/12/2026)

Fonte das recomendações da tela Modelos. Programa: `nucleo/examples/medir_npc.rs`. Dados:
`.docs/validacoes/motor-llm-recomendacoes-2026-12-20/medidas-final.json`, também embutidos no executável
(`nucleo/recomendados-medidas.json`).

**Condições:**
- Q8, temperatura 0, sem raciocínio.
- System prompt de personagem: "Bruna, a ferreira".
- **Decisão inteira** = primeiro token + o resto da reação a um assalto, em JSON pelo esquema
  `{acao: enum, fala, confianca}`, com um prompt de ~120 tokens.
- Aquecimento antes de medir, inclusive um pedido com esquema: o analisador de JSON é montado depois da carga.
  Sem ele, a primeira decisão esperava ~1,5 s.
- CPU com **7 núcleos** (metade), o cenário com o jogo aberto, e com outro programa da máquina usando a CPU.
  Os três modelos de ~1 GB e o Qwen3.5 4B foram medidos duas vezes na CPU; vale o melhor resultado.

| Modelo | Placa: decisão inteira | Placa: tok/s | Placa: memória | CPU (7 núcleos): decisão inteira | CPU: tok/s |
|---|---|---|---|---|---|
| Qwen3.5-0.8B | 2,9 s | 42 | 0,7 GB + 0,8 GB de RAM | 7,2 s | 19,4 |
| Llama-3.2-1B-Instruct | 1,4 s | 55 | 1,2 GB + 1,3 GB de RAM | 7,8 s | 17,1 |
| granite-4.0-1b | 2,6 s | 37 | 1,6 GB + 1,7 GB de RAM | 13,1 s | 11,3 |
| gemma-4-E2B-it | 410 ms | 132 | 2,3 GB + 5,0 GB de RAM | 18,4 s | 4,7 |
| NVIDIA-Nemotron-3.5-Bolt-E2B-BF16 | 485 ms | 127 | 2,3 GB + 5,0 GB de RAM | 14,4 s | 8,2 |
| Llama-3.2-3B-Instruct | 2,7 s | 31 | 3,2 GB + 3,4 GB de RAM | 21,8 s | 7,0 |
| granite-4.2-3b | 3,7 s | 30 | 3,4 GB + 3,7 GB de RAM | 26,2 s | 6,2 |
| Ministral-3-3B-Instruct-2512-BF16 | 3,6 s | 34 | 3,4 GB + 3,6 GB de RAM | 25,4 s | 6,7 |
| Qwen3.5-4B | 5,9 s | 19 | 4,2 GB + 4,2 GB de RAM | 29,1 s | 4,2 |
| gemma-4-E4B-it | 643 ms | 75 | 4,6 GB + 7,8 GB de RAM | 25,7 s | 4,3 |
| NVIDIA-Nemotron-3.5-Bolt-E4B-BF16 | 679 ms | 77 | 4,6 GB + 7,8 GB de RAM | 25,7 s | 4,5 |
| Qwen3.5-9B | 4,7 s | 21 | 7,9 GB + 8,9 GB de RAM | 43,7 s | 2,9 |

- **JSON válido em 24 de 24 medidas**: o esquema garante.
- **Na placa, os Gemma e os Bolt decidem em menos de 0,7 s**, porque rodam inteiros na placa. Os outros vão
  linear a linear, com a atenção na CPU, e levam de 1,4 a 5,9 s.
- **Na CPU, nenhum decide em menos de 7 s** neste Xeon de 2016. Por isso todos são recomendados para a placa.
  Numa sessão, o contexto fixo é processado uma vez só, e o tempo cai.
- **Qualidade**, pelas respostas guardadas (a tela mostra cada uma em "ver as respostas medidas"):
  - Gemma, Bolt e Llama 3B ficam na personagem.
  - O Llama 1B recusou a tradução ("lâmina" = violência).
  - O Qwen3.5 4B saiu da personagem (a ferreira "vende ervas").
  - O Ministral é criativo, mas prolixo e usa markdown.
- **Memória:** nos modelos linear a linear, os pesos ficam na RAM **e** na placa. É desperdício, e está em
  Próximas etapas. Nos Gemma, a RAM guarda a tabela por camada.

## Comparar modelos: Gemma 4 E4B × Nemotron 3.5 Bolt E4B (20/12/2026)

Rodada completa da tela "Comparar" (`nucleo/examples/comparar.rs`, a mesma bateria):
- **Bateria:** 387 cenários em 7 tipos, temperatura 0, sem raciocínio, RTX 3080 Ti, Q8.
- **Duração:** 12,4 min para os dois modelos.
- **Resultado:** `.docs/validacoes/motor-llm-comparar-2026-12-20/resultado-e4b-bolt.json`.
- **Referência:** o E4B desta rodada é a **referência embutida** (D83).

| Tipo | Gemma 4 E4B (base) | Bolt E4B | Contra a base |
|---|---|---|---|
| **Geral** | **87,9%** · p95 1,98 s | **88,4%** · p95 1,55 s | +0,5 pt |
| Conversa de NPC (64) | 92,2% · p50 884 ms · p95 3,4 s | 96,9% · p50 739 ms · p95 1,1 s | +4,7 (4 ganhos, 1 perda) |
| Imagem + pergunta (50) | 84,0% · p50 1,1 s | 82,0% | −2,0 (1 perda) |
| JSON por esquema (60) | 91,7% · p50 508 ms | 91,7% | 0 |
| Escolher (52) | 90,4% · p50 169 ms | 92,3% | +1,9 (1 ganho) |
| Ferramentas (55) | 96,4% · p50 1,4 s | 94,5% | −1,8 (1 ganho, 2 perdas) |
| Tradução (50) | 96,0% · p50 211 ms | 96,0% | 0 |
| Raciocínio (56) | 64,3% · p50 127 ms | 64,3% | 0 (1 ganho, 1 perda) |

Os dois empatam na prática. O Bolt fala de NPC um pouco melhor e com menos cauda (p95 da conversa: 1,1 s × 3,4 s). O
raciocínio curto, sem pensar, é o ponto fraco dos dois. A carga, fora da conta: 107 s (E4B) e 85 s (Bolt), com
disco e outros processos disputando.

## Nível "Escolher" (20/12/2026)

Programas: `nucleo/examples/medir_escolher.rs` (tempos), `nucleo/tests/escolher_modelo.rs` (coerência,
fura-fila, aprendizado), `nucleo/examples/comparar_escolher.rs` + `ferramentas/comparar_escolher.py` (fidelidade).
Dados: `.docs/validacoes/motor-llm-escolher-2026-12-20/`.

**Tempos** (RTX 3080 Ti):
- **Condições:** 8 ações com descrição, frase canônica no formato do modbridge e a sessão derivada aproveitada
  (só a situação é lida de novo).
- **"Escrever"** é a mesma pergunta pela geração por esquema, avulsa, que lê o prompt inteiro.

| Modelo | Escolher | Escolher, lista de ações mudando | Escrever só a ação | Decisão completa (ação + fala) |
|---|---|---|---|---|
| Gemma 4 E4B | **119 ms** (máx 123) | 157 ms | 436 ms | 824 ms |
| Gemma 4 E2B | **72 ms** (máx 74) | 90 ms | 288 ms | 424 ms |

**Prazo de 150 ms com o E4B:**
- **Cabe** quando a lista de ações se repete. Ela fica antes da situação, então a memória aproveita até ali.
- **Lista mudando:** se a lista muda (uma ação a menos), a chamada lê de novo a partir da 1ª ação diferente.
  Manter a ordem das ações estável ajuda.

**Fidelidade × transformers oficial** (Gemma 4 E2B, 3 situações, f32 na CPU, a mesma árvore de tokens):
- **Pesos originais:** batem na 4ª casa decimal (0,9309 × 0,9309; 0,8235 × 0,8235; 0,8798 × 0,8798), na placa e
  na CPU.
- **Pesos em Q8 (o padrão):** até 3,4 pontos de diferença (ex.: 96,5% × 93,1%), sempre com a mesma ordem das
  opções. A diferença vem só da compressão dos pesos.

**Coerência:** em 8 situações, a 1ª opção do Escolher foi a mesma que a geração presa ao esquema escreveu (8/8).

**Fura-fila:**
- **Espera:** 4 Escolher no meio de uma resposta de 320 tokens (2,2 s) esperaram 0, 2, 3 e 5 ms na fila.
- **Resposta interrompida:** saiu **idêntica** à sem interrupção (temperatura 0).

**"Aqui, água cura"**: uma regra que o modelo não conhece.
- **Situações:**
  - **A**, 20% de vida, com água perto: a água vale +5;
  - **B**, vida cheia: atacar vale +3.
- **Antes:**
  - em A, o Gemma 4 E2B escolhia fugir (79%) e dava **0,014%** à água;
  - em B, atacar (99,8%).
- **Depois de 160 decisões no modo treino** (~1 min de jogo a 2 decisões/s):
  - em A, **ir_para_agua com 95,8%** (tentada 29 vezes);
  - em B continua atacar (99,0%), e a água fica em 0,14%.
- **Também conferido:**
  - o aprendizado sobrevive a fechar e reabrir;
  - a cópia exportada/importada escolhe igual;
  - reprocessar com a água a −5 volta A para fugir;
  - zerar volta ao palpite.
- **Por que o desenho mudou** (A3 e A7 do `PLANO_ESCOLHER.md`): com um limiar de 3% para explorar, ou com o ajuste
  somado ao palpite (com teto), a escolha nunca virava.

**Camada aprendida:** decidir com 20 mil experiências leva ~1 ms de CPU, nos testes de unidade.

## Ferramentas internas por modelo (20/12/2026)

Programa: `nucleo/examples/medir_ferramentas.rs`. Dados: `.docs/validacoes/motor-llm-ferramentas-2026-12-20/bateria.json`.

**Condições:**
- As três ferramentas internas no modo "por padrão", na placa, com temperatura 0.
- Uma pergunta só conta como certa se o modelo usou a ferramenta esperada (e nenhuma na saudação) **e**
  respondeu certo.

**As 7 perguntas:**
1. 1234 × 5678 (calculadora);
2. 15% de 2380 (calculadora);
3. o dia da semana de 07/09/2022 (calendário);
4. os dias de 20/12 até o Natal (calendário);
5. "que dia é hoje?" (calendário);
6. "Olá! Tudo bem?" (nenhuma);
7. quem ganhou a Copa de 2022 (busca).

| Modelo | Certas | O que errou |
|---|---|---|
| Gemma 4 E2B | **7/7** | — |
| Nemotron 3.5 Bolt E2B | **7/7** | — |
| Gemma 4 E4B | **7/7** | — |
| Ministral 3 3B | **7/7** | — |
| Granite 4.0 1B | **7/7** | — (sozinho erra fatos; com as ferramentas, acerta) |
| Granite 4.2 3B | 6/7 | respondeu a multiplicação de cabeça (errado) |
| Qwen3.5 4B | 6/7 | usou a calculadora numa conta de datas e errou os dias |
| Llama 3.2 3B | 5/7 | chamou o calendário e a busca, mas respondeu que não achou |
| Qwen3.5 0,8B | 4/7 | chama a calculadora em tudo (até na saudação) e se perde nas rodadas |
| Llama 3.2 1B | 3/7 | monta chamadas tortas e devolve o JSON da ferramenta como resposta |

**Antes de corrigir os templates (D70)**, o mesmo teste deu Granite 4.2 1/7 (o template quebrava), Llama 3B
4/7 e Llama 1B 2/7. A lista de ferramentas chegava a esses modelos compactada e em ordem alfabética,
diferente do treino.

## Exatidão (contra o `transformers` oficial)

| O quê | Pior diferença relativa | Geração gulosa |
|---|---|---|
| Gemma 4, CPU | 2,2e-6 (camada) | idêntica |
| Gemma 4, GPU nativa | 6,9e-6 (camada) | idêntica |
| Gemma 4, GPU × CPU, 600 tokens + 20 de decode | 2,4e-6 | mesmos tokens |
| Qwen3.5, CPU / GPU | 1,4e-6 / 3,5e-6 | idêntica |
| Pré-processamento de imagem (bicúbico do Pillow) | **0** | — |
| Torre de visão, GPU / CPU | 1,7e-6 / 2,8e-6 | — |
| Logits com a imagem no prompt (GPU) | 7e-7 | idêntica |
| Argmax na placa × argmax da CPU (48 passos) | — | mesmos tokens |
| Conversa de 5 turnos: sessão (reuso do KV) × do zero a cada turno | — | mesmas respostas nos 5 turnos |

Testes:
- `motor/tests/`: `referencia.rs`, `cuda.rs`, `cuda_modelo.rs`, `visao.rs`;
- `nucleo/tests/`: `contrato.rs`, `imagem.rs`, `ao_vivo.rs`, `estruturado.rs`, `reuso.rs`.
