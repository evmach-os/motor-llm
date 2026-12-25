# Por que o Gemma 4 E2B é lento na GPU — investigação (03/11/2026)

> **Resolvido no mesmo dia: o forward passou a rodar inteiro na placa (item 2 de §O que resolveria), e o
> decode foi de 5,7 para 42–43 tok/s**, igual ao oficial. Veja §Depois da correção, no fim, e
> [GPU.md](GPU.md) §Forward residente. O resto deste documento é a investigação do caminho antigo (linear
> a linear), que continua disponível com `MOTOR_SEM_RESIDENTE=1`.

> Pergunta: na GPU o Gemma 4 E2B-it (bf16) decodifica a ~5,5 tok/s. O LFM3 chega a 20 e o Qwen a 26.
> Onde vai o tempo?
>
> Ferramenta: `motor/examples/perfil.rs` (abaixo, §Como reproduzir). Placa: RTX 3080 Ti (12 GB,
> ~912 GB/s teóricos), via Docker Desktop/WSL2.

## Resposta curta

São quatro causas, em ordem de peso.

1. **A placa não sai do modo de economia durante o decode.** Na maior parte do tempo ela fica em **P5**
   (memória a 810 MHz) ou **P3** (5.001 MHz). O máximo é 9.501 MHz. A carga do decode vem em rajadas:
   kernel curto, espera, transferência, conta na CPU, e de novo. A utilização média fica em 10–40%, e o
   driver entende isso como carga leve. A placa lenta deixa cada kernel mais lento, e o ciclo se
   realimenta. Isso explica também a variação entre execuções: 109 ms/token numa, 180 ms/token noutra. A
   diferença é o estado em que a placa estava, influenciado pelo que mais roda nela (outro programa de IA,
   Chrome, Edge, VS Code, Docker Desktop).
2. **Cada chamada à placa tem custo fixo (~0,3 ms), e o Gemma faz 212 por token.** O LFM3 faz 97. O
   número sobe por causa das 35 camadas e das duas lineares do PLE em cada uma. Subir a entrada, alocar
   a saída e baixar o resultado somam **~66 ms por token**, mais que a conta em muitas execuções.
3. **~50 ms por token ficam na CPU**: atenção, normas, RoPE, PLE, GELU, softcap. A ativação volta da
   placa a cada linear, então tudo o que não é linear roda na CPU.
4. **O kernel `gemv` está longe do teto de banda.** Mesmo isolado, em sequência densa, ele chega a
   **45–135 GB/s** de pesos lidos. A placa permite ~900 GB/s.

O gargalo **não** é o paralelismo do kernel (o split-K não mudou nada, D23) nem a transferência dos
pesos, que ficam residentes na placa (4,56 GB).

## Os números

### 1. Decode real: onde vai o tempo de um token

Vinte tokens medidos depois de doze de aquecimento. A tabela mostra cada forma de matriz no decode, uma
linha por grupo.

| entrada × saída | partes fundidas | chamadas/token | ms/chamada | ms/token | o que é |
|---|---|---|---|---|---|
| 1536 × 24576 | 2 | 20 | 1,51 | 30,2 | MLP gate+up (camadas de MLP largo) |
| 12288 × 1536 | 1 | 20 | 1,01 | 20,2 | MLP down (largo) |
| 1536 × 262144 | 1 | 1 | 14,1 | 14,1 | cabeça (vocabulário inteiro) |
| 1536 × 12288 | 2 | 15 | 0,87 | 13,0 | MLP gate+up (estreito) |
| 2048 × 1536 | 1 | 28 | 0,36 | 10,2 | o_proj |
| 1536 × 256 | 1 | 35 | 0,27 | 9,5 | PLE (descida) |
| 6144 × 1536 | 1 | 15 | 0,63 | 9,4 | MLP down (estreito) |
| 256 × 1536 | 1 | 35 | 0,23 | 8,0 | PLE (subida) |
| … | | | | | q/k/v, camadas globais |

**Por token: 179 ms no total, 131 ms nas 212 lineares e 49 ms fora delas.**

Numa execução anterior, com a placa mais "acordada", a medida foi **109 ms total, 69 ms nas lineares e
41 ms fora delas**. A mesma conta, no mesmo binário.

### 2. Cada chamada partida em etapas

No modo `motor::gpu::perfil(true)`, cada etapa sincroniza à parte. A soma fica um pouco acima do normal,
mas mostra a proporção.

