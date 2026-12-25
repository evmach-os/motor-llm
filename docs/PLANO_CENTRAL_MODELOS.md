# Plano: todos os modelos na tela Modelos

Situação: **aprovado em 23/12/2026, em implementação**. GGUF para texto ficou para depois. O motor não é aberto nem testado antes de o dono
pedir; o portable é compilado no fim.

## 1. A tela

```
Modelos
[ Locais ] [ Online ]                                        [ + Adicionar modelo ]
[ Texto ] [ Visão ] [ Audição ] [ Imagem ] [ Áudio ] [ Modelagem 3D ]

Modelo padrão desta função: [ ... ]          Memória: RAM / placa / disco
> Modelos recomendados (6)                   fechado ao abrir
Baixando agora (só aparece se houver download)
Modelos baixados
  [cartão]  [cartão]
```

- O botão **Adicionar modelo** só aparece em Locais.
- Um modelo com várias habilidades aparece em cada aba delas. É o mesmo cartão: mudou em uma, mudou em todas.
- A tela lembra a última aba usada.
- A aba **Baixar**, em andamento e ainda sem commit, deixa de existir. O conteúdo dela vai para os recomendados de cada função.

| Aba | O que entra |
| --- | --- |
| Texto | modelos de conversa |
| Visão | modelos que entendem imagem (hoje, só o Gemma 4) |
| Audição | fala para texto (Whisper) |
| Imagem | gerar e editar imagens |
| Áudio | voz, música e efeitos, com um filtro entre os três |
| Modelagem 3D | gerar modelos 3D |

**Online** usa as mesmas seis abas, com os provedores e modelos de cada função. Os provedores online de 3D e de voz, que hoje ficam nas
telas deles, vêm para cá. Função sem provedor mostra isso, sem lista vazia.

## 2. Modelos recomendados

Reaproveita as listas que já existem, com nível da máquina, tamanho, licença e uso comercial. O aceite de licença continua igual. Baixou,
o modelo sai dos recomendados e passa para a lista de baixados.

## 3. Adicionar modelo

1. **Origem:** Hugging Face (busca, nome ou link) ou uma pasta/arquivo deste computador.
2. **Leitura automática:** o motor lê os dados do modelo e preenche o que conseguir. O que não conseguir fica em branco e marcado.
3. **Conferência:** você edita e salva. No Hugging Face, isso acontece **antes** de baixar.

| Campo | Preenchido com |
| --- | --- |
| Nome de exibição | nome do repositório ou da pasta |
| Habilidades (uma ou mais) | o que o motor sabe executar naquele modelo |
| Família | lida dos arquivos |
| Arquivos e partes | os necessários; em imagem, também leitor de texto e VAE |
| Formato do modelo | melhor opção para a máquina |
| Formato do cache | melhor opção para a máquina (só texto e visão) |
| Onde roda, onde fica, carregar ao abrir | como nos modelos atuais |
| Contexto máximo | do modelo |
| Licença e uso comercial | do repositório; "a conferir" se não houver |
| Tamanho e memória estimada | calculados, e refeitos quando você troca o formato |

- **Modelo já baixado é apontado, não copiado.** "Remover" só tira da lista e nunca apaga o seu arquivo.
- Modelo restrito usa o token do Hugging Face já salvo, agora em todas as funções.
- Modelo que o motor não executa é **recusado antes do download**, com o motivo.

### O que dá para adicionar

Baixar qualquer arquivo é fácil; rodar depende de existir código para aquela família.

| Função | Aceita |
| --- | --- |
| Texto | qualquer modelo das 11 arquiteturas suportadas, em BF16, QAT do Gemma ou MLX de 2, 4 e 8 bits. GGUF, GPTQ e AWQ, não |
| Visão | Gemma 4 com visão |
| Audição | qualquer Whisper no formato do whisper.cpp |
| Imagem | variações e ajustes das famílias que já estão no catálogo |
| Áudio | variações do VoxCPM2 (voz), ACE-Step e MOSS (música e efeitos) |
| Modelagem 3D | outras versões do TripoSR e do TRELLIS |

As habilidades editáveis ficam limitadas ao que o motor executa: dá para desligar uma, mas marcar "visão" em um modelo sem suporte não o
faria enxergar. Uma família nova é um trabalho à parte, por modelo.

## 4. Formato do modelo e do cache

**Hoje, em texto:** o modelo usa BF16 ou Q8, e o cache é sempre F32, sem opção. Q6 não existe em nenhum dos dois.

**Proposta:** dois campos separados, no cadastro e no cartão.

| | F32 | BF16 | Q8 | Q6 |
| --- | --- | --- | --- | --- |
| Modelo | – | existe | existe | **novo** |
| Cache | existe | **novo** | **novo** | **novo** |

| Tamanho aproximado | BF16 | Q8 | Q6 |
| --- | --- | --- | --- |
| Modelo (BF16 = 100%) | 100% | 53% | 41% |
| Cache (F32 atual = 100%) | 50% | 27% | 20% |

São contas de tamanho, não medições. Velocidade e qualidade só saem nos testes.

