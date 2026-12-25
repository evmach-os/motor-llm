# Imagens: texto → imagem e imagens + texto → imagem

> Feito e medido em **22/12/2026**. Li as licenças na fonte de cada modelo, mas isto não é parecer jurídico: confira antes de
> um uso comercial. Tudo roda neste computador: nem o texto nem as imagens saem dele.

![A tela Imagens](imagens/tela.png)

## Usar

1. Baixe um modelo em **Modelos › Locais › Imagem** e abra **Imagens**. Para começar, o **Z-Image-Turbo**: rápido, livre e entende português.
2. Escolha o modo:
   - **Só texto**;
   - **Partir de uma imagem**: refaz a sua imagem; a *força* diz quanto muda. Guarda a composição, não os detalhes;
   - **Editar ou juntar imagens**: o modelo olha até três imagens e segue o texto. É o melhor para "mude só isto".
3. Escreva o que quer ver (positivo) e, se o modelo usar, o que evitar (negativo).

Na galeria: salvar, usar como entrada, copiar o pedido, repetir os ajustes e apagar. As imagens de um pedido aparecem juntas,
no fim. A mesma semente com os mesmos ajustes repete a imagem; a imagem N do pedido usa a semente + N − 1. É preciso uma placa
NVIDIA, e só uma imagem é gerada por vez.

![A galeria](imagens/galeria.jpg)

## Mexer numa imagem pronta

Os botões aparecem na imagem aberta da galeria e em **Mexer numa imagem sua**, para um arquivo do computador. A original
nunca é alterada: cada ação cria uma imagem nova na galeria.

| Botão | O que faz | Precisa de |
|---|---|---|
| **Remover fundo** | PNG transparente, enquadrado no que sobrou. Uns 20 s | **Recorte de fundo (BiRefNet)**, em Modelos › Imagem (licença MIT). Quem tem um TRELLIS.2 já tem |
| **Remover objeto** | você escreve o que tirar e o modelo refaz o que estaria atrás | um modelo que edita; o recomendado é o Qwen-Image Edit 2511 |
| **Separar cabelo** | faz de um personagem duas imagens, sem cabelo e só o cabelo, para virarem duas peças 3D. Os prompts já vêm prontos; ainda não testados | o mesmo de Remover objeto |
| **Virar 3D** | abre Modelos 3D com a imagem no formulário | — |

**3D a partir de texto e fotos:** nenhum modelo local do motor recebe os dois juntos. Faça em duas etapas: junte o texto e as
fotos em **Editar ou juntar imagens** e, no resultado, clique em **Virar 3D**.

Pela API do painel e pelo contrato (protocolo 8), o recorte é o modo `recorte` com uma imagem.

## Modelos

| Modelo | Só texto | Força | Editar | Negativo | Passos | Download | Tempo de uma imagem | Pico da placa | Pico de RAM | Nível |
|---|---|---|---|---|---|---|---|---|---|---|
| **Z-Image-Turbo** | sim | sim | — | não usa | 9 | 7,6 GB | 38 a 46 s (três: 70 s) | 6,3 GB | 7,6 GB | alto |
| **Pony Diffusion V6 XL** | sim | sim | — | sim | 25 | 6,8 GB | 53 a 107 s | 5,8 GB | 6,4 GB | alto |
| **Qwen-Image 2.1 Turbo** | sim | — | até 3 | não usa | 8 | 11,9 GB | 50 s (editar: 23 s) | 10,1 GB | 10,0 GB | alto |
| **Qwen-Image 2.1** | sim | — | até 3 | sim | 25 | 11,6 GB | 97 s (editar: 116 s) | 10,1 GB | 7,5 GB | alto |
| **MiniMax-H3-Image** | sim | — | até 3 | não usa | 6 | 17,7 GB | 65 s (a primeira: 118 s) | 10,1 GB | 14,2 GB | alto |
| **LTX-2.3**, um quadro 1024×576 | sim | — | — | não usa | 8 | 19,9 GB | 207 s | 10,1 GB | 19,6 GB | acima do alto |
| **Qwen-Image 2512** | sim | sim | — | sim | 20 | 16,1 GB | não medido | 10,6 GB | 14,8 GB | alto |
| **Qwen-Image Edit 2511** | — | — | até 3 | sim | 20 | 17,0 GB | não medido | 9,6 GB | 12,0 GB | alto |

Medido a 1024×1024 numa RTX 3080 Ti de 12 GB, com 48 GB de RAM, em 22/12/2026, com a placa livre e o limite de 10,5 GB. O motor
agora pede menos (ver "Memória"), então o pico dos modelos grandes tende a ser menor. Os tempos incluem ler o modelo do disco.
"Não medido": o modelo gerou imagem, mas só com o processador ocupado por outros programas, e esse tempo não vale.
Conte com alguns minutos. O pico da placa do Edit 2511 foi visto já com o limite novo (9 GB).

"Editar" = imagens de referência + texto. "Força" = partir de uma imagem. Nos modelos sem negativo a guia é fixa em 1, valor em
que ele não tem efeito: o campo fica desligado, com a explicação.