| etapa | ms por chamada | ms por token (212 chamadas) |
|---|---|---|
| subir `x` (CPU → placa) | 0,06–0,14 | 18,6–20,8 |
| alocar `z` (saída) | ~0,10 | 22,5 |
| kernel | 0,10–1,3 (cabeça 13,7) | 41 (placa rápida) · **99–103** (placa em P5/P3) |
| baixar `z` (placa → CPU) | 0,09–0,15 (cabeça 0,43) | 19,4–22,8 |

As etapas de logística (subir, alocar, baixar) ficam estáveis em **~63–66 ms por token**. O kernel
varia 2,5× entre execuções, e essa é a assinatura do clock.

### 3. A mesma matriz, isolada × dentro do decode

| forma | kernel no decode | chamada isolada (50× em sequência) |
|---|---|---|
| 12288 × 1536 | 0,85 ms | **0,34 ms** (111 GB/s) |
| 1536 × 262144 (cabeça) | 13,75 ms | **5,95 ms** (135 GB/s) |
| 6144 × 1536 | 0,46 ms | **0,27 ms** (71 GB/s) |

Isolada, a matriz roda em sequência densa, o driver sobe o clock e o kernel fica 2–2,5× mais rápido. Os
pesos, a forma e o kernel são os mesmos. Só muda o estado da placa.

O piso de uma chamada minúscula (128 × 16, praticamente sem conta) é **0,19 ms**. Esse é o custo fixo de
ir e voltar da placa pelo WSL2.

### 4. Estados de energia da placa durante o perfil

O `nvidia-smi` foi amostrado a cada 250 ms durante uma execução completa: carga, aquecimento, decode e
formas isoladas.

| estado | amostras | SM (MHz) | memória (MHz) | utilização média |
|---|---|---|---|---|
| P8 (repouso) | 91 | ~218 | 405 | 10% (as outras aplicações) |
| **P5** | 48 | ~737 | **810** | 38% |
| **P3** | 15 | ~711 | **5.001** | 18% |
| P2 (desempenho) | 20 | 1.695 | 9.251 | 9% |

Só os trechos de carga densa chegam a P2: a carga dos pesos e as formas isoladas. O decode de verdade
vive em P5/P3. Em P5 a memória roda a **~9% do clock máximo**, e um `gemv` é limitado justamente pela
banda de memória.

Com a placa parada, ela fica em P8 com 3–17% de utilização, causados pelo desktop e por outro programa de IA
(que roda nas duas placas).

### 5. Varredura da largura de entrada (saída 24.576, bf16)

| entrada | ms | GB/s |
|---|---|---|
| 1024 | 1,10 | 46 |
| 1536 | 1,43 | 53 |
| 2048 | 2,25 | 45 |
| 3072 | 2,69 | 56 |

A entrada 1536 do Gemma não é anômala: o kernel rende parecido em todas as larguras.

## O que foi corrigido nesta investigação

- **Colisão no cache de pesos da placa.** Duas matrizes sintéticas de mesmo tamanho e mesmo conteúdo,
  mas formas trocadas (256×1536 e 1536×256), eram confundidas: `w partition shape mismatch`. A chave
  agora compara também a forma (`gpu.rs`, `residente`). No modelo real isso não acontecia, porque os
  pesos reais têm conteúdo diferente, mas a brecha existia.
- **GELU-tanh do MLP e softcap dos logits em paralelo** (rayon), cerca de 940 mil `tanh` por token. É a
  mesma função elemento a elemento, então o resultado é idêntico. Os 6 testes de GPU e o teste de
  referência contra o oficial passaram. **O ganho não foi mensurável**: o tempo fora das lineares ficou
  em 49–52 ms, dentro do ruído do clock. A mudança fica porque não custa nada, mas não é ela que resolve.

## O que resolveria, em ordem de custo

| # | Mudança | Ganho esperado | Custo |
|---|---|---|---|
| 1 | **Placa em desempenho máximo** durante o teste: Painel de Controle NVIDIA → "Modo de gerenciamento de energia: preferir desempenho máximo", ou travar o clock (`nvidia-smi -lgc` / `-lmc`, exige administrador e vale para a máquina toda) | o kernel cai para o patamar isolado (~2×). É o teste mais barato para confirmar a causa 1 | configuração do dono, reversível. **Não foi aplicado**: muda a máquina inteira, inclusive o `gpu-node.exe` |
| 2 | **Ativação residente na placa** durante o forward inteiro, com uma sincronização por token. Para isso, normas, RoPE, atenção, PLE e GELU também precisam de kernels cutile | elimina os ~65 ms de logística e os ~50 ms de CPU. A carga fica densa, então o próprio driver sobe o clock (ataca as causas 1, 2 e 3) | ✅ **feito** (§Depois da correção) |
| 3 | **Kernel `gemv` melhor**: blocos maiores e mais leituras em voo por bloco, ou a trilha de tiles com `TMA`/`load` assíncrono quando o cutile expuser | de 45–135 GB/s para algumas centenas | ✅ **feito**: bloco de 8, fatia de 512, split-K nas `down` → 200–410 GB/s |

