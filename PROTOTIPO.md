# Motor LLM — o mestre dos modelos de linguagem da máquina (app de PC, Rust, GPU nativa)

| Campo | Valor |
|---|---|
| **Status** | utilizável:<br>• app de PC com motor próprio e GPU nativa;<br>• gRPC local;<br>• imagem e quadros ao vivo;<br>• JSON por esquema e ferramentas;<br>• cliente C# opcional para o modbridge, com guia.<br>Plano `docs/PLANO_APP_DESKTOP.md` E0–E9 entregue em 19/12/2026 |
| **Tipo** | programa (app de PC: `portable\EvMachMotorLLM.exe`) + motor de inferência em Rust |
| **Criado em** | 2026-11-03 (estudo do motor) · app de PC desde 2026-12-19 |
| **Produto relacionado na plataforma** | consumidor principal: [ModBridge](https://github.com/evmach-games/modbridge) |

## Hipótese

> Acreditamos que um motor de LLM **escrito do zero em Rust**, com resultado idêntico à implementação
> oficial, pode ser o **mestre local** dos modelos de linguagem da máquina: um app de PC que outros
> programas (o modbridge, um jogo) usam por gRPC em streaming — texto, imagem, quadros ao vivo, JSON por
> esquema e ferramentas —, rápido o bastante para um NPC conversar em tempo real.
> Saberemos que deu certo quando outro processo conversar com o motor pelo pipe com 1º token na casa
> das dezenas de ms e ~150 tok/s na GPU, e a saída bater com o `transformers`.

## Como usar

1. Copie `portable\` para onde quiser e execute **`EvMachMotorLLM.exe`**. Não precisa instalar nada; o
   WebView2 já vem com o Windows.
2. Na tela **Modelos**, baixe o Gemma 4 E2B (~10 GB) se `portable\dados\modelos` ainda não o tiver.
   Outros modelos vêm de **Adicionar do Hugging Face**: procure pelo nome (ou cole `dono/modelo`). O motor
   confere cada resultado antes de baixar (roda ou não, e por quê; cabe na placa ou só na RAM). Ao terminar
   o download, ele testa o modelo sozinho (carrega e faz uma pergunta de controle). Modelos de acesso
   restrito pedem o token do Hugging Face em **Configurações**.
   Escolha, por modelo:
   - o **dispositivo**: CPU, GPU 0 ou GPU 1;
   - a **residência**: VRAM, RAM ou disco;
   - a **precisão**: Q8 (padrão) ou original;
   - se ele é **pré-carregado** ao abrir o app.
3. **Conversa**: chat com streaming. Dá para anexar imagens, mostrar o raciocínio, passar um esquema
   JSON e usar ferramentas de teste. Você faz o papel do programa: o modelo pede a ferramenta, você
   devolve o resultado. Cada resposta leva à **Depuração**: linha do tempo, tokens com candidatos,
   camadas e precisão. Em **Exportar…**, um ou vários pedidos vão para um arquivo (Markdown ou JSON) em
   `dados\exportacoes`, com as partes escolhidas.
   O alternador **Conversa | Escolher** testa o nível "Escolher": uma situação e uma lista de ações viram a
   chance de cada ação (palpite do modelo × final). Os botões "deu certo" e "deu errado" treinam na mão.
3b. **Aprendizado**: as tarefas que o nível "Escolher" aprendeu (por modelo), a curva da recompensa e as últimas
   decisões, com o que o jogo respondeu (as partes da recompensa). Também zerar, exportar, importar e abrir a pasta
   (`dados\aprendizado`).
4. **Outros programas** usam o gRPC local: o pipe `\\.\pipe\motor-llm` e o TCP `127.0.0.1:47950`.
   - Contrato: `protocolo/proto/motorllm.proto` (pacote `motorllm.v1`).
   - A tela **Conexões** mostra os clientes, as sessões e um exemplo de conexão copiável.
   - Exemplo completo em Rust: `nucleo/examples/cliente_externo.rs`.
   - **C# / modbridge**: a biblioteca pronta `ModBridge.Llm` (`clientes/csharp/`) e o guia
     [docs/INTEGRACAO_MODBRIDGE.md](docs/INTEGRACAO_MODBRIDGE.md). Com ela, `ctx.Llm().Session("lia").AskAsync(…)`,
     `AskJsonAsync<T>`, `DescribeImageAsync(frame.ToLlmImage())`, `Live(…)` e `AskWithToolsAsync(…)`.
5. O X da janela só esconde: o motor continua atendendo. Para sair: bandeja › Sair.

Toda opção da tela tem o "?" com para que serve, como configurar e um exemplo.

```powershell
.\rodar.ps1 -Acao portable     # gera portable\EvMachMotorLLM.exe a partir do código (front + app)
.\rodar.ps1 -Acao abrir        # abre o app
.\rodar.ps1 -Acao testes       # cargo test + clippy + build/lint do painel
.\rodar.ps1 -Acao validar      # ponta a ponta com o app rodando: telas, conversa, imagem, ferramenta, JSON, cliente gRPC externo
.\rodar.ps1 -Acao kernels      # recompila motor\kernels\motor.cu (nvcc + MSVC) → motor.fatbin
```

## Escopo

**Dentro:**

| Capacidade | Como |
|---|---|
| Texto em streaming | contrato `motorllm.v1`:<br>• **canal bidirecional contínuo** (`Canal`): sessões, quadros, gerações, cancelamento;<br>• pergunta avulsa (`Gerar`);<br>• modelos, carga com progresso, saúde. |
| Sessões com o KV vivo | o turno novo processa só o que mudou (maior prefixo comum); system prompt processado ao abrir |
| Imagem (Gemma 4) | PNG/JPEG/WebP/BMP/GIF ou pixels crus BGRA/RGBA/RGB; orçamento de 70 a 1120 tokens; cache da torre por imagem |
| Quadros ao vivo | sessão `ao_vivo`:<br>• janela de `max_quadros`;<br>• instante `mm:ss` de cada quadro;<br>• descartar quadro que chega com a sessão ocupada;<br>• geração automática a cada N ms (efêmera). |
| JSON por esquema | `esquema_json` em qualquer pedido: a saída só pode ser JSON válido nele |
| Ferramentas | declaradas na sessão; `ChamadaFerramenta` → o programa executa → `ResultadoFerramenta` |
| CPU ou GPU, RAM ou VRAM | por modelo, na tela; um modelo em cada placa, se quiser |
| Fila por modelo | uma geração por vez por modelo; prioridade por pedido; posição na fila informada |
| App de PC | janela sem moldura, bandeja, instância única por pasta de dados, iniciar com o Windows, selo "Protótipo" |
| Nível "Escolher" e aprendizado (contrato v2) | escolher uma ação de uma lista sem escrever (probabilidade de cada uma numa leitura); camada aprendida por (modelo, tarefa) com as recompensas do cliente; exploração auto/desligada/treino; fura-fila entre tokens; prazo; menu Aprendizado; modo Escolher na Conversa; RPCs de gestão (tarefas, zerar, exportar, importar, reprocessar). Desenho: `docs/PLANO_ESCOLHER.md` |
| Ferramentas internas | calculadora, calendário e busca na web executadas pelo motor no meio da resposta; modo geral (desativado, sob demanda, por padrão) + liga/desliga em Configurações; o pedido escolhe por `ferramentas_internas`; o uso sai no fluxo, no `Fim` e na tela (Conversa e Depuração) |
| Modelos online (contrato v3) | Claude, GPT, Grok, Nemotron (NVIDIA), Gemini, DeepSeek, MiniMax, GLM (Z.ai) e OpenRouter pelo nome `provedor:modelo`, com a mesma paridade dos locais (streaming, imagem, JSON por esquema, ferramentas, raciocínio, tokens e custo, cancelamento). **Consentimento obrigatório e central** (no núcleo): sem o aceite nada sai do computador; aceite único com data, revogável; o padrão online cai para a reserva local ao revogar. Chaves por provedor com DPAPI, nunca no registro nem no gRPC. RPCs `Online` e `DecidirConsentimento` para o Studio. Desenho e validação: `docs/ONLINE.md` |
| Modelos do Hugging Face | busca na tela Modelos (por nome, assunto, `dono/modelo` ou endereço):<br>• conferência antes de baixar, com as regras do carregamento (`motor::arquiteturas::conferir`);<br>• onde cabe (placa, RAM ou não cabe), pela estimativa em Q8;<br>• download com retomada, nova tentativa e cancelamento;<br>• teste automático depois do download;<br>• token pessoal opcional (DPAPI) para modelos restritos;<br>• remover modelo. |

**Fora, de propósito:**

- **Áudio e vídeo de arquivo.** O pedido do dono foi "só imagem agora" (Q2). O contrato já tem os tipos
  `Audio`/`Pcm` e responde `SEM_SUPORTE_A_MIDIA`.
- **Chave de acesso.** Decisão Q7: a escuta é só em 127.0.0.1 e no pipe local, e a API do painel confere
  `Host` e `Origin`.
- **Lote contínuo** (várias gerações no mesmo forward) e **decodificação especulativa**. Decisão Q4:
  fila por modelo.
- **Visão do Qwen e do LFM3, e forward residente na GPU desses dois.** Eles rodam texto, na GPU pelo
  caminho linear a linear.
- **Linux, macOS e placas não NVIDIA.** A GPU é CUDA pelo driver da NVIDIA (sm_75 em diante), com **driver 580 ou mais novo** (CUDA 13; D87).
- **Arquiteturas além de Gemma 4, Qwen3.5, LFM3 e da família do Llama (Llama, Granite, Ministral 3).** Ficam
  de fora as variantes MoE (Gemma 4 26B-A4B, Qwen3.5 MoE), o Gemma 4 31B (atenção k=v), o 12B
  (`gemma4_unified`), os híbridos com Mamba (Nemotron 3 Nano, Granite 4.0 H) e o Ergo da Amazon (1,1 trilhão
  de parâmetros). Cada arquitetura nova é código nativo validado contra o oficial. A busca mostra o motivo de
  cada uma não rodar.
- **Pesos já quantizados por outra ferramenta** (GGUF, ONNX, MLX, FP8, GPTQ, AWQ). O motor lê os pesos
  originais em bf16 e quantiza ele mesmo (Q8). A exceção é o QAT do Gemma.

## Modelos suportados

| Modelo | Texto | Imagem / quadros | GPU | Licença |
|---|---|---|---|---|
| `google/gemma-4-E2B-it` ⭐ padrão | ✅ (raciocínio, ferramentas, JSON) | ✅ | forward inteiro na placa | Apache 2.0 |
| `google/gemma-4-E4B-it` | ✅ (raciocínio, ferramentas, JSON) | ✅ (× oficial: logits 1,4e-6, geração idêntica) | forward inteiro na placa: 87 tok/s na RTX 3080 Ti | Apache 2.0 |
| `Qwen/Qwen3.5-0.8B` | ✅ (raciocínio, ferramentas, JSON) | — | linear a linear | Apache 2.0 |
| `Qwen/Qwen3.5-2B` | conferido pelo `config.json` (mesma estrutura do 0,8B); não baixado | — | linear a linear | Apache 2.0 |
| `Qwen/Qwen3.5-4B` | ✅ (× oficial: pior camada 2,8e-6, geração idêntica) | — | linear a linear | Apache 2.0 |
| `Qwen/Qwen3.5-9B` | ✅ (teste depois do download: "Brasília"; 17 tok/s e carga de 29 s na RTX 3080 Ti) | — | linear a linear | Apache 2.0 |
| `Qwen/Qwen3.5-27B` | baixado e conferido; **não testado**: em Q8 precisa de ≈29,5 GB de RAM livre (só CPU) | — | CPU | Apache 2.0 |
| `LiquidAI/LFM3-1.7B` | ✅ | — | linear a linear | LFM Open License v1.0: uso comercial só abaixo de US$ 10 mi/ano |
| `google/gemma-4-E2B-it-qat-mobile-transformers` | ✅ (cobertura de QAT/SRQ) | — | CPU | Apache 2.0 |
| `nvidia/NVIDIA-Nemotron-3.5-Bolt-E2B-BF16` (Gemma 4 por dentro) | ✅ (× oficial: pior camada 2,5e-6, geração idêntica) | arquitetura do Gemma 4 | forward inteiro na placa | NVIDIA Open Model |
| `nvidia/NVIDIA-Nemotron-3.5-Bolt-E4B-BF16` | ✅ (teste depois do download) | arquitetura do Gemma 4 | forward inteiro na placa | NVIDIA Open Model |
| `Polygl0t/Tucano3-4B-Instruct` 🇧🇷 (`qwen3`) | ✅ JSON; ferramentas fora do formato (o oficial faz igual) (× oficial: pior camada 4,3e-6, geração idêntica) | — | linear a linear | Apache 2.0 |
| `Polygl0t/Tucano3-1.5B-Instruct` 🇧🇷 (`qwen3`) | ✅ JSON, ferramentas (× oficial: 2,8e-6, geração idêntica) | — | linear a linear | Apache 2.0 |
| `maritaca-ai/S5-nano` 🇧🇷 (Qwen3.5-4B da Maritaca) | ✅ (raciocínio, ferramentas, JSON) (× oficial: 3,9e-6, geração idêntica); MTP e visão ignorados | — | linear a linear | Apache 2.0 |
| `AIInstituteLNCC/manaca-1b-instruct` 🇧🇷 (`llama` com bias) | ✅ JSON; sem ferramentas (o template não tem) (× oficial: 1,9e-6, geração idêntica). O repositório não traz template de chat: o motor embute o Alpaca-PT do GitHub oficial | — | linear a linear | **CC BY-NC: não comercial** |
| `LiquidAI/LFM3-VL-2B` | ✅ só o texto (× oficial: 4,8e-6, geração idêntica); **a torre de visão ainda não** (`docs/modelos/LFM3-VL-2B.md`) | — | linear a linear | LFM Open License |
| `LiquidAI/LFM3-VL-2B-MLX-8bit` (formato MLX) | ✅ só o texto: MLX 8 bits desempacotado na carga (× original: logits 4,7e-2, o erro da quantização; mesmo top-5, geração idêntica) | — | linear a linear | LFM Open License |
| `prism-ml/Ternary-Bonsai-2-4B-mlx-2bit` (Qwen3.5-4B ternário, MLX 2 bits + Hadamard) | ✅ texto (× oficial no checkpoint desfeito: 2,2e-6, geração idêntica). No motor vira Q8: perde a vantagem de tamanho (1,9 → ~4,5 GB) | — (visão do Qwen3.5 ainda não) | linear a linear | Apache 2.0 |
| `unsloth/Llama-3.2-1B-Instruct` (cópia idêntica da Meta) | ✅ (× oficial: pior camada 2,5e-6, geração idêntica) | — | linear a linear | Llama 3.2 |
| `unsloth/Llama-3.2-3B-Instruct` | ✅ (teste depois do download) | — | linear a linear | Llama 3.2 |
| `ibm-granite/granite-4.0-1b` (`granitemoehybrid`, toda de atenção) | ✅ (× oficial: pior camada 5,9e-6) | — | linear a linear | Apache 2.0 |
| `ibm-granite/granite-4.2-3b` (`granite`) | ✅ (× oficial: pior camada 2,6e-6) | — | linear a linear | Apache 2.0 |
| `mistralai/Ministral-3-3B-Instruct-2512-BF16` (`mistral3`, só o texto) | ✅ (× oficial: pior camada 7,4e-6) | — | linear a linear | Apache 2.0 |

Qualquer outro repositório do Hugging Face com essas arquiteturas (ajustes finos da comunidade, por exemplo)
passa pela mesma conferência na busca da tela Modelos.

Os passo a passo de cada arquitetura estão em [docs/modelos/](docs/modelos/). Para um modelo novo, basta um
arquivo em `motor/src/arquiteturas/` implementando `ModeloLLM`, o `model_type` em `arquiteturas/mod.rs` e o
código oficial em `referencias-modelos/<modelo>/`. Pesos ficam em `portable\dados\modelos`, nunca no git.

## Organização

```
motor/        o motor de inferência (biblioteca)
  src/arquiteturas/  gemma4.rs (+ gemma4_cuda.rs: residente na placa · gemma4_visao.rs: torre de visão) · qwen35.rs · lfm3.rs
  src/cuda.rs        GPU nativa: CUDA pelo driver (cudarc), kernels de motor.fatbin, grafo CUDA, NVML
  src/imagem.rs      pré-processamento de imagem igual ao oficial (bicúbico do Pillow em ponto fixo)
  src/comum.rs       Linear (f32/bf16/Q8/inteiros+SRQ), Embedding, Estado/KV, Entrada (token ou vetor), Visao
  src/ops.rs         operações em CPU (AVX2/FMA com detecção em tempo de execução)
  src/template.rs    chat_template.jinja do modelo (minijinja)
  kernels/           motor.cu → motor.fatbin (sm_75…sm_120 + PTX), embutido no binário
protocolo/    motorllm.proto (contrato externo, pacote motorllm.v1) · motor.proto (eventos de depuração)
nucleo/       o mestre: modelos, fila por modelo, sessões e KV, geração, mídia, ao vivo, JSON (llguidance),
              ferramentas, servidor gRPC (pipe + TCP), API do painel, registro
app/          o executável: janela (tao/wry/WebView2), bandeja, painel embutido, instância única
src/          o painel (React + @evmach/ui): Conversa, Depuração, Modelos,
              Conexões, Desempenho, Configurações
clientes/csharp/  ModBridge.Llm (cliente C# opcional, net10.0) · ModBridge.Llm.Teste (contra o motor rodando) ·
              integracao-modbridge/ (csproj da versão modbridge, cola com o ScriptContext, exemplo 09,
              validacao/validar-integracao.ps1)
ferramentas/  referencia.py / referencia_imagem.py (valores oficiais, só validação) · validar-app.mjs ·
              compilar-kernels.ps1 · amostras/casa.png (imagem sintética de teste)
docs/         PLANO_APP_DESKTOP.md (plano e andamento) · DESEMPENHO.md · INTEGRACAO_MODBRIDGE.md · GPU.md ·
              PAINEL.md · modelos/
```

Legado da fase de estudo:
- **removidos em 19/12/2026**, como o plano manda (substituídos pelo app, P1):
  - o painel antigo (`painel/`);
  - o `motor/src/bin/trabalhador.rs`;
  - o `ferramentas/validar-painel.ps1`;
- cópia de segurança em `.backup/legado-fase-estudo-2026-12-19.zip` (local, fora do git);
- **ficam como histórico** (Q1/B9): `docker/` e o backend cutile (feature `cutile`, desligada).

## Desempenho

Na RTX 3080 Ti, com o Gemma 4 E2B em Q8:

| Medida | Valor |
|---|---|
| Decode | 166–174 tok/s (guloso, argmax na placa) |
| 1º token, pergunta curta | 50–65 ms |
| Prefill | 1.684 tok/s |
| Imagem, 1º token | 0,9 s (0,3 s com a imagem em cache) |
| Quadro ao vivo de 70 tokens | ~0,2 s |
| `Saude` pelo pipe | 0,64 ms |

Tudo, com a CPU, a GTX 1660 e a exatidão: [docs/DESEMPENHO.md](docs/DESEMPENHO.md).

## Decisões

| # | Decisão | Por quê | Data |
|---|---|---|---|
| D32 | O motor vira **app de PC** com janela própria (mesma casca do comunidade-desktop/gerenciador-downloads) e é o **servidor** gRPC (mestre); o painel antigo e o "motor cliente" (D11) saem | pedido do dono: outros programas consomem o motor; o app gerencia modelos e mostra tudo | 2026-12-19 |
| D33 | **GPU nativa, sem Docker em nada**: CUDA pelo driver (`cudarc`, só `sys`), kernels próprios em `motor.cu` compilados com nvcc para um fatbin embutido; o cutile fica atrás de feature desligada | Q1 do dono; o cutile é só Linux; o driver basta, sem runtime CUDA na máquina de destino | 2026-12-19 |
| D34 | **Q8 é a precisão padrão** (blocos de 32 int8 + escala f16), original (bf16) como opção por modelo | pedido do dono; medido: mesmo token guloso em 202/202 posições (Gemma), KL 1,3e-3 bits; metade da memória; decode 111 → 148 tok/s | 2026-12-19 |
| D35 | gRPC por **named pipe e TCP 127.0.0.1**, mesmo padrão do `mb-server/transport.rs` do modbridge; **sem chave** | Q7; pipe é o caminho mais rápido e local por natureza | 2026-12-19 |
| D36 | **Contrato em português** (`motorllm.v1`), fachada C# do guia em inglês | Q6 | 2026-12-19 |
| D37 | **Fila por modelo** (uma geração por vez, prioridade por pedido) | Q4; o forward residente é um por placa; lote contínuo fica fora | 2026-12-19 |
| D38 | **KV por sessão com maior prefixo comum**; recorrentes (Qwen, LFM3) voltam ao instantâneo do fim do histórico | o turno novo processa só a mensagem nova; o template reescreve o turno do assistente nos recorrentes | 2026-12-19 |
| D39 | Visão do Gemma 4 implementada do zero, **validada contra o oficial**: bicúbico do Pillow reproduzido em ponto fixo (diferença 0), torre residente na placa | Q2; sem Python no motor; o redimensionamento muda a resposta se não for idêntico | 2026-12-19 |
| D40 | Quadros ao vivo no **formato oficial de vídeo do Gemma** (`mm:ss` + `<\|video\|>`), na mesma fala; geração automática **efêmera** | Q3; o contexto só cresce com quadros (até `max_quadros`), não com as respostas automáticas | 2026-12-19 |
| D41 | JSON por esquema com **llguidance**, separadores fixos e sem raciocínio | Q8; com espaço livre o modelo, amostrando, enchia a resposta de quebras de linha | 2026-12-19 |
| D42 | Ferramentas: intérprete do formato **nativo** de cada modelo (Gemma `call:NOME{…}`, Qwen XML, JSON Hermes) | o template de cada modelo define o formato; nada chumbado | 2026-12-19 |
| D43 | "Manter a placa acordada" **desligado por padrão** | medido no nativo: sem diferença (a placa fica em P2 com o modelo residente) | 2026-12-19 |
| D44 | O guia do modbridge fica em `docs/INTEGRACAO_MODBRIDGE.md`; o repositório do modbridge não é tocado | Q5 | 2026-12-19 |
| D45 | `ModBridge.Llm` **sem dependência do modbridge**. A cola (`ctx.Llm()`, `Frame.ToLlmImage()`) vai no `ModBridge.Scripting`, que referencia a biblioteca; o `ScriptCompiler` ganha o using e a referência | a biblioteca é testada sozinha contra o motor; os scripts a enxergam pelo TPA (como o Sdk), e a referência por `AdditionalReferences` falharia em tempo de execução | 2026-12-19 |
| D46 | Na biblioteca, sessão por **nome** e ferramentas montadas **a cada chamada** | não segurar nada do script: o `AssemblyLoadContext` da versão antiga tem que ser coletado (validado) | 2026-12-19 |
| D47 | Decode guloso (sem esquema, sem telemetria) com o **argmax na placa**: desce o id, não os logits | 1 MB a menos por token: 146–148 → 166–174 tok/s, mesmos tokens | 2026-12-19 |
| D48 | **Memória travada**: mínimo duro do working set no tamanho da memória do processo (teto de 60% da RAM), a cada mudança de residência | o decode lê o embedding por camada da RAM a cada token mesmo com o modelo na placa; página no disco = engasgo no meio da fala | 2026-12-19 |
| D49 | Ao vivo: os quadros antigos saem em **bloco de ⌈max/3⌉** | tirar o mais antigo reprocessa a janela (~600 ms com 8 quadros); em bloco, 60 s a 2 fps sem descarte (mediana 209 ms) | 2026-12-19 |
| D50 | **Runtime do C estático** (`+crt-static` em `.cargo/config.toml`) | o `.exe` dependia do `vcruntime140.dll` (Visual C++ Redistributable), que um Windows recém-instalado não traz; agora só depende de DLL do sistema e do driver da NVIDIA (opcional, carregado na hora) | 2026-12-19 |
| D51 | Modelos do Hugging Face: a busca confere cada um pelo `config.json` com **a mesma regra do carregamento** (`motor::arquiteturas::conferir`), antes de baixar | ninguém baixa 10 GB para descobrir no fim que não roda; uma regra só, então busca e carga não divergem. Os `config.json` reais de 16 modelos viram teste (`motor/tests/conferir.rs`) | 2026-12-19 |
| D52 | "Só os que rodam" = uma consulta por arquitetura suportada (`filter=<model_type>` + `safetensors`); a busca geral mostra o motivo de cada recusa | traz os ajustes finos da comunidade (unsloth, huihui-ai…) e não só os oficiais | 2026-12-19 |
| D53 | Depois do download, **teste automático**: carrega onde o modelo cabe agora (a placa, ou a CPU se ela estiver ocupada) e pergunta a capital do Brasil. **Um teste por vez**; o resultado fica no `origem.json` da pasta | pega carga quebrada e pesos lidos errado (o modelo gera, mas lixo). Um por vez porque, medido, o 9B e o E4B juntos na mesma placa deram carga de 163 s e 5 tok/s | 2026-12-19 |
| D54 | Token do Hugging Face em `dados\huggingface.token`, **criptografado com DPAPI** para o usuário do Windows; nunca no `config.json` nem de volta para a tela; só vai para o huggingface.co (o ureq não repassa `Authorization` em redirecionamento) | segredo fora da configuração; copiar a pasta não leva um token utilizável | 2026-12-19 |
| D55 | Download com `origem.json` (`completo: false` até terminar), versão fixada no commit conferido, retomada por `Range`, 6 tentativas e cancelamento | o 27B tem 55 GB; a conexão caiu no meio do 4B ("Peer disconnected"); a versão fixa garante que se baixa o que foi conferido | 2026-12-19 |
| D56 | Qwen3.5 maiores: mais cabeças de valor que de chave (`repeat_interleave`) e `lm_head` própria | 4B, 9B e 27B. Validado no 4B contra o oficial: pior camada 2,8e-6 | 2026-12-19 |
| D57 | A instância de cada sessão fica num mapa à parte (`instancia_das_sessoes`), lido **sem travar a sessão** | defeito achado ao testar o E4B pelo painel: com a sessão ocupada (abrindo, modelo carregando), o pedido caía na primeira instância da lista — o modelo padrão —, rodava com o KV do outro e saía vazio. Só aparecia com uma sessão de modelo que não é o padrão. Teste: `nucleo/tests/sessao_modelo.rs` (falha com a lógica antiga) | 2026-12-20 |
| D58 | **Família do Llama num arquivo só** (`arquiteturas/llama.rs`): `llama`, `granite`, `granitemoehybrid` (só a variante toda de atenção) e `mistral3`/`ministral3` (RoPE YaRN + escala do Llama 4) | o dono escolheu Llama + Granite e Ministral 3 (R1). Diferem em detalhes (multiplicadores, MLP fundida, escala do RoPE), não na estrutura. Cada uma validada contra o oficial camada a camada (`docs/PLANO_RECOMENDACOES.md`) | 2026-12-20 |
| D59 | O download e a carga usam **só os pesos do índice** (`model.safetensors.index.json`) | a Mistral publica os mesmos pesos também no formato próprio (`consolidated.safetensors`): eram 7,3 GB a mais de download e de leitura na carga | 2026-12-20 |
| D60 | Templates como no Python: `strftime_now` honra o formato pedido, e `none` não é iterável | o template do Ministral 3 recorta o ano de `strftime_now("%Y-%m-%d")`; o do Granite 4.2 faz `tools is iterable and tools | length` com `tools` = none. Os dois quebravam | 2026-12-20 |
| D61 | **Recomendações para rodar junto com o jogo** por faixa (~1 GB, ~2–5 GB, ~8 GB), com as medidas desta máquina nas tarefas de um NPC; a CPU é medida com **metade dos núcleos** (7), o cenário com o jogo aberto; recomenda a CPU só quando a decisão inteira sai em até 2 s. O modelo baixado pela recomendação já fica configurado para rodar onde ela diz | o dono pediu "medir e recomendar por modelo" (R3). Na CPU, a geração usa os núcleos que o jogo usaria | 2026-12-20 |
| D62 | Só o modelo padrão aparece como cartão "não baixado"; o resto vem das recomendações e da busca | com a lista de recomendados, os cartões fixos de modelos ausentes (LFM3, Gemma QAT) só poluíam a tela | 2026-12-20 |
| D63 | A área rolável do layout (`main`) é `relative` | sem ancestral posicionado, o input nativo escondido dos checkboxes e selects (`position: absolute`) se posicionava pela janela, escapava da rolagem interna e fazia a janela inteira rolar (achado pelo dono na tela Modelos). A validação confere todas as telas |
| D64 | **Ferramentas internas** que o próprio motor executa no meio da resposta: `calculadora`, `calendario` e `busca_web`. Opcionais: um modo geral (**desativado** — o padrão —, **sob demanda**, **ativado por padrão**) e liga/desliga por ferramenta. O pedido escolhe por `FerramentasInternas` (ausente = o padrão do modo; lista vazia = nenhuma; nome errado = erro). O uso sai no fluxo (`UsoFerramenta`) e no `Fim` (`usos`); a RPC `Ferramentas` lista o que há | o modelo prevê token a token e erra conta, data e fato atual (pedido do dono, 20/12/2026) | 2026-12-20 |
| D65 | Com internas ativas, o motor acrescenta ao system uma **regra de uso firme** ("você NÃO faz contas, datas nem fatos atuais com exatidão: chame a ferramenta ANTES de responder, mesmo quando pedem só o número") | medido no Gemma 4 E2B: com a regra branda, "1234 × 5678, responda só o número" saiu de cabeça (6914732, errado); com a firme, chamou a calculadora e acertou. Saudação e piada continuam sem ferramenta | 2026-12-20 |
| D66 | Calculadora própria (descida recursiva, sem `eval`; inteiro sai inteiro); calendário pelo relógio do Windows, com Páscoa calculada e os feriados nacionais (Consciência Negra desde 2024); busca na Wikipedia (API) e no DuckDuckGo (página de resultados) em paralelo, no máximo 5 trechos, com o aviso de conteúdo externo | sem `eval` não há como injetar código; com "7006652.0" o modelo copiava o ".0"; a busca não precisa de chave nem de conta, e o aviso protege contra página que tente dar ordens ao modelo | 2026-12-20 |
| D67 | **Sem SearXNG junto com o `.exe`** | seria um Python embutido (150–300 MB) sem suporte oficial a Windows, que só consulta os mesmos buscadores a partir do mesmo IP; o motor consulta direto, sem processo extra | 2026-12-20 |
| D68 | Chamada de ferramenta em todas as famílias: Gemma `call:`; Qwen e Granite `<tool_call>…</tool_call>`; Ministral `[TOOL_CALLS]nome[ARGS]{…}` (sem fechamento: a captura vai até o fim do turno); Llama 3 em JSON no texto (o motor segura o texto enquanto ele parece uma chamada). O template do Llama aceita uma chamada por mensagem: a sessão divide | os formatos saíram do `apply_chat_template` real de cada modelo (`nucleo/src/ferramentas.rs`, testes com as amostras) | 2026-12-20 |
| D69 | Até 4 rodadas de ferramenta interna por pedido; as chamadas de uma rodada rodam em paralelo | o modelo pode encadear (data → conta); a busca é rede e não deve atrasar a calculadora | 2026-12-20 |
| D70 | Templates renderizados **como no transformers**: `tojson` = `json.dumps` do Python (separadores ", " e ": ", acentos sem escapar, `ensure_ascii`/`indent`/`separators`/`sort_keys`), `trim_blocks` + `lstrip_blocks`, e a ordem original das chaves (`preserve_order` no `serde_json` e no `minijinja`) | a lista de ferramentas chegava ao Qwen, ao Llama, ao Granite e ao Ministral compactada e em ordem alfabética, diferente do treino, e o Granite 4.2 quebrava (`ensure_ascii`). Conferido com o `apply_chat_template` oficial: os 8 modelos saem idênticos caractere a caractere (`ferramentas/comparar_template.py`) | 2026-12-20 |
| D71 | **Exportar depurações** na tela Depuração: vários pedidos de uma vez, escolhendo as partes (as categorias do "mostrar", a conversa e as métricas) e o formato (Markdown para ler e colar; JSON completo). O motor grava em `dados\exportacoes`; também dá para copiar e abrir a pasta | pedido do dono, para trazer exemplos do que aconteceu. A tela monta o conteúdo (já tem os pedidos organizados) e o motor só grava: o download dentro da janela do app (WebView2) não é confiável | 2026-12-20 |
| D72 | **O modelo padrão continua o `google/gemma-4-E2B-it`** (R2 do `docs/PLANO_RECOMENDACOES.md`); o Nemotron 3.5 Bolt E2B fica como opção nos Recomendados | decisão do dono depois da medição lado a lado: mesma memória, velocidade parecida (Gemma 410 ms/132 tok/s × Bolt 485 ms/127 tok/s), os dois com 7/7 nas ferramentas internas; o Gemma tem licença Apache 2.0, o Bolt tem a licença aberta da NVIDIA | 2026-12-20 |
| D73 | **Tempo até a resposta completa** (`Metricas.total_ms`) ao lado do tempo até o 1º token. Vai da chegada do pedido ao fim da resposta: inclui a fila e, com ferramentas internas, todas as rodadas e a execução delas. Aparece na Conversa, na Depuração (cartão e exportação), no Desempenho (gráfico e coluna), no teste do modelo e no C# (`LlmMetrics.TimeToCompleteMs`) | pedido do dono. Os testes conferem que ele fica depois do 1º token, cobre fila + prefill + decode (+ ferramentas) e não passa do que o cliente esperou. Os Recomendados usam o total medido; nas medidas antigas, que não o têm, continuam estimando por 1º token + tokens ÷ velocidade | 2026-12-20 |
| D74 | `rodar.ps1 -Acao portable` e `-Acao validar` **não fecham um app aberto**: o portable recusa antes de compilar; a validação só reusa o app se ele estiver com a depuração remota dela, senão para com o aviso (`FECHAR_APP_ABERTO=1` libera fechar e reabrir). "Aberto" é o `.exe` travado, não o caminho do processo | o app do dono, aberto com outra permissão, não aparecia pelo caminho: o portable compilava à toa e falhava na cópia, e a validação tentava fechá-lo pela API para reabrir | 2026-12-20 |
| D75 | **Nível 2 "Escolher"** (contrato v2): o modelo lê a situação e devolve a probabilidade de cada opção numa leitura só, sem escrever. O prompt deixa o estável antes (ficha + papel + ações) e a situação por último, e já começa a resposta com `{"acao": "`. A probabilidade de cada opção sai de uma árvore de tokens (desempata onde duas opções começam igual) e a memória volta depois | pedido do dono, com o modbridge (`docs/PLANO_ESCOLHER.md`; propostas do modbridge em `docs\propostas\MOTOR-LLM-ESCOLHER.md`). Dá a mesma chance que a geração presa ao esquema daria a cada opção, sem o custo de escrever, e dá a distribuição inteira (confiança e 2ª opção) | 2026-12-20 |
| D76 | **Sessão derivada** por (sessão, tarefa), guardada na instância: só a ficha da sessão do principal, **sem o histórico** | não esbarra numa resposta do principal nem mexe na memória dele. E, sem o histórico, duas situações iguais dão o mesmo "resumo": é dele que o aprendizado depende | 2026-12-20 |
| D77 | **Camada aprendida por (modelo, tarefa)** sobre o resumo da última camada (projetado em 256 números e centrado): pesam os vizinhos parecidos pelo cosseno (peso que cai rápido); por opção, a recompensa média nas parecidas, com peso que cresce com a experiência; média ponderada com o palpite (centrado na favorita) pela confiança n/(n+3), comparando com a recompensa zero. O LLM nunca muda. Exploração AUTO ≥ 10%, TREINO entre todas as recebidas; o final traz o total | o desenho combinado com o modbridge, ajustado pela medição. No "aqui, água cura", o Gemma 4 E2B dava 0,014% à água: com um limiar de exploração ou somando um ajuste limitado, a escolha nunca virava; com a média ponderada, virou em 160 decisões. Vizinhos em vez de uma regressão: o menu mostra quantas parecidas pesaram, o Reprocessar só troca recompensas e ação nova ou que sumiu não mexe no resto | 2026-12-20 |
| D78 | **Fura-fila de verdade:** os Escolher vão numa fila urgente da instância, atendida antes da fila comum e **entre um token e outro** de uma geração longa (cada sessão tem a sua memória e o seu grafo na placa) | o principal não pode segurar uma tática de 150 ms atrás de uma fala de segundos. Prazo vencido na fila = `atrasada`, sem calcular | 2026-12-20 |
| D79 | Menu **Aprendizado** no app (tarefas, curva, últimas decisões com o retorno do cliente, zerar, exportar, importar) e modo **Escolher** na Conversa para testar e treinar na mão. Guardado em `dados\aprendizado\<modelo>\<tarefa>` | o dono precisa ver se está melhorando e o porquê de cada escolha | 2026-12-20 |
| D80 | Desempenho: o título de cada gráfico mostra o **p95 dos últimos 128 pedidos** e o extremo do lado ruim (máximo nos tempos; no decode, o lado lento: "95% em pelo menos X" e o mínimo). As barras continuam os últimos 40 | pedido do dono: o máximo sozinho exagera um pico isolado. 128 pedidos dão um p95 estável sem pesar a tela | 2026-12-20 |
| D81 | Tela **Comparar modelos** (item novo do menu). 7 tipos de cenário (conversa de NPC, imagem + pergunta, JSON por esquema, Escolher, ferramentas, tradução, raciocínio), 50 ou mais de cada, **embutidos no executável** (extras em `dados\comparacao\cenarios`). Base: Gemma 4 E4B. Conferência **verificável**, sem modelo juiz. Resultado em `dados\comparacoes\<id>\resultado.json`, com a máquina, cada resposta, cada conferência e os tempos | pedido do dono: comparar no que o projeto usa e rodar a mesma bateria na máquina final (`docs/PLANO_COMPARAR.md`). Um juiz-modelo puxa para o próprio estilo; a conferência se reproduz em qualquer máquina. Imagens sintéticas com resposta conhecida, sem dado real | 2026-12-20 |
| D82 | Os `dspark` (rasyosef/gemma-4-E4B/E2B-it-dspark) **não entram na comparação**: são rascunhos de decodificação especulativa (a resposta sai igual à do Gemma; muda só a velocidade, média 2,57× no vLLM). Se a fala precisar acelerar, o caminho é o assistente oficial do Google (`google/gemma-4-E4B-it-assistant`, Apache 2.0, média 2,60×, melhor em tradução e chamada de ferramenta) — projeto à parte | conferido nos cartões e nos configs dos dois; o Escolher não escreve texto e não se beneficia | 2026-12-20 |
| D83 | O resultado do **Gemma 4 E4B** medido aqui vai **embutido como referência padrão** da comparação: na máquina final, a base entra com essas respostas sem rodar (opção na tela, ligada por padrão). Cenário que mudou depois da medição, ou rodada com raciocínio, faz a base rodar ao vivo | pedido do dono. O acerto vale em qualquer máquina; os tempos da base são os da máquina da medição — a tela avisa | 2026-12-20 |
| D84 | Modelos brasileiros e a arquitetura **Qwen3**: o Qwen3 denso entra na família do Llama (RMSNorm por cabeça no Q e no K, RoPE linear, janela por camada, bias opcional para o Manacá). Validados contra o oficial: Tucano 3 4B/1,5B, S5-nano e Manacá. O Manacá traz template embutido no motor (o repositório não tem) e licença **não comercial** | pedido do dono, para a comparação (`docs/modelos/familia-llama.md`) | 2026-12-20 |
| D85 | **Formato MLX** ("affine" de 2, 4 e 8 bits) desempacotado na carga para o caminho normal (Q8 ou original): o LFM3-VL-2B-MLX-8bit e o Bonsai 2 Ternary 4B (desfazendo a rotação de Hadamard nos pesos). O LFM3-VL roda só o texto: a torre de visão própria da Liquid fica para depois | pedido do dono. No Windows com placa NVIDIA, o MLX é só a embalagem; a vantagem de tamanho do ternário exigiria cálculo nativo de 2 bits (outro projeto) (`docs/modelos/MLX.md`) | 2026-12-20 |
| D86 | Na carga em **Q8**, embeddings e lineares bf16 são quantizados **direto dos bytes do mmap** (`Pesos::com_bf16_mapeado` + `q8_do_mapeado`), sem copiar o tensor bf16 inteiro antes | o Gemma 4 E2B travava em 75% ("montando o modelo") num PC com 8 GB livres: a tabela PLE (2,35 bi de valores) virava 4,7 GB de cópia + 2,5 GB de Q8, e o processo abortava sem memória. Medido no mesmo pedido: pico de 8,99 GB → **5,27 GB**, mesma resposta | 2026-12-20 |
| D87 | Antes de abrir a placa, `Gpu::novo` confere a versão do driver (`cuDriverGetVersion` ≥ CUDA 13.0, driver NVIDIA **580+**). Driver mais velho: erro claro ("atualize o driver para 580 ou mais nova") e o modelo fica na CPU | o `motor.fatbin` sai do nvcc 13.5. Numa RTX 2070 com driver 572.97 (CUDA 12.8), o driver não recusava o fatbin: quebrava por dentro (0xc0000005 no `nvcuda64.dll`, relatório do Windows) e derrubava o app em 90%, sem registro. Mensagem conferida simulando o mínimo acima do driver local | 2026-12-20 |
| D88 | **Modelos online** num módulo do núcleo (`nucleo/src/online/`) com **duas famílias** de adaptador: Anthropic Messages nativa e compatível com OpenAI (OpenAI, xAI, NVIDIA, Google, DeepSeek, MiniMax, Z.ai, OpenRouter); HTTP pelo mesmo `ureq` com rustls; nome `provedor:modelo`; instância com dispositivo `online` (sem pesos; carregar = validar chave e modelo) | uma tabela por provedor (`provedores.rs`) cobre o que cada API aceita; o resto do motor (sessões, fila, ferramentas internas, registro) é o mesmo dos locais | 2026-12-21 |
| D89 | **Consentimento online como regra do núcleo**, não da tela: único e global, com data e versão do texto, em `dados\online.json` (fora do `config.json`, que a tela grava inteiro); conferido na criação da instância, na sessão, a cada pedido e durante o fluxo; gRPC `FAILED_PRECONDITION` + metadado `motivo: consentimento_online`; revogar corta na hora e o padrão online cai para a `reserva_local` | o pedido do dono: nada sai do computador sem o aceite; o Studio do modbridge mostra o mesmo texto e registra o aceite no motor (fonte única) | 2026-12-21 |
| D90 | Falha de provedor **nunca** vira `UNAVAILABLE`/`INTERNAL` (o cliente C# lê esses como "o motor caiu"): `PERMISSION_DENIED`, `RESOURCE_EXHAUSTED`, `DEADLINE_EXCEEDED`, `ABORTED`, com `Erro.motivo` | o jogo precisa distinguir "motor fechado" de "a chave expirou" | 2026-12-21 |
| D91 | A resposta do assistente online fica guardada **como o provedor mandou** (`Mensagem.bruto`) e volta igual no turno seguinte | a Anthropic exige os blocos de raciocínio com a assinatura; DeepSeek, MiniMax e Z.ai pedem o `reasoning_content` de volta no ciclo de ferramentas | 2026-12-21 |
| D92 | **O que o provedor não informa fica sem valor** (`MedidasOnline`, campos opcionais), nunca zero nem estimativa sem rótulo; medida de cada pedido, local ou online, em `dados\desempenho` | zero no lugar de desconhecido vira conclusão errada na comparação | 2026-12-21 |
| D93 | **Conteúdo dos pedidos online só em `dados\online\chamadas`**, com retenção, desligável e apagável; fora do JSONL do registro e do gRPC. Chaves tiradas num lugar só (`segredos.rs`), inclusive quando o provedor as devolve | o registro não tem prazo, e qualquer programa local lê o gRPC | 2026-12-21 |
| D94 | A matriz do Aprendizado mostra o **valor aprendido** (a conta da decisão, refeita na hora), não pesos; ajustes manuais ficam **à parte** das experiências e, sem eles, a decisão é idêntica bit a bit | o motor não tem pesos treinados; tirar o ajuste precisa devolver o aprendido | 2026-12-21 |
| D95 | **3D**: Tripo, Meshy e fal por API; TripoSR local num processo Python à parte, sem `rembg` nem `torchmcubes`. Hunyuan3D fora pela restrição de território (`docs/3D.md`) | licença permissiva e viável no Windows; o executor local ainda não foi verificado com o modelo real | 2026-12-21 |
| D96 | Testes que dependem de modelo baixado usam `libtest-mimic` (`harness = false`): sem o modelo, aparecem como *ignored* com o motivo | o `libtest` não pula em tempo de execução: ou falhavam, ou passavam em silêncio | 2026-12-21 |
| D97 | **3D local sem Python** (substitui a parte local da D95): **TRELLIS.2** pelo trellis.cpp num processo filho preso a um *job*, com os DLLs da versão oficial e um `trellis-cli` próprio (commit fixo, sem CGAL), e **TripoSR** portado para o motor. Níveis baixo, médio e alto pelo pico medido (`docs/3D.md`) | reescrever o TRELLIS.2 não compensa; o TripoSR só usa contas que o motor já fazia, e lendo os pesos por camada cabe em 0,5 GB | 2026-12-22 |
| D98 | **Imagens**: stable-diffusion.cpp oficial (Vulkan, versão e SHA-256 fixos), baixado com o primeiro modelo; um `sd-cli` **por tarefa**, preso a um *job*, em vez do `sd-server`. O limite da placa é a memória que sobra na hora (`docs/IMAGENS.md`) | cancelar é encerrar o processo, a memória volta inteira ao fim e não há porta aberta; o custo é recarregar o modelo a cada pedido | 2026-12-22 |
| D99 | Modelo de imagem com licença restrita pede **aceite uma vez, antes de baixar**; o pedido que junta conteúdo sexual e menor de idade é recusado antes de gerar | Qwen 2.1, Pony, MiniMax e LTX têm limites que a pessoa precisa conhecer | 2026-12-22 |
| D100 | **Baixar pelo contrato** (protocolo 8): `baixaveis.rs` junta os baixadores de cada função numa lista só, com licença, uso comercial e aceite, conferido no motor pela versão do texto e guardado em `dados\aceites.json` (`docs/BAIXAR-E-RESERVAR.md`) | outros programas passam a baixar modelos, e a regra da licença não pode depender da tela de cada um; os pesos de texto também passam a ser conferidos pelo SHA-256 | 2026-12-23 |
| D101 | **Reserva de memória** pela vida do fluxo (`reserva.rs`, `nivel.rs`). O que o dono já ocupou é descontado, comparando o uso dos outros programas com o de quando a reserva chegou | sem o desconto, a memória do jogo contaria duas vezes; a parte do motor vem dos contadores de placa do Windows, porque o NVML não informa uso por processo com o driver comum | 2026-12-23 |
| D102 | **Sons**: ACE-Step 1.5 (MIT) e MOSS-SoundEffect v2 (Apache-2.0) no audio.cpp que a voz já usa, um processo por tarefa; a emenda é feita no motor (`docs/SONS.md`) | nenhum programa novo, nenhum Python, e as duas licenças deixam vender o que se gera; o Woosh proíbe uso comercial | 2026-12-23 |

<details>
<summary>Decisões da fase de estudo (D1–D31, 03/11/2026)</summary>

| # | Decisão | Situação |
|---|---|---|
| D1 | LFM3-1.7B como 1º modelo | mantida (cobertura de arquitetura) |
| D2 | Tudo em container | **substituída por D33** (nativo) |
| D3–D6 | referência em CPU f32 antes da GPU; validação contra o `transformers`; `referencias-modelos/<modelo>/`; transformers 5.22.1 | mantidas |
| D7 | Qwen3.5 e Gemma 4, só texto | ampliada por D39 (imagem no Gemma) |
| D8–D9 | Gemma QAT: desquantiza na hora; validado sem SRQ + teste unitário | mantidas |
| D10 | template de chat do `chat_template.jinja` (minijinja) | mantida |
| D11 | motor é cliente gRPC do painel | **substituída por D32** |
| D12 | página do painel em HTML/JS puro | **substituída**: painel React + @evmach/ui embutido no app |
| D13 | precisão medida por simulação (bf16/fp16/int8) | mantida (aba Precisão da Depuração) |
| D14 | só 127.0.0.1, sem autenticação | mantida (D35) |
| D15–D23 | GPU linear a linear: pesos residentes, gemv próprio, fusão de lineares, cache de pesos, bf16, cabeça amarrada em `Arc`, referência do Gemma normal | mantidas (Qwen/LFM3 na GPU) |
| D24 | modelo padrão = `google/gemma-4-E2B-it` | mantida (reconfirmada em D72, contra o Bolt E2B) |
| D25–D31 | Gemma residente na placa com grafo CUDA; gemv escolhido na bancada; cache de kernels do cutile; trava do clock da memória | portadas para o CUDA nativo (D33); a trava continua opcional (D43) |

</details>

## Evidência

**Validação de ponta a ponta com o app rodando** (`.\rodar.ps1 -Acao validar`): **34/34**. Prints e
`resultado.json` estão em `.docs/validacoes/motor-llm-app-2026-12-20/`.

| Grupo | O que passou |
|---|---|
| Janela | app aberto (WebView2 com depuração remota só dele) |
| Modelo | padrão pré-carregado na VRAM (Q8) |
| Acesso | pipe + TCP no ar; a API recusa outra origem (403) |
| Telas | as 6 telas; depuração com abas; **exportar depuração**: 2 pedidos em Markdown gravados em `dados\exportacoes` (print `16-exportar-depuracao.png`, amostra `16-exportacao.md`) |
| Pelo painel | conversa em 2 turnos (KV reaproveitado); imagem anexada (descreve a casa); ferramenta (chamada → resultado → resposta); JSON por esquema |
| Autoteste | gRPC pelo pipe e pelo TCP |
| Escolher e Aprendizado | tela Aprendizado vazia (explica e aponta o modo Escolher; print `17-aprendizado.png`); Escolher pela API (3 opções, soma 1, cálculo ~100 ms no E2B); Resultado final +1 → "aprendida" no menu, com as partes (prints `18-*.png`); o modo Escolher da Conversa com "deu certo" (prints `19-*.png`); a tarefa da validação é zerada no fim (o aprendizado do dono fica intacto) |
| Ferramentas internas | `GET /api/ferramentas` lista as 3 e o modo; o cartão em Configurações (print `15-ferramentas-internas.png`); a nota da bateria em cada recomendado (print `02b-recomendados-ferramentas.png`). O ciclo com o modelo fica em `nucleo/tests/internas_modelo.rs` e na bateria (`docs/DESEMPENHO.md`) |
| Layout | rolando até o fim de cada tela, só a área interna rola (D63) |
| Hugging Face (precisa de internet) | busca "só os que rodam" (`qwen3.5`: 17 resultados, todos com onde cabem); busca geral com o motivo (Gemma 4 26B-A4B: MoE); o cartão do token em Configurações |
| Cliente externo pelo pipe (`nucleo/examples/cliente_externo.rs`, outro processo) | saúde; texto em streaming (1º pedaço em 63 ms, 125 tok/s); imagem PNG; JSON por esquema; ferramenta; sessão ao vivo com quadros BGRA |

**Cliente C# do modbridge (E9)**: `clientes/csharp/ModBridge.Llm.Teste` passou **18/18** contra o app (as 4 das ferramentas internas com o modo "por padrão"; a configuração do dono voltou ao original depois):

| Grupo | O que passou |
|---|---|
| Disponibilidade | motor fora do ar em 14 ms |
| Texto | streaming; sessão com reaproveitamento (2º turno em 49 ms) |
| Estruturado | JSON tipado de `record` com `enum`; ferramentas tipadas |
| Mídia | imagem; quadro BGRA cru; ao vivo, com janela e com pergunta automática |
| Ferramentas internas | modo e lista; calculadora por pedido ("7006652", com o uso no streaming e na resposta); calendário como padrão da sessão ("domingo"); lista vazia no pedido = nenhuma |
| Robustez | cancelar no meio; duas sessões juntas; app fechado e reaberto com a sessão voltando sozinha |

Contra o código do modbridge **de 19/12/2026**, numa cópia temporária (`validar-integracao.ps1`):
- compila com 0 erros e 0 avisos;
- o exemplo, compilado pelo `ScriptCompiler`, chama o motor;
- o contexto do script é descarregado.

⚠️ **Desde 20/12/2026 o script não passa mais** (CS0234 no `ModBridge.Scripting`). O modbridge do dono já
tem a própria cópia, ampliada, do `ModBridge.Llm`, e os projetos novos `ModBridge.Ai` e `ModBridge.Memory`,
que o `ModBridge.Scripting` referencia. O script copia só o Sdk e o Scripting e injeta o nosso
`ModBridge.Llm`, então essa estratégia ficou velha. O cliente em si continua verde: 18/18 acima. O guia
(`docs/INTEGRACAO_MODBRIDGE.md`) avisa para portar à mão e não sobrescrever. Falta o dono decidir qual cópia
é a fonte de verdade antes de refazer o script.

**Modelos do Hugging Face, pelo app** (mesmo caminho do botão Baixar):
- Qwen3.5-9B (19,3 GB) e Gemma 4 E4B (16 GB) baixados pela tela; o download foi cancelado no meio e continuou do
  parcial, inclusive depois de fechar e reabrir o app (o 27B voltou de 8,5 GB);
- o teste automático de cada um respondeu "Brasília" (prints `12-modelo-testado-qwen9b.png`,
  `12b-modelo-testado-e4b.png`); sozinho na placa, o 9B carrega em 29 s e gera a 17 tok/s, e o E4B gera a 87 tok/s;
- o E4B com imagem, pelo painel, responde como o oficial (depois da correção D57).

Prints principais:
- `05-conversa-dois-turnos.png`;
- `05b-conversa-imagem.png`;
- `05c-ferramenta-chamada.png` e `05d-ferramenta-resposta.png`;
- `05e-json-por-esquema.png`;
- `09-desempenho.png`.

**Testes automatizados** (`.\rodar.ps1 -Acao testes`: `cargo test`, clippy `-D warnings`, build e lint do
painel):

| Arquivo | O que testa |
|---|---|
| `motor/tests/referencia.rs` | motor × oficial, camada a camada (Gemma 2,2e-6 · Qwen 1,4e-6) |
| `motor/tests/cuda.rs`, `cuda_modelo.rs` | cada kernel × CPU; o modelo na GPU × CPU, passo a passo; argmax na placa × CPU |
| `motor/tests/visao.rs` | pré-processamento, torre e logits com a imagem × oficial; geração gulosa idêntica |
| `nucleo/tests/contrato.rs` | o contrato gRPC de ponta a ponta (12 cenários; Qwen na CPU ou Gemma na GPU) |
| `nucleo/tests/imagem.rs` | PNG, BGRA cru = PNG (mesma identidade), KV com imagem, texto desenhado ("PADARIA 42"), quadro 1280×720 (3,7 MB), erros de mídia |
| `nucleo/tests/ao_vivo.rs` | janela de quadros, instante `mm:ss`, geração automática efêmera, descarte com a sessão ocupada; com `--ignored`, 60 s a 2 fps (memória estável, contexto parado, pergunta sobre o último quadro) |
| `nucleo/tests/reuso.rs` | 5 turnos pela sessão × do zero: mesmas respostas, 1º token 49 × 110 ms |
| `nucleo/tests/estruturado.rs` | 100/100 JSON válidos com temperatura 1; ciclo completo de ferramenta |
| testes de unidade do núcleo | os três formatos de chamada de ferramenta; o sorteio segue o softmax exato; nomes de repositório e de pasta; onde o modelo cabe; a peneira da busca; o token criptografado (DPAPI) |
| `motor/tests/conferir.rs` | a conferência pelo `config.json` com os arquivos reais de 29 modelos: 18 rodam (inclusive Llama, Granite, Ministral 3 e os Bolt), 11 não, cada um com o motivo certo (MoE, Mamba, quantizado, Ergo…) |
| testes de unidade do motor | templates como no Python: `strftime_now` com o formato pedido; `none` não é iterável |
| `nucleo/examples/medir_npc.rs` | não é teste: mede os modelos nas tarefas de NPC; o resultado vira as recomendações |
| testes de unidade das ferramentas internas | calculadora (precedência, potência, %, funções, erros), calendário (Páscoa, feriados, dia da semana, diferença), leitor do DuckDuckGo (trecho do HTML real), a regra dos modos e do pedido |
| testes de unidade de `nucleo/src/ferramentas.rs` | os formatos de chamada de cada família com amostras reais dos templates (Gemma, Qwen/Granite 4.2 XML, Granite 4.0 JSON, Ministral `[TOOL_CALLS]`, Llama JSON no texto), texto comum que nunca vira chamada, entrada malformada |
| testes de unidade do template | `tojson` igual ao `json.dumps` do Python |
| testes de unidade de `nucleo/src/aprendizado.rs` (12) | sem experiência = palpite; recompensas viram a escolha só na situação certa; exploração (desligada nunca, auto ≥ 10%, treino entre todas); parcial/final/ignorada/expirada; reprocessar; persistência; exportar/importar (outro modelo = recusa); zerar; 20 mil experiências em ~1 ms; arquivos truncados |
| testes de unidade de `nucleo/src/escolher.rs` | conferência do pedido, a situação por último no prompt, a árvore desempata onde precisa |
| `nucleo/tests/escolher_modelo.rs` (Gemma 4 E2B) | leitura (soma 1, ordem, opções que começam igual), prazo vencido = atrasada, coerência com a geração por esquema (8/8), Resultado desconhecido/parcial/ignorado, fura-fila (resposta longa interrompida sai idêntica; espera de 0–5 ms), "aqui, água cura" (vira só na situação certa, sobrevive a reabrir, exportar/importar, reprocessar desfaz, zerar), o contrato pelo Canal e as RPCs de gestão |
| `nucleo/examples/comparar_escolher.rs` + `ferramentas/comparar_escolher.py` | as probabilidades do Escolher × o transformers oficial: pesos originais batem na 4ª casa; Q8 até 3,4 pontos, mesma ordem |
| testes de unidade de `nucleo/src/comparacao.rs` (8) | as 15 conferências: números em formato brasileiro e inglês ("7.006.652", "1.126,83", "1,126.83", "-3", leituras ambíguas), idioma, palavra inteira, campos do JSON (com cerca de código e caminhos aninhados), escolha e ferramenta. Também: conferência desconhecida = erro, resumo e contra a base, os 387 cenários embutidos leem e as imagens existem, a referência embutida cobre todos os cenários |
| `nucleo/tests/comparacao_modelo.rs` | uma rodada curta real (2 por tipo, Gemma 4 E2B): termina, grava o `resultado.json` com a máquina, as conferências e os tempos; uma rodada de cada vez; o Escolher não suja o aprendizado; histórico e apagar. E a base pela referência embutida, sem o modelo no disco (0,1 s) |
| `nucleo/examples/comparar.rs` | não é teste: a comparação pela linha de comando (a rodada E4B × Bolt) |
| `ferramentas/conferir_cenarios.py` + `ferramentas/cenarios/gerar_*.py` | os cenários: formato, ids, ≥ 50 por tipo, esperados calculados, imagens; os geradores regeneram os mesmos bytes |
| `nucleo/examples/medir_escolher.rs` | não é teste: os tempos do Escolher × escrever a decisão (`docs/DESEMPENHO.md`) |
| `nucleo/tests/internas_modelo.rs` | o ciclo inteiro com o Gemma 4 E2B: conta e data certas usando as ferramentas, os usos no fluxo e no `Fim`, lista vazia = nenhuma, nome errado = erro, sob demanda com e sem o campo |
| `nucleo/tests/internas.rs` (`--ignored`, internet) | a busca de verdade: Wikipedia e DuckDuckGo |
| `nucleo/examples/medir_ferramentas.rs` | não é teste: a bateria de 7 perguntas por modelo (usa a ferramenta certa? acerta?) |
| `nucleo/examples/comparar_template.rs` + `ferramentas/comparar_template.py` | o prompt com ferramentas, chamada e resultado sai igual ao do transformers, caractere a caractere |
| `nucleo/tests/sessao_modelo.rs` | sessão de um modelo que não é o padrão, com o pedido chegando enquanto ela abre: roda no modelo da sessão |
| `nucleo/tests/huggingface.rs` (`--ignored`, precisa de internet) | a busca de verdade no Hugging Face: só os que rodam, a busca geral com os motivos, pelo nome e pelo endereço, "não cabe" |

Os testes de visão também valem para outro Gemma 4 e para o Q8:
- `MOTOR_MODELO=<pasta> cargo test -p motor --test visao` (com `MOTOR_PRECISAO=q8`, os pesos como o app usa);
- `MOTOR_MODELO_IMAGEM=gemma-4-E4B-it cargo test -p nucleo --test imagem` (com `MOTOR_DETALHE=depuracao`, o nível do painel).

## Próximas etapas

| Etapa | Entrega |
|---|---|
| — | forward residente na GPU para o Qwen e o LFM3 (convolução curta e regra delta na placa) |
| — | áudio do Gemma 4 (torre de áudio + `Pcm` no contrato) |
| — | linear a linear na placa sem a cópia dos pesos na RAM (hoje um modelo de 3 GB na placa ocupa 3 GB também na RAM) |
| — | família do Llama inteira na placa, como o Gemma: o prompt sai em frações de segundo (hoje leva de 1,4 a 5,9 s na decisão de NPC) |
| — | "Medir nesta máquina": rodar a medição de NPC no PC do jogador e recomendar com os números dele |

## Aprendizados

- O `modeling_*.py` oficial é a especificação; seguindo-o linha a linha, as arquiteturas bateram de
  primeira. Pegadinhas que só ele revela:
  - RoPE parcial de dois jeitos;
  - normas `(1 + w)` no Qwen;
  - atenção sem 1/√d no Gemma;
  - `<|im_end|>` só no `tokenizer_config.json`;
  - na visão, o PLE das posições de imagem usa o token de preenchimento.
- **Imagem precisa do redimensionamento idêntico.** O bicúbico do Pillow trabalha em ponto fixo de 22 bits,
  com arredondamento por canal; um bicúbico "parecido" muda os patches e a resposta.
- **Stream NON_BLOCKING + memset no stream legado = corrida.** Os kernels davam lixo até o `cuMemsetD8`
  passar a ser assíncrono no mesmo stream.
- **Liberar memória da placa depois do contexto = violação de acesso.** O contexto primário ficou
  contado (`Arc`), e cada buffer o segura.
- **Amostragem também é gargalo.** Ordenar 262 mil logits a cada token custava mais que o forward inteiro
  na placa.
- **O WSL2 mentia sobre a placa.** As travas de clock que davam +40% no container não mudam nada no
  nativo.
- **Modelo quantizado com SRQ é caótico.** A validação separa arquitetura (sem SRQ) de quantização
  (teste unitário).

## Para a plataforma

- O EvmachIA roda modelos via llama.cpp. Este protótipo mostra:
  - um motor próprio igual ao oficial, com GPU pelo driver, sem runtime CUDA instalado;
  - Q8 com perda medida;
  - gRPC local com sessões e KV reaproveitado;
  - visão sem Python.
- Candidatos a reaproveitar: o contrato `motorllm.v1` (sessão, ao vivo, JSON e ferramentas) e o padrão
  de transporte pipe + TCP.
- O Gemma QAT usa um formato (inteiros + SRQ) que não é GGUF.
- **Paleta categórica para gráficos com várias séries** (candidata ao `packages/ui`). Os tokens `--chart-1..5` do
  tema (três azuis escuros, um cinza e o ciano) reprovam na separação para daltonismo (ΔE 5,2). A tela Comparar
  declara uma paleta própria em `src/components/comparar/series.css`: a base no azul da marca (`--evmach-blue-600`),
  seguida de laranja, verde-água, amarelo, magenta e violeta, em ordem fixa. Ela passa no validador de paleta (CVD
  ≥ 11,8 entre vizinhas). Verde e vermelho ficam de fora por serem cores de status. Ao promover, vira token do tema.
