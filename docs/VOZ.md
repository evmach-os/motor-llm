# Texto para voz, padrão por função e níveis de memória (contrato v6)

## Situação

- **Voz local:** VoxCPM2, em dois tamanhos (`voxcpm2-leve`, nível baixo; `voxcpm2`, nível médio), aprovados de ouvido em
  22/12/2026. Não vêm no pacote: baixam-se em Modelos › Locais › Áudio. O nível alto está vazio.
- **Voz online:** ElevenLabs, Google e Azure, em qualquer máquina e com qualquer sugestão. Dá para misturar, como texto online
  com voz local.
- **Não verificado:** nenhum provedor foi chamado de verdade; tudo foi testado com servidores falsos, a partir da documentação.

## Contrato

| rpc | O que faz |
| --- | --- |
| `Padroes` | Principal, reserva e o que vale agora, de cada função: `texto`, `transcricao`, `voz`, `3d` |
| `Voz` | Modelos (com nível e memória), vozes salvas, e se um `Falar` sem escolher nada funcionaria |
| `Falar` | Uma fala de até 600 caracteres, em pedaços PCM de 16 bits. O primeiro traz a taxa e o modelo; o último, `fim`. Fechar o fluxo cancela |

Clientes das versões 1 a 5 continuam iguais: só entraram rpcs, mensagens e o campo `uso` em `Modelo`, `ModeloFala` e
`ModeloVoz`.

Recusas do `Falar`: sem o aceite, `FAILED_PRECONDITION` (`consentimento_online`); sem voz ou modelo pronto, `UNAVAILABLE`
(`voz_indisponivel`).

## Regras

- **A voz não troca no meio da fala.** A reserva só entra se o principal falhar antes do primeiro pedaço, e só se a mesma
  personagem existir nela. Depois disso, a fala para com erro.
- **A voz não muda de uma fala para outra:** a semente ("tomada") é fixa por voz, modelo e emoção. Começa em 20; na tela Voz,
  "Outra tomada" sorteia outra e "Usar esta" guarda. Uma semente ruim soa picotada só em algumas emoções, então uma voz nova
  passa por uma frase de cada emoção antes de concluir.
- **Intensidade contida:** o padrão é 0,4. Os provedores entendem palavras, não números: abaixo de 0,34 vira "levemente"; de
  0,75 para cima, "muito". A Azure ignora a intensidade.
- **O texto da fala não é gravado:** fica só no pedido e num cache em memória (32 MB). Registro, desempenho e depuração guardam
  números. Se o provedor repete a fala numa mensagem de erro, o trecho é cortado.
- **Só vozes inventadas ou autorizadas.** Importar um áudio exige essa declaração, a origem, a licença e o que é dito nele.

## Vozes salvas

