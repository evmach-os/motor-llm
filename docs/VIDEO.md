# Vídeo: criar, continuar, mudar e aumentar os quadros

> Escrito em **23/12/2026**. **Nenhum vídeo foi gerado ainda com os modelos que geram:** o código foi
> conferido por compilação e com um programa falso. O RIFE, que aumenta os quadros, foi conferido na placa em 25/12/2026.
> As licenças foram lidas nas páginas oficiais, mas isto não é parecer jurídico.

Tudo roda neste computador: nem o texto, nem as imagens, nem os vídeos saem dele. É preciso uma placa NVIDIA.

## Usar

Baixe um modelo em **Modelos › Vídeo** e abra **Vídeo**.

| Modo | Entra | Sai |
|---|---|---|
| **De um texto** | a descrição | um vídeo novo |
| **De uma imagem** | a primeira imagem e, se quiser, a última | um vídeo que começa (e termina) nelas |
| **Continuar um vídeo** | um trecho de até 120 s, o texto e quantos segundos a mais (até 60) | o trecho, e a continuação a partir do último quadro |
| **Aumentar os quadros** | um trecho de até 10 min e os quadros por segundo (até 120) | o mesmo vídeo, com o movimento mais liso |
| **Mudar um vídeo** | um trecho de até 60 s e o texto | o vídeo inteiro refeito, com o mesmo movimento |
| **Trocar a pessoa** | um trecho, um clique na pessoa e a imagem de quem entra | só a pessoa muda; o fundo volta do original |

Para um vídeo longo e liso: gere a 15 ou 16 quadros por segundo, continue até o tamanho que quiser e só no fim aumente os
quadros para 60. Os botões **Continuar** e **Aumentar os quadros** ficam em cada vídeo pronto.

Descreva em inglês: os modelos entendem melhor. Comece com poucos segundos, porque o tempo cresce com a duração.

## Modelos

| Modelo | Faz | Download | Placa e RAM (estimado) | Licença |
|---|---|---|---|---|
| **FastWan 2.2 5B** | texto, imagem | 11,6 GB | 10,4 e 13 GB | Apache-2.0 |
| **Wan 2.2 5B** | texto, imagem, última imagem | 12,9 GB | 10,4 e 14 GB | Apache-2.0 |
| **RIFE 4.26** | aumentar os quadros | 13 MB | 2 e 2 GB | MIT |
| **Wan 2.1 VACE 1.3B** | mudar, trocar a pessoa | 8,7 GB | 9 e 11 GB | Apache-2.0 |
| **Wan 2.1 VACE 14B** | mudar, trocar a pessoa | 17,9 GB | 10,4 e 21 GB | Apache-2.0 |
| **LTX-2.3** | texto, imagem, última imagem | 21,3 GB | 10,4 e 22 GB | LTX-2 Community License e Gemma Terms, com aceite |

Os quatro Wan dividem o leitor de texto (6 GB), e os dois 5B dividem o decodificador: o segundo download é menor. O LTX-2.3 é o mesmo da aba
Imagem, e removê-lo vale para as duas. Aqui ele sai **sem som**.

Continuam um vídeo os três que partem de uma imagem: FastWan, Wan 2.2 e LTX-2.3. O RIFE vem do pacote do rife-ncnn-vulkan do
TNTwise (827 MB); o motor baixa só as partes usadas, com SHA-256 fixo.

A troca de pessoa usa também o **Recorte de fundo (BiRefNet)**, um download próprio de 1,6 GB na mesma aba. Ele é o mesmo das imagens e do
TRELLIS.2: quem já tem um não baixa de novo, e remover o TRELLIS.2 não o leva junto. O modelo e o programa são MIT; as bibliotecas CUDA
que ele usa vêm da origem, com o EULA da NVIDIA. O caminho inteiro não usa o DINOv3 nem pede aceite.

## Como funciona

```
vídeo ─► quadros (Media Foundation) ─► máscara (só na troca) ─► trechos ─► sd-cli ─► composição ─► video.mp4
```

