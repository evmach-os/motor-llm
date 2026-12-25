# Baixar modelos e reservar memória pelo contrato (protocolo 8)

## Baixar modelos

`Baixaveis`, `Baixar` e `CancelarBaixar` valem para todas as funções: `texto`, `transcricao`, `voz`, `3d`, `imagem`, `musica`,
`efeito`, `video` e `movimento`. A mesma lista aparece em **Modelos › Locais**, em "Modelos recomendados".

- **Continua de onde parou**, também depois de fechar o motor. Fechar o fluxo não cancela.
- **Integridade:** cada arquivo é conferido pelo SHA-256 antes de ganhar o nome final. Nos modelos de texto o SHA-256 é o que o
  Hugging Face publica para os arquivos grandes; dos pequenos (configuração, tokenizador) só se confere o tamanho.
- **Espaço em disco** é conferido antes. Se falta, o motivo é `sem_disco`.
- **Um por vez**, em todas as funções. O próximo espera em `na_fila`. A fila fica em disco e continua ao abrir o motor.
- **Pausar** (na tela) guarda o que já veio. No contrato, um pausado aparece como `cancelado`; `Baixar` continua dali.
- **Hugging Face:** o token gravado em Configurações vale para todas as funções. Se o site não publica o SHA-256 de um arquivo que
  você adicionou, só o tamanho é conferido; um Whisper sem SHA-256 é recusado.

### O aceite da licença

O motor é quem confere. Se `versao_licenca` não está vazia e `licenca_ja_aceita` é falso, `Baixar` só começa com `licenca_aceita` igual à
versão de agora; senão, responde `FAILED_PRECONDITION` com o motivo `licenca_nao_aceita`. A versão muda quando muda o texto mostrado ou
o endereço da licença, e aí o aceite é pedido de novo.

**Mostre a licença a uma pessoa antes de mandar o aceite.** Um agente de IA não pode aceitar por ela. O aceite fica em
`dados\aceites.json`, com a data e a `origem`. Quem já tinha aceitado uma licença na tela Imagens não é perguntado de novo.

`uso_comercial` e `restricao` resumem a licença para a tela. Não a substituem.

| `uso_comercial` | Modelos |
|---|---|
| `livre` | Apache 2.0, MIT e OpenMDW: a maioria dos de texto, Whisper, VoxCPM2, Z-Image, Qwen-Image 2512 e Edit 2511, TripoSR, ACE-Step, MOSS-SoundEffect |
| `com_limite` | Llama 3.2, LFM3, Pony V6 XL, MiniMax-H3-Image, LTX-2.3, TRELLIS.2 (pela licença do DINOv3) |
| `proibido` | Qwen-Image 2.1 e 2.1 Turbo |
| `desconhecido` | os que você adicionou e cuja licença não deu para identificar |

```csharp
var lista = await llm.ListDownloadsAsync("musica");
var m = lista.Models.First(x => x.IsRecommended);
// se m.NeedsLicense: mostre m.License, m.Restriction e m.LicenseUrl, e só siga se a pessoa aceitar
await llm.DownloadModelAsync(m.Function, m.Id, acceptedLicense: m.LicenseVersion, progresso);
```

## Adicionar um modelo seu

Em **Modelos › Locais**, use **Adicionar modelo**. Serve um repositório do Hugging Face ou uma pasta ou arquivo do computador. O motor lê
só a configuração e o começo dos pesos, preenche os campos e mostra o que não descobriu. Se não puder rodar o modelo, diz o motivo antes
de baixar.

| Função | Famílias aceitas |
|---|---|
| Texto e visão | Gemma 4, Qwen3.5 e LFM, em safetensors |
| Audição | Whisper `ggml` |
| Imagem | Z-Image, Qwen-Image, Qwen-Image-Edit e SDXL |
| Áudio | VoxCPM2, ACE-Step 1.5 Turbo e MOSS SoundEffect, em GGUF |
| Modelagem 3D | TripoSR e TRELLIS.2 |

Vídeo e animação usam só os modelos do catálogo.

- **Deste computador:** o motor usa os arquivos de onde estão, sem copiar. **Tirar da lista** nunca apaga nada seu.
- **TRELLIS.2 do computador** precisa estar no mesmo disco (NTFS) da pasta de dados do motor.
- **Formato do modelo e do cache** são campos separados, só em texto e visão. O modelo parado é relido ao trocar; em uso, a troca vale
  na próxima carga, e a tela avisa. Nas outras funções, outro formato é outro download.

No contrato (v9), `Baixavel` traz `origem`, `habilidades`, `formato` e `formatos`. A lista fica em `dados\cadastro.json`.

## Reservar memória

Um jogo reserva VRAM e RAM com `Reservar`. Vale enquanto o fluxo estiver aberto: fechar, cair ou encerrar o programa solta na hora.

```csharp
await using var reserva = await llm.ReserveMemoryAsync(vramBytes: 6L << 30, ramBytes: 4L << 30);
await reserva.WaitGrantedAsync();   // a memória já está livre
```

1. O motor tira da memória o que é dele, um de cada vez: primeiro os modelos parados, depois a transcrição e a voz. Um modelo em uso termina o
   pedido antes. `esperando` diz por quem se espera.
2. Enquanto a reserva existe, nada do motor ocupa aquela parte:
   - **texto:** responde pela RAM, com os pesos que já estão lá, e volta para a placa quando couber;
   - **imagem, 3D e som:** a tarefa usa outra placa ou espera, dizendo isso na etapa;
   - **voz:** não abre, e o padrão passa para a reserva da função;
   - **transcrição:** espera, se a RAM reservada fizer falta.
3. O que o jogo passa a ocupar é descontado da reserva: ela não conta duas vezes. Para isso, o motor compara o que os outros
   programas usam agora com o que usavam quando a reserva chegou. A parte dele vem dos contadores do Windows; se eles não
   responderem, a reserva continua inteira.

`evengia-runtime.exe` e `evengia-editor.exe` também estão na lista de jogos de **Configurações**. Se você já mudou essa lista, ela
não é alterada. As reservas abertas aparecem em **Conexões**.

**Limites:** se o jogo soltar parte da memória sem fechar a reserva, essa parte volta a ficar guardada para ele. Um programa qualquer que
abra depois da reserva e use a placa também é contado como uso do jogo.

## Não verificado

Nada disto foi exercitado num computador com jogo aberto: a leitura dos contadores da placa, a saída dos modelos com pedidos em
andamento e o tempo até `atendida` ficam para o teste final.