**Sempre há um modelo sem bloqueio de conteúdo adulto entre os recomendados**, de uso geral e licença livre: hoje, o Z-Image-Turbo. O motor
recusa conteúdo sexual com menores de idade, em qualquer modelo, e pedido sexual ou de nudez quando há uma imagem de entrada.

O **Pony Diffusion V6 XL** não é mais sugerido: quem já o baixou continua usando, e quem não o tem não o vê nos recomendados nem
nas listas de escolha.

**O que foi gerado de verdade.** Os oito modelos geraram imagem nesta máquina: Z-Image (texto, imagem + texto e lote), Pony
(texto, negativo e imagem + texto), Qwen 2.1 e 2.1 Turbo (texto e edição), MiniMax (texto e edição), LTX (um quadro), Qwen 2512
(texto e imagem + texto) e Qwen Edit 2511 (edição). **Não foram testados:** juntar duas ou três imagens, tamanhos acima de
1024×1024, outra placa que não a RTX 3080 Ti e máquinas com menos memória.

![Amostras geradas](imagens/amostras.jpg)

Observações dos testes:

- **Z-Image, partindo de uma imagem:** com força até 0,75 quase nada muda; em 0,85 muda a cena e mantém a composição; em 0,93
  já é outra imagem. Por isso a força começa em 85% nele e em 60% no Pony.
- **Pony:** trabalha com etiquetas em inglês. O motor sugere `score_9, …, rating_safe` no positivo e um negativo; os dois ficam
  à vista e podem ser mudados.
- **Editar é melhor que a força** para mudar só uma parte: o Qwen Edit 2511 e o 2.1 Turbo puseram o mesmo farol à noite, com neve,
  e mantiveram até a placa.
- **Qwen 2.1:** com a guia 6, a recomendada, o farol saiu contrastado demais; com 3,5 ficou mais natural.
- **Qwen 2512:** boa imagem, mas errou uma letra da placa ("BEM-EVINDO"). A versão do catálogo é bem comprimida, para caber.
- **MiniMax:** com o pedido em português, desenhou o texto do pedido em vez da cena. Em inglês acertou. A edição em português
  funcionou, mas manteve o dia quando pedimos noite.
- **LTX-2.3** é modelo de vídeo. Ele aceita gerar um quadro só, mas pesa mais e não é melhor que os outros para imagem parada.

## Licenças