- **Ler e gravar** usa o Media Foundation do Windows, um quadro por vez. WebM e outros formatos dependem do que o Windows sabe abrir.
- **Continuar** gera imagem → vídeo a partir do último quadro. O que passa do máximo do modelo é feito em partes, cada uma a
  partir do fim da anterior, com outra semente. A cor média é corrigida em cada emenda. O modelo só vê um quadro, não o
  movimento: o ritmo pode mudar na emenda. O som do original acaba onde ele acabava.
- **Aumentar os quadros** passa o vídeo pelo RIFE em blocos de até 64 quadros, em qualquer proporção (15 → 60, 24 → 60). Ele não
  reconhece cortes de cena: entre duas cenas, os quadros novos misturam as duas.
- **Mudar** entrega ao VACE o vídeo em tons de cinza como guia (`editar.dgl`). O "quanto mudar" parte do original com ruído.
- **Trocar** entrega ao VACE o fundo, a área da pessoa em cinza neutro, a máscara e a referência (`trocar_pessoa.dgl`). O modelo segue a
  silhueta de cada quadro, não a pose dentro dela.
- **A máscara** sai do recorte a cada 4 quadros, escolhe a pessoa do clique e a segue pela posição e pela forma. A borda é alargada e
  suavizada. Se ela se perde em 3 recortes seguidos ou em mais de 25%, a tarefa para com `pessoa_nao_encontrada`.
- **Trechos:** o VACE faz 81 quadros por vez. Os seguintes repetem 13 quadros já prontos, para emendar.
- **O som** do original, se pedido, é gravado de novo em AAC.
- **Deixar carregado:** na tela Modelos, **Carregar na memória** serve também para vídeo, um modelo por vez, dividido com a aba
  Imagem ([IMAGENS.md](IMAGENS.md)). Medido numa RTX 5090 com o Wan 2.2 5B, 17 quadros em 480 × 288: 7,3 s contra 16,5 s, já com
  o MP4. O que se ganha é a leitura do modelo: num vídeo longo, ela pesa pouco. Os VACE ficam na RAM, e não na placa (o 14B: 32 s
  contra 35 s num trecho de 17 quadros). A geração é a mesma; os quadros passam por um WebP que guarda a cor em meia resolução,
  como o MP4 do fim. O RIFE não precisa: abre na hora. **Pré-carregar** e **onde fica** funcionam como em imagem; os VACE não
  escolhem onde ficar.

O BiRefNet separa o que se destaca, e não "pessoas": gente encostada, ou alguém segurando algo grande, pode virar uma máscara só.

## Regras

- **Trocar a pessoa** exige a declaração de que quem aparece é inventado ou autorizou (motivo `sem_autorizacao`). Ela vale para um
  pedido, e só uma pessoa pode dá-la: um agente de IA não marca essa caixa.
- **Recusado** (motivo `conteudo_recusado`): conteúdo sexual com menores, em todos os modos; pedido sexual ou de nudez, ao partir de
  uma imagem, ao mudar um vídeo e ao trocar a pessoa. O filtro lê o texto do pedido, não as imagens.
- Todo vídeo sai marcado nos metadados como feito, ou mudado, por IA. A marca se perde se outro programa gravar o vídeo de novo.

## Os arquivos

`dados\video\tarefas\<id>\` guarda o pedido, as imagens de entrada, `video.mp4` e `capa.jpg`. Os quadros do meio do trabalho são
apagados no fim, e também a cópia do vídeo que chegou dentro de um pedido. Os pesos ficam em `dados\imagens\modelos\`.

## Para outros programas (protocolo 9)

`ModelosVideo`, `GerarVideo` (andamento ao vivo), `TarefasVideo`, `CancelarVideo` e `ArquivoVideo`. O vídeo vai pelo caminho, ou em bytes
até 60 MB. Largar o fluxo não cancela a tarefa.

## O que não foi verificado

- A emenda de **Continuar** com os modelos de verdade.
- Gerar com cada modelo: qualidade, tempo, VRAM e RAM.
- Os dois roteiros `.dgl` no `sd-cli` de verdade.
- A máscara num vídeo com movimento rápido ou várias pessoas, e a emenda entre os trechos.
- A rotação de vídeos de celular e o MP4 gravado em outros players.