Recomendação: faça o item 1 só como **experimento de confirmação** (liga, mede, desliga). O caminho real
é o item 2, e é ele que leva o Gemma ao patamar dos outros modelos.

## Como reproduzir

```powershell
# da pasta prototipos\motor-llm — usa o mesmo container de desenvolvimento do rodar.ps1
docker run --rm --gpus all -e CUDA_DEVICE_ORDER=PCI_BUS_ID -e CUDA_VISIBLE_DEVICES=0 `
  -e MOTOR_MODELO=/modelos/gemma-4-E2B-it -v evmach-proto-modelos:/modelos `
  -v "${PWD}:/work" -w /work -v evmach-proto-cargo-registry:/usr/local/cargo/registry `
  -v evmach-proto-motor-llm-target:/target -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS=4 `
  evmach-proto-motor-llm-dev bash -lc "cargo run --release -q -p motor --example perfil"

# em outro terminal, durante a execução: o estado da placa
nvidia-smi -i 0 --query-gpu=pstate,clocks.sm,clocks.mem,utilization.gpu --format=csv -lms 250
```

O exemplo imprime as seções 1, 2, 3 e 5 acima. Rode duas vezes: a diferença entre as execuções é parte
do diagnóstico.

## Depois da correção

Um token inteiro na fila da placa, gravado num grafo CUDA (`motor/src/residente.rs`). Medido com o mesmo
`examples/perfil.rs` (seção 0) e com o `gerar`, prompt de 28 tokens, 400 gerados, 3 rodadas:

| | Antes (linear a linear) | Depois (residente + grafo) |
|---|---|---|
| decode | 5,7 tok/s (109–180 ms/token) | **42–43 tok/s** (23,4 ms/token) |
| variação entre rodadas | 109 × 180 ms/token | 41,8–42,7 tok/s |
| prompt | 22,3 tok/s | **52,6 tok/s** |
| chamadas à placa por token | 212, cada uma com subir/alocar/sincronizar/baixar | 1 grafo + a cabeça; 1 espera |
| CPU por token | ~50 ms de contas + ~65 ms de logística | 0,9 ms (enfileirar) |
| estado da placa no decode | P5/P3, 10–40% de uso | P3, ~70% de uso |

Cada causa e o que a resolveu:

1. **Placa em economia:** a carga ficou densa, e o uso foi de 10–40% para ~70%. Ela ainda para em P3
   (memória a 5.001 MHz), não em P2. Esse é o teto que sobra, e é decisão do driver (item 1 da tabela
   acima, que fica com o dono).
2. **212 chamadas × 0,3 ms:** os buffers são alocados uma vez, nada sobe nem desce no meio do token, e um
   grafo substitui ~600 lançamentos de kernel (11,8 → 0,9 ms de CPU por token).
3. **CPU entre as lineares:** normas, RoPE, atenção, GELU e PLE viraram kernels.
4. **gemv longe do teto:** variantes medidas na bancada (`examples/gemv_bancada.rs`): 2–3,9× de banda.

Validação: igual ao oficial (pior camada 1,8e-6), GPU × CPU passo a passo em 266 posições (≤ 5,5e-6, com
o KV cache crescendo e o grafo sendo regravado no meio), painel 21/21.

### O clock da memória (medido depois, a pedido do dono)

| Configuração da placa | Estado no decode | Decode | Prompt |
|---|---|---|---|
| padrão | P3, memória 5.001 MHz | 41,8–42,7 tok/s | 52,6 tok/s |
| Painel de Controle NVIDIA → "preferir desempenho máximo" | P3, memória 5.001 MHz (sem efeito) | 39,1–40,4 tok/s | 41,6–52,7 tok/s |
| `nvidia-smi -i 0 -lmc 9251` (administrador) | **P2, memória 9.251 MHz** | **59,4–60,0 tok/s** | 56–64 tok/s |

A trava confirma que o teto que sobrava era a banda de memória da placa: 1,4× a mais só com o clock.
Desfaz com `nvidia-smi -i 0 -rmc`. Vale para a máquina toda e aumenta o consumo da placa em repouso.