- **O download é sempre o original.** A conversão é feita ao carregar, como hoje. Trocar o formato depois não exige baixar de novo, mas
  o Q6 economiza memória, não disco.
- **O padrão não muda:** modelo em Q8 e cache em F32. Q6 e cache menor só viram recomendação se a qualidade medida for boa.
- Nem toda arquitetura usa só cache comum. Qwen3.5 e LFM guardam outros estados, que continuam em F32.
- **Imagem, áudio, audição e 3D:** o arquivo já vem convertido. O campo mostra as versões que existem para baixar (Q8, Q6...) e trocar
  exige outro download. Eles não têm ajuste de cache, então o campo não aparece.

**Plano B do Q6:** se ele perder qualidade demais ou ficar mais lento que o Q8, fica desligado e marcado como experimental.

## 5. O que muda nas outras telas

- **3D, Imagens, Voz e Sons** perdem os blocos de baixar. Ficam com a escolha do modelo e um atalho "Gerenciar modelos", que abre a aba
  certa.
- Ajustes do modelo, como CPU/placa no 3D e qualidade na voz, vão para o cartão dele.
- Mensagens como "baixe na tela Imagens" passam a apontar para Modelos.

## 6. Por dentro

| Peça | Mudança |
| --- | --- |
| Cadastro | arquivo novo com os modelos adicionados: origem, caminho, família, partes, habilidades e formatos |
| Configuração | campo novo para o cache; configurações antigas continuam valendo |
| Downloads | uma fila para todas as funções, guardada em disco, com pausar e continuar |
| Conferência | SHA-256 do Hugging Face quando houver; checagem do arquivo antes do uso |
| Motor | Q6 no modelo; BF16, Q8 e Q6 no cache, na CPU e na placa |
| Memória | estimativas passam a considerar os dois formatos |
| ModBridge | só acréscimos no protocolo; nomes e identificadores atuais continuam |

Um arquivo de áudio corrompido pode derrubar o whisper.cpp. Por isso, Whisper adicionado por você é testado em um processo separado antes
de entrar na lista.

## 7. Ordem

1. Cadastro, leitura automática, fila única e protocolo.
2. Tela nova, formulário e limpeza das outras telas.
3. Cache em BF16, Q8 e Q6.
4. Modelo em Q6.
5. Documentação e testes, com a sua autorização para abrir o motor.

**Cuidado:** há 79 itens sem commit no repositório, inclusive nesta tela, nos downloads e em Sons. O trabalho será feito por cima deles,
sem desfazer nada. O ideal é salvá-los em um commit antes de começar.

## 8. Pronto quando

- Nenhuma outra tela baixa modelo, e todos os modelos de hoje continuam aparecendo e funcionando.
- Dá para adicionar um modelo de texto do Hugging Face e outro de uma pasta, editar os campos e conversar com os dois.
- Um modelo com duas habilidades aparece nas duas abas.
- Modelo não suportado é recusado antes de baixar, com o motivo.
- Remover um modelo apontado não apaga o arquivo.
- Os formatos do modelo e do cache funcionam em qualquer combinação, com memória, velocidade e qualidade medidas.
- O ModBridge atual continua funcionando sem alteração.

## 9. Vídeo e movimento (pedido em 23/12/2026, na mesma entrega)

Duas abas a mais em Modelos, **Vídeo** e **Animação**, e duas telas novas. O contrato é a versão 9 de `protocolo/proto/motorllm.proto`.

| Função | Modelos | Como roda |
| --- | --- | --- |
| Gerar vídeo de texto ou imagem | Wan2.2 TI2V 5B e FastWan2.2 5B (Apache 2.0); LTX-2.3, que já temos | `sd-cli -M vid_gen` |
| Editar vídeo | Wan2.1 VACE 1.3B e 14B (Apache 2.0) | `sd-cli -M dgl`, com roteiro nosso |
| Trocar pessoa | os mesmos VACE, com máscara da pessoa e imagem de referência | idem |
| Vídeo para animação | BlazePose, do MediaPipe (Apache-2.0); GEM-X em GGUF, opcional (NVIDIA Open Model License) | código próprio, no processador; `gem-x.cpp`, em Vulkan, num processo filho, baixado à parte |

- **Wan-Animate fica de fora**: é o modelo próprio para trocar pessoa, mas o `sd-cli` não o roda. O VACE com máscara faz a troca; a
  fidelidade do rosto e dos gestos precisa ser vista nos testes.
- **Trocar pessoa** pede a declaração de que quem aparece é personagem inventado ou autorizou. Vídeo sexual e menor de idade seguem as
  recusas das imagens, e todo vídeo sai marcado como feito por IA.
- **Movimento:** segue uma pessoa, com câmera de preferência parada. Mão, pessoa cortada pela imagem e câmera em movimento saem piores.
- **Blender:** `recursos/blender/movimento.py` passa a animação para o esqueleto que já existe, sem mudar o esqueleto nem a pose de
  descanso. O motor abre o Blender ou grava um arquivo pronto; o ModBridge aplica no Blender aberto, ao vivo.
- **Skyrim e Minecraft:** a animação chega até o Blender. Levá-la para dentro de cada jogo (HKX no Skyrim) não faz parte desta entrega.