Uma voz é uma personagem: diz qual é a voz dela em cada provedor e guarda as gravações de referência para os motores locais.
Cada emoção aceita até 10 gravações atuadas, de 2 a 14 s: a emoção vem delas. Com mais de uns 15 s, nenhum
dos dois modelos fala. Cada fala usa uma, a mais próxima de 10 s. Ficam
em `dados\vozes\<id>\` e não são enviadas a nenhum provedor.

### Importar gravações

Na tela Voz, solte arquivos, uma pasta ou um `.zip`, grave ali mesmo ou use **Abrir pasta das vozes**. O motor:

- descobre a emoção pelo nome do arquivo ou da pasta (`alegre`, `raiva`... e o padrão do emoUERJ, como `w01a02.wav`). O que ele
  não souber, você escolhe;
- pergunta qual pessoa usar quando o pacote tem várias, e nunca mistura vozes;
- ouve cada gravação sozinha com o Whisper local e junta **frases diferentes** da mesma emoção até 8 a 11 s: uma de cada, depois
  a segunda de cada. Isso também traz entonações diferentes, como a de pergunta. Tira o silêncio e nivela. **Corrija o texto:**
  texto errado piora a voz;
- avisa quando o áudio é curto, estourado ou ruidoso. Se há mais de uma pessoa falando, só ouvindo;
- não altera os seus arquivos, e só tira áudio do `.zip`.

**O texto precisa ser exatamente o que se ouve.** Se for maior que o áudio, a voz local fala a sobra antes da frase pedida
(medido: 3 de 3 falas com o texto maior, 0 de 3 com o texto certo). Uma gravação de mais de 11 s é cortada numa pausa, e a tela
avisa. Com um modelo de fala para texto baixado, a importação compara o texto com o áudio. Para uma voz já salva, use
**Conferir os textos** no cartão dela e, no que não bater, **Usar o que se ouve**; ou corrija à mão no lápis.

**A mesma frase entra no máximo duas vezes.** Com quatro iguais, o modelo perde a conta e fala mais uma antes do texto pedido,
mesmo com o texto certo. Medido com o emoUERJ (`w01n`, 2 frases de 2 a 4 s, falas em que sobrou frase):

| Referência | `voxcpm2-leve` | `voxcpm2` |
|---|---|---|
| a mesma frase 4 vezes | 18 de 45 | 1 de 9 |
| a mesma frase 1 a 3 vezes | 0 de 54 | 0 de 6 (2 vezes) |
| duas frases, 2 a 3 de cada | 0 de 45 | 0 de 9 |

Uma voz salva antes disso continua com a gravação antiga: importe de novo. Se as duas ficarem na voz, vale a que não repete.

A licença e a origem têm sugestões, mas aceitam qualquer texto. Se quiser, diga também se a voz é de uma pessoa real ou sintética.

**A procedência vai no contrato** (protocolo 8), só para leitura, para outro programa dar o crédito e respeitar a licença: `VozSalva.origem`,
`licenca`, `autorizada` e `sintetica`. Criar a voz e declarar a autorização continuam só na tela, por uma pessoa.

- Gravações com origens ou licenças diferentes vêm todas, sem repetir, uma por linha. Valem ao mesmo tempo.
- `autorizada` só é verdadeira se a declaração foi feita em todas as gravações. É a palavra de quem importou: o motor não confere.
- `sintetica` fica ausente se a pessoa não disse, como em toda voz salva antes de 23/12/2026. Uma gravação de alguém real basta para
  ela ser falsa.
- Uma voz que só existe num provedor online não tem gravação aqui: vem sem origem e sem autorização.

Diga também, se quiser, o gênero da voz (**Masculino**, **Feminino** ou
**Outros**) e a idade que aparenta (**adolescente**, **jovem**, **adulto** ou **idoso**); em vozes já salvas, use **Mudar**. Ficam em
`voz.json` e no contrato (`VozSalva.genero` e `VozSalva.faixa`), para um programa casar a voz com o personagem. O motor não
confere isso na gravação.

### Onde baixar gravações

[emoUERJ](https://zenodo.org/records/5427549): 8 atores brasileiros, 4 emoções, 377 áudios, 100 MB, CC BY 4.0 (exige crédito).
A licença cobre a gravação, não o direito da pessoa sobre a própria voz: use para teste e uso pessoal. Nenhuma voz de terceiros
vem no motor.

### Como gravar

- Celular ou microfone a uns 20 cm da boca, num quarto silencioso e sem eco. Sem música e sem filtro.
- De 8 a 11 segundos por emoção (no mínimo 5): duas ou três frases diferentes, sempre na mesma distância e no mesmo volume.
- Atue de verdade, como numa conversa. A voz vai copiar o jeito que você falar.
- Uma pessoa só. Prefira WAV em 44,1 ou 48 kHz.

Um texto pronto por emoção (a tela já traz preenchido):

- **neutra:** Eu passei no mercado antes de vir pra cá. Você prefere café ou chá? Se quiser, a gente come alguma coisa e depois resolve o resto.
- **alegre:** Você não vai acreditar, deu tudo certo! Eles gostaram tanto que já chamaram a gente de novo. Vamos comemorar hoje, eu faço questão!
- **sussurro:** Fala baixo, que eles estão dormindo aqui do lado. Pega a chave em cima da mesa e vem devagar. Lá fora eu te conto tudo.
- **raiva:** Eu já te falei mil vezes pra não mexer nas minhas coisas! Você nunca escuta o que eu digo. Agora sai daqui e me deixa em paz!
- **medo:** Tem alguém lá fora, eu ouvi a porta mexer. Não acende a luz, por favor. Fica aqui comigo e não faz barulho nenhum.
- **triste:** Eu fiquei esperando até tarde, mas ninguém apareceu. Acho que eles esqueceram de mim. Tudo bem, eu só queria ter me despedido.
- **surpresa:** Espera, como assim você já chegou? Eu achei que era só na semana que vem! Olha só pra você, nem dá pra acreditar!

## Onde se escolhe o padrão

Só em **Configurações › Modelos padrão**: texto, transcrição, voz (com a personagem que fala), 3D, imagem, música e efeitos, cada um com principal e
reserva, neste computador ou online. A reserva entra quando o principal não está disponível, e a linha mostra o que está em uso.
As outras telas só mostram o padrão. O modelo escolhido na Conversa, no teste de fala ou ao gerar um 3D vale só ali.

## Níveis e sugestões

O nível sai do **maior** dos dois picos, em GB de 1024³ (`nucleo/src/nivel.rs`):

| Nível | VRAM e RAM | Voz |
| --- | --- | --- |
| baixo | < 2,5 GB | `voxcpm2-leve` (2,4 + 2,4 GB) |
| médio | < 5 GB | `voxcpm2` (3,6 + 3,6 GB) |
| alto | < 16 GB | vazio |

O padrão de texto, transcrição, voz, imagem, música e efeitos pode ser um modelo ou um nível: `@baixo`, `@medio`, `@alto` ou `@automatico` (o maior que
cabe na memória livre, pela conta abaixo). Enquanto o escolhido estiver
carregado, ele fica. Um nível sem modelo passa a vez para a reserva.

**Preencher com uma sugestão** (Mínimo, Médio ou Alto, como na tabela) preenche os três padrões de uma vez, depois de mostrar o
que muda. O que precisa caber é a **soma**. A conta
parte da memória **livre** na hora de carregar, não do total da máquina:

    sobra = livre agora + o que já é do motor e vai sair − margem − jogo

- **Margem:** 0,5 GB de VRAM e 1,5 GB de RAM.
- **Jogo:** 4 GB de VRAM e 2,5 GB de RAM, só enquanto ele está fechado. Aberto (um executável da lista em Configurações), o uso
  dele já saiu do livre.
- **Limite do Windows:** a RAM e a VRAM somadas também precisam caber no que ele ainda deixa reservar.
- **Carregar antes:** em Modelos, **Carregar na memória** abre a voz local com a voz padrão, antes da primeira fala. Parada por 10 min, ela sai.
  **Pré-carregar ao abrir o app** faz isso na abertura, e aí ela não sai por ficar parada. Só uma voz local pode ser marcada.
- **Depois de carregar:** se a memória livre cair abaixo da margem, o motor avisa e não troca de modelo; a escolha é refeita na
  próxima carga.

| Sugestão | Texto | Transcrição | Voz | Soma |
| --- | --- | --- | --- | --- |
| Mínimo | Gemma 4 E2B | whisper-small | `voxcpm2-leve` | 4,9 GB de VRAM e 5,9 GB de RAM (8,3 com a tabela na RAM) |
| Médio | Gemma 4 E2B | whisper-small | `voxcpm2` | 6,1 GB e 7,1 GB (9,4) |
| Alto | Gemma 4 E4B | whisper-large-v3-turbo | `voxcpm2` | 8,4 GB e até 12,9 GB |

O texto e a voz podem ser online em qualquer sugestão, e aí não entram na soma. Numa placa de 8 GB, o Mínimo todo local cabe
com um jogo de até 2,6 GB de VRAM, com a tabela por camada do Gemma no disco (`docs/DESEMPENHO.md`). Com um jogo de 4 GB, use a
voz ou o texto online. Os modelos 3D ficam fora da conta.

## O motor de voz local

O motor baixa, abre, usa e fecha o [audio.cpp](https://github.com/0xShug0/audio.cpp) (Apache-2.0) num processo à parte
(`nucleo/src/voz/local.rs`). Ele abre na primeira fala, atende só em 127.0.0.1, fecha depois de 10 min parado ou junto com o
motor, e reabre se cair. São 3,8 GB para baixar com o `voxcpm2` e 2,6 GB com o `voxcpm2-leve` (o programa é o mesmo), de versões
fixas e conferidos por SHA-256 (`voz/pacote.rs`). Só um dos dois fica aberto por vez.

- **Placa NVIDIA obrigatória.** A biblioteca traz o código da série RTX 50, mas nenhuma placa dela foi testada. No processador
  são de 6 a 16 s por segundo de fala, então isso não é oferecido: sem placa, use uma voz online.
- **Qualidade:** Rápido (10 passos) ou Qualidade (25). O Automático mede uma fala curta ao abrir e fica em Qualidade se a placa
  gerar cada segundo de áudio em até 0,6 s. A escolha vale até fechar.
- **Placa que não acompanha:** o motor junta áudio antes de começar, para o som não picotar.
- **Fala desembestada:** para em cerca de quatro vezes a duração normal, com erro. Áudio vazio também é erro.

| Medido em 22/12/2026 | RTX 3080 Ti | GTX 1660 SUPER |
| --- | --- | --- |
| `voxcpm2`, 10 passos | 0,22 a 0,5 s por segundo de áudio | 0,86 a 1,4 |
| `voxcpm2`, 25 passos | ~1,0 com a placa ocupada | não medido |
| `voxcpm2-leve`, 10 passos | 0,2 a 0,27 | 0,84 a 1,1 |
| `voxcpm2-leve`, 25 passos | 0,4 | ~1,7 |
| Primeiro som, 10 passos | 0,12 a 0,3 s | ~0,6 s; ~2 s na primeira fala de cada emoção |

## Ligar outro motor local

Implemente `voz::MotorDeVoz` (nome, memória, dispositivo e `falar`, que entrega pedaços e confere `cancelado`) e chame
`Voz::encaixar` no início do motor. O nível sai da memória declarada. `voz/falso.rs` é o exemplo usado nos testes.

## Provedores

Conferidos na documentação oficial em 22/12/2026.

| Provedor | Modelos com emoção | Preço | Observação |
| --- | --- | --- | --- |
| ElevenLabs | `eleven_v4`, `eleven_v4_turbo`, `eleven_v3` | US$ 0,08 por mil caracteres (Turbo: 0,04) | O sotaque é o da voz escolhida na conta |
| Google | `gemini-3.8-flash-tts`, `gemini-3.8-flash-lite-tts` | ~US$ 0,00225 por 10 s (Lite: ~0,0015); dobra em 01/01/2027 | Mesma chave da conversa. No plano gratuito, o texto pode ser usado para melhorar os produtos |
| Azure | `MAI-Voice-2.1-Flash`, `MAI-Voice-2.1` | não encontrado na página | Prévia pública. Não é servido no Brasil. Vozes pt-BR próprias |

A OpenAI ficou de fora porque a API de voz dela desliga em 06/01/2027.

Fontes: [ElevenLabs, fala em fluxo](https://elevenlabs.io/docs/api-reference/text-to-speech/stream) e
[preços](https://elevenlabs.io/pricing/api); [Gemini, geração de fala](https://aistudio.google.com/docs/speech-generation);
[Azure, MAI-Voice](https://learn.microsoft.com/en-us/azure/ai-services/speech-service/mai-voices) e
[REST](https://learn.microsoft.com/en-us/azure/ai-services/speech-service/rest-text-to-speech).
