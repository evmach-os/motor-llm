# motor-llm

**A IA local do computador, num programa só.** O motor-llm roda modelos de linguagem, voz, transcrição de fala e geração de
imagens, modelos 3D, música e efeitos sonoros no seu PC, e os oferece a outros programas por gRPC. É um app para Windows (`EvMachMotorLLM.exe`), com um motor de
inferência próprio, escrito em Rust.

**O objetivo principal é ser a IA do [ModBridge](https://github.com/evmach-games/modbridge)**, que controla jogos por mod: é ele quem faz os personagens
pensarem, ouvirem e falarem em tempo real, sem mandar nada para fora do computador. Mas o motor não depende do ModBridge, e
qualquer programa pode usá-lo pelo mesmo contrato.

> **Situação: protótipo utilizável.** O contrato pode crescer, e só Windows é suportado.

*In English: a local AI engine for Windows, written in Rust. It serves language models, text-to-speech, speech-to-text, image, 3D, music
and sound-effect generation to other programs over gRPC. Its main consumer is [ModBridge](https://github.com/evmach-games/modbridge). The interface and docs are in
Brazilian Portuguese.*

## O que faz

| Função | Neste computador | Online (opcional) |
| --- | --- | --- |
| Texto, com leitura de imagem | Gemma 4, Qwen3.5, Qwen3 com especialistas (`qwen3_moe`, só texto), LFM3, Llama, Granite, Ministral 3 | Claude, GPT, Gemini, Grok, DeepSeek e outros |
| Texto para voz | VoxCPM2, com a voz que você gravar ou importar | ElevenLabs, Google, Azure |
| Fala para texto | Whisper | — |
| Gerar imagens | Z-Image, Qwen-Image, Pony V6 XL, MiniMax-H3-Image e LTX-2.3, de texto ou de imagens + texto | — |
| Modelos 3D | TripoSR e TRELLIS.2, de uma ou mais fotos | provedores com a sua chave |
| Música e efeitos sonoros | ACE-Step 1.5 e MOSS-SoundEffect v2, com trechos que emendam para repetir | — |

Também tem respostas em JSON por esquema, ferramentas, quadros ao vivo, um nível "Escolher" que aprende com as recompensas do
jogo, comparação de modelos e medição de desempenho.

**Privacidade:** por padrão, nada sai do computador. Os modelos online só funcionam depois de um aceite, que pode ser revogado, e
com a sua própria chave.

## Quem usa e como

```
 jogo ──► ModBridge (scripts, companheira, Studio) ──┐
                                                     ├── gRPC: \\.\pipe\motor-llm ou 127.0.0.1:47950 ──► motor-llm
 qualquer outro programa ────────────────────────────┘
```

- **ModBridge:** o maior consumidor. Usa o texto e a visão nos cérebros dos personagens, a transcrição para ouvir quem joga, a voz
  da companheira e o 3D no Studio. O motor é opcional para ele. Guia: [docs/INTEGRACAO_MODBRIDGE.md](docs/INTEGRACAO_MODBRIDGE.md).
- **Outros programas:** o contrato é [protocolo/proto/motorllm.proto](protocolo/proto/motorllm.proto). Há um cliente C# em
  [clientes/csharp](clientes/csharp) e um exemplo em Rust em
  [nucleo/examples/cliente_externo.rs](nucleo/examples/cliente_externo.rs).

## Usar

1. Baixe o `.zip` da [última versão](https://github.com/evmach-os/motor-llm/releases/latest), extraia e abra o `EvMachMotorLLM.exe`. Não
   precisa instalar. Para compilar o seu, veja abaixo.
2. Em **Modelos**, abra "Modelos recomendados" e baixe um. O padrão é o Gemma 4 E2B, com cerca de 10 GB.
3. Em **Configurações › Modelos padrão**, escolha o principal e a reserva de cada função.

Tudo fica na pasta `dados`, ao lado do programa. Com o ModBridge na mesma pasta, os dois dividem a mesma `dados`.

**Requisitos:** Windows 10 ou 11 de 64 bits e processador com AVX2. Uma placa NVIDIA com driver 580 ou mais novo é opcional para
texto e necessária para gerar imagens, sons e para os modelos 3D TRELLIS.2.

## Compilar

Rust estável (MSVC), Visual Studio Build Tools com C++ e CMake, e Node.js 22 ou mais novo.

```powershell
.\rodar.ps1 -Acao portable   # telas + app → portable\EvMachMotorLLM.exe
.\rodar.ps1 -Acao testes     # testes, clippy e lint
```

## Documentação

| Documento | Conteúdo |
| --- | --- |
| [docs/VERSOES.md](docs/VERSOES.md) | Como sai uma versão nova |
| [PROTOTIPO.md](PROTOTIPO.md) | Guia completo: escopo, modelos suportados, decisões e medidas |
| [BLOQUEIO-DE-CONTEUDO.txt](BLOQUEIO-DE-CONTEUDO.txt) | O que a plataforma bloqueia e como saber se a recusa foi dela ou do modelo |
| [docs/VSCODE.md](docs/VSCODE.md) | O chat e o agente do VS Code com os modelos daqui |
| [docs/VOZ.md](docs/VOZ.md) · [docs/FALA.md](docs/FALA.md) | Voz, importação de gravações e transcrição |
| [docs/MODELOS.md](docs/MODELOS.md) | A tela Modelos: testar, pré-carregar e onde fica |
| [docs/IMAGENS.md](docs/IMAGENS.md) | Geração de imagens: modelos, licenças, memória e uso |
| [docs/3D.md](docs/3D.md) | Geração de modelos 3D |
| [docs/SONS.md](docs/SONS.md) | Música e efeitos sonoros |
| [docs/VIDEO.md](docs/VIDEO.md) | Gerar vídeo, mudar um vídeo e trocar a pessoa |
| [docs/ANIMACAO.md](docs/ANIMACAO.md) | Vídeo de uma pessoa para animação no Blender |
| [docs/CABELO.md](docs/CABELO.md) | Cabelo em tiras, com ossos, para jogo |
| [docs/BAIXAR-E-RESERVAR.md](docs/BAIXAR-E-RESERVAR.md) | Baixar modelos e reservar memória para um jogo, pelo contrato |
| [docs/ONLINE.md](docs/ONLINE.md) | Modelos online, aceite, chaves e custo |
| [docs/GPU.md](docs/GPU.md) · [docs/DESEMPENHO.md](docs/DESEMPENHO.md) | Placa de vídeo e medidas |
| [docs/INTEGRACAO_MODBRIDGE.md](docs/INTEGRACAO_MODBRIDGE.md) | Usar o motor nos scripts do ModBridge |

| Pasta | O que tem |
| --- | --- |
| `motor/` | inferência: arquiteturas, CPU e kernels CUDA |
| `nucleo/` | serviços: sessões, modelos, voz, imagens, 3D, sons, online, painel e gRPC |
| `fala/` | transcrição (whisper.cpp) |
| `app/` · `src/` · `pacotes/` | janela, telas e componentes visuais |
| `protocolo/` · `clientes/` | contrato gRPC e cliente C# |

## Contribuir e licença

Veja [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) e [SECURITY.md](SECURITY.md).

Licença dupla: **[AGPL-3.0](LICENSE)** ou licença comercial da Evmach Tecnologia Ltda. Os detalhes, com as permissões para programas que só usam o
contrato, estão em [LICENCA.md](LICENCA.md). Terceiros: [AVISOS-DE-TERCEIROS.txt](AVISOS-DE-TERCEIROS.txt) e
[LICENCAS-DEPENDENCIAS.txt](LICENCAS-DEPENDENCIAS.txt). Os modelos de IA têm licenças próprias, e alguns proíbem uso comercial.
