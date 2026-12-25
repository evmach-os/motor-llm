# Sons: música e efeitos a partir de uma descrição

> Escrito em **23/12/2026**. As licenças foram lidas nas páginas oficiais, mas isto não é parecer jurídico. **Nenhum som foi
> gerado ainda com os modelos de verdade:** o código foi conferido por compilação, e os testes usam um programa falso. O que falta
> medir está em [O que não foi verificado](#o-que-não-foi-verificado).

Tudo roda neste computador: nem o texto nem os sons saem dele. É preciso uma placa NVIDIA.

## Usar

1. Baixe um modelo em **Modelos › Locais › Áudio** e abra **Sons**.
2. Escolha **Música** ou **Efeito sonoro** e descreva o que quer ouvir.
3. Na música, a letra, o ritmo (bpm) e o tom são opcionais. Sem letra, sai instrumental.
4. Marque **Emendar o fim no começo** para um trecho que toca sem parar.

O som N de um pedido usa a semente + N − 1. O padrão de cada função fica em **Configurações › Modelos padrão**.

## Modelos

| Modelo | Faz | Duração | Saída | Download | Placa (estimado) | Licença |
|---|---|---|---|---|---|---|
| **ACE-Step 1.5 Turbo** | música, com ou sem letra | 5 a 240 s | estéreo, 48 kHz | 6,2 GB | 7,4 GB | [MIT](https://huggingface.co/ACE-Step/Ace-Step1.5) |
| **ACE-Step 1.5 Turbo leve** | o mesmo, sem compor antes | 5 a 240 s | estéreo, 48 kHz | o mesmo arquivo | 5,5 GB | MIT |
| **MOSS-SoundEffect v2** | efeitos e ambientes | 0,5 a 30 s | mono, 48 kHz | 4,0 GB | 4,9 GB | [Apache-2.0](https://huggingface.co/OpenMOSS-Team/MOSS-SoundEffect-v2.0) |

Os dois modelos deixam vender o que se gera. O programa que os roda soma 0,86 GB ao primeiro download, se a voz local ainda não o
trouxe: é o mesmo [audio.cpp](https://github.com/0xShug0/audio.cpp) (Apache-2.0), na mesma versão fixa.

- **Os "menos de 4 GB" do ACE-Step** são da página do modelo e valem para outra forma de execução. No audio.cpp, em 8 bits, os pesos inteiros
  somam 6,2 GB. A versão leve não carrega o modelo de linguagem que compõe, e por isso usa menos.
- **O MOSS-SoundEffect só entende inglês e chinês.** A tela avisa; o motor não traduz.
- **O idioma da letra** é reconhecido pela escrita (português, espanhol, japonês, coreano, chinês e russo). Nos outros casos, o
  programa supõe inglês.

**Ficaram de fora:** o Woosh (CC-BY-NC, não comercial) e o Stable Audio 3 (Stability AI Community License: livre até US$ 1 milhão de
receita por ano; os pesos oficiais exigem cadastro).

## Como funciona

```
tela ou gRPC ─► fila (uma por vez, maior prioridade antes) ─► audiocpp_server (processo filho) ─► dados\som\tarefas\<id>\som-1.wav
```

- **Um processo por pedido**, que atende só em 127.0.0.1, numa porta sorteada. Cancelar encerra o processo e solta a memória.
- **O texto e a letra** vão no corpo do pedido HTTP, nunca na linha de comando nem no registro do programa.
- **O andamento** vem das etapas que o programa informa. A parte do tempo atribuída a cada uma é aproximada.
- **A emenda:** o motor gera um pouco a mais (até 2 s na música e 1 s no efeito, e no máximo metade do trecho) e mistura esse resto no começo, com volume constante. A
  última amostra continua na primeira. Com o ritmo definido, a duração é acertada para compassos inteiros de 4 tempos; a tarefa
  diz a duração final.
- **A memória** é conferida antes. Se só falta o que outro programa [reservou](BAIXAR-E-RESERVAR.md#reservar-memória), a tarefa espera.
- O filtro de conteúdo das imagens vale também para a descrição e a letra.

| Em `dados` | |
|---|---|
| `som\modelos\` | os pesos |
| `som\tarefas\<id>\` | o pedido e os WAV |
| `voz\modelos\programa\` | o audio.cpp, dividido com a voz: sai quando nem a voz nem o som o usam |

## Para outros programas (protocolo 8)

`ModelosSom`, `GerarSom` (andamento ao vivo), `TarefasSom`, `CancelarSom` e `ArquivoSom`. Largar o fluxo não cancela a tarefa.

```csharp
await using var llm = MotorLlmClient.Create();
var t = await llm.GenerateSoundAsync(new LlmSoundRequest(LlmSoundKind.Music, "trilha de taverna, alaúde e flauta") { Seconds = 20, Bpm = 110, Loop = true });
var wav = await llm.DownloadSoundAsync(t.Id);

var e = await llm.GenerateSoundAsync(new LlmSoundRequest(LlmSoundKind.Effect, "heavy wooden door slamming shut") { Seconds = 3 });
```

## O que não foi verificado

- Gerar de verdade com cada modelo: qualidade, tempo, picos de VRAM e de RAM (os da tabela são estimativas).
- Se a emenda soa bem na música com ritmo livre, e se o modelo respeita o bpm com precisão bastante para o compasso fechar.
- A letra em português no modelo leve.