| Modelo | Licença | O que importa |
|---|---|---|
| Z-Image-Turbo, Qwen-Image 2512, Qwen-Image Edit 2511 | Apache 2.0 | livre, inclusive comercial |
| **Qwen-Image 2.1 e 2.1 Turbo** | [Qwen Research License](https://huggingface.co/Qwen/Qwen-Image-2.1/blob/main/LICENSE) | só uso **não comercial**, definido como **pesquisa ou avaliação**. É mais estreito que "uso pessoal" |
| **Pony Diffusion V6 XL** | [Fair AI Public License 1.0-SD, modificada](https://civitai.com/models/257749) | uso próprio liberado; **proibido** rodar em site ou programa que cobre de algum jeito por isso; versão modificada distribuída leva a mesma licença |
| **MiniMax-H3-Image** | [Community License](https://huggingface.co/MiniMaxAI/MiniMax-H3-Image/blob/main/LICENSE) | **no Brasil pode**. Não vale na União Europeia, no Reino Unido, na Coreia do Sul e nos EUA, nem para as imagens feitas com ele. Comercial até US$ 1 milhão por ano, mostrando o nome; acima disso ou como serviço, só com autorização |
| **LTX-2.3** | [LTX-2 Community License](https://github.com/Lightricks/LTX-2/blob/main/LICENSE-2) | livre, inclusive comercial, abaixo de US$ 10 milhões de receita por ano. O leitor de texto é o Gemma 3 ([termos](https://ai.google.dev/gemma/terms)) |

Os modelos em negrito pedem um aceite, uma vez, antes de baixar. **Um jogo ou mod que vá à venda** deve ficar nos Apache 2.0.

![O aceite antes de baixar](imagens/licenca.png)

**Ficou de fora:** o **Pony V7**. Ele é AuraFlow, arquitetura que o stable-diffusion.cpp não lista.

## O que o motor recusa

Pedido que junte conteúdo sexual e menores de idade é recusado antes de gerar (`conteudo_recusado`). Com uma imagem de entrada
(editar, referência ou força), qualquer pedido sexual ou de nudez também é: pode haver gente de verdade nela. A mensagem
começa com `[Bloqueado pela plataforma EvMach, não pelo modelo]`, igual em imagem, vídeo e som; sem esse começo, a recusa é do modelo ou do provedor. É uma checagem por
palavras, em português, inglês e espanhol, e erra para o lado de recusar. Ela não olha as imagens de entrada nem as geradas.

## Como funciona

```
tela ou gRPC ─► fila (uma por vez) ─► sd-cli.exe (processo filho) ─► dados\imagens\tarefas\<id>\imagem-1.png
```

- O programa é o [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp) (MIT), versão oficial
  `master-1288-addada6` para Vulkan, com SHA-256 fixo. Vem com o primeiro modelo (33 MB) e sai com o último.
- **Um processo por pedido** (se o modelo não estiver carregado, ver abaixo), sem porta aberta. Cancelar encerra o processo e solta a memória; fechar o motor também o
  encerra. O custo é ler o modelo do disco a cada pedido, por isso gerar várias de uma vez rende mais.
- **Memória:** o motor escolhe a placa com mais memória livre e pede ao programa 2 GB a menos que isso. O modelo fica na RAM e as
  partes vão para a placa conforme são usadas.
- **Não trava o computador:** antes de cada geração, o motor confere a placa, a RAM (deixando 1/8 do total livre, 6 GB numa
  máquina de 48 GB) e a memória que o Windows ainda deixa reservar (RAM + arquivo de paginação). Se faltar uma delas, recusa
  dizendo qual, quanto precisa e quanto há (`sem_memoria`). A terceira costuma acabar antes da RAM, porque o Windows reserva
  nela também o que vai para a placa.
- **Primeira vez:** o Vulkan prepara a placa para cada modelo, o que soma até uns 40 s só na primeira imagem.
- **Deixar carregado:** na tela Modelos, **Carregar na memória** mantém um modelo de imagem **ou** de vídeo pronto, e os pedidos
  seguintes não o leem de novo. Medido numa RTX 5090 com o Z-Image Turbo em 1024 × 1024 (9 passos): 4,3 s por imagem, contra
  9,8 s; a imagem sai idêntica, byte a byte.
  - É o `sd-server.exe`, do mesmo pacote e com SHA-256 fixo, aberto só em 127.0.0.1, numa porta sorteada. Quem baixou um modelo
    antes desta versão não o tem: o primeiro **Carregar** baixa o pacote de novo (33 MB).
  - Se os pesos cabem na placa com folga (4 GB em imagem, 8 GB em vídeo), ficam nela; senão, ficam na RAM. O cartão diz onde.
  - **Onde fica**, no cartão, troca essa regra. **VRAM** aceita metade da folga e, se nem assim couber, recusa dizendo quanto
    falta. **RAM** deixa a placa livre entre os pedidos. Só vale para o modelo carregado; mudar com ele parado o lê de novo.
  - **Pré-carregar ao abrir o app** o carrega na abertura, depois dos modelos de conversa. Só um entre imagem e vídeo: marcar um
    desmarca o outro. O marcado não sai pelos 10 minutos sem uso, só pelos outros motivos abaixo. Se não couber na abertura, o
    motor avisa e segue.
  - Um por vez. Sai pelo botão, depois de 10 minutos sem uso, ao gerar com outro modelo de imagem ou vídeo, e quando um modelo
    de conversa, de 3D, de som ou um jogo com reserva precisa da memória. Um programa que não reserva não é percebido: tire o
    modelo antes de abrir um jogo pesado.
  - Se ele falhar no meio, sai da memória e o pedido recomeça pelo `sd-cli`.
  - O LTX-2.3 desta aba não fica carregado (é o de vídeo gerando um quadro só); na aba Vídeo, fica.
- Os arquivos vêm do Hugging Face numa revisão fixa, com tamanho e SHA-256 conferidos; o download continua de onde parou. Um
  arquivo usado por dois modelos é baixado uma vez e só sai com o último.

| Em `dados\imagens` | |
|---|---|
| `modelos\`, `programa\` | os pesos e o programa |
| `tarefas\<id>\` | o pedido, as entradas, as imagens e o registro do programa |
| `..\aceites.json` | as licenças aceitas, de todas as funções |

## Para outros programas (protocolo 7)

`ModelosImagem`, `GerarImagem` (andamento ao vivo), `TarefasImagem`, `CancelarImagem` e `ArquivoImagem`. Só acréscimos: um cliente
antigo continua funcionando. Largar o fluxo não cancela a tarefa. O protocolo 8 trouxe o modo `recorte`, a `prioridade` na fila, o
padrão da função `imagem` e o download com o aceite da licença ([BAIXAR-E-RESERVAR.md](BAIXAR-E-RESERVAR.md)).

```csharp
await using var llm = MotorLlmClient.Create();
var t = await llm.GenerateImageAsync(new LlmImageRequest("um farol ao entardecer, fotografia") { Model = "z-image-turbo" }, progresso);
var png = await llm.DownloadImageAsync(t.Id);

// editar: até três imagens
var e = await llm.GenerateImageAsync(new LlmImageRequest("troque o dia pela noite e mantenha o farol igual")
{
    Model = "qwen-image-2.1-turbo", Mode = LlmImageMode.Reference, Images = [png],
});

// tirar o fundo (protocolo 8)
var r = await llm.GenerateImageAsync(LlmImageRequest.Cutout(png));
```

Zero ou vazio = o padrão do modelo. O negativo num modelo que não o usa é recusado, não ignorado.
