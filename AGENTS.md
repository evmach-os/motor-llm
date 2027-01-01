# motor-llm: instruções para a IA que trabalha neste repositório

Valem para qualquer IA. Leia antes de planejar, de escrever código e de passar uma tarefa a outro agente (copie para ele o que se aplica: ele não vê a conversa).
Como preparar o computador: [CONTRIBUTING.md](CONTRIBUTING.md). Como lançar: [docs/VERSOES.md](docs/VERSOES.md).

**O tamanho do processo.** Isto é um programa de IA local, para usar no próprio computador. Queremos o melhor resultado possível, com o processo mais leve que dê conta. Na dúvida entre mais uma conferência e deixar a pessoa
usar, deixe usar. Estas regras valem por cima de preferências gerais que peçam listas completas, provas ou testes para tudo.

## 1. O que mora onde

| Repositório | O que mora nele |
| --- | --- |
| `motor-llm` (este) | A IA local: modelos, voz, transcrição, imagem e 3D |
| `modbridge` | O programa, o bridge, o Studio e o **Kit**, que é tudo o que serve a mais de um jogo |
| `modbridge-conectores` | Um conector por jogo |

Os três ficam lado a lado, na mesma pasta.

- **Se a mudança é do vizinho, faça lá**, e siga o `AGENTS.md` dele. Procure só um nível acima, por esses nomes, e confira pelo endereço do git.
- Ler, alterar e testar no vizinho já é permitido: avise a pessoa. Commit, push e publicação continuam só a pedido, em cada um.
- Não desfaça nem misture o que estiver lá sem commit. Se o vizinho não estiver baixado, diga qual falta; não baixe sem a pessoa pedir.

## 2. Regras do código

- Antes de criar, procure se já existe. Existe quase pronto? Amplie, não copie.
- Um modelo novo precisa bater com a implementação oficial: [PROTOTIPO.md](PROTOTIPO.md). Essa conferência não se dispensa: modelo errado responde, e responde mal.
- `protocolo/proto/motorllm.proto` só cresce: não mude nem reaproveite números de campos. O ModBridge tem uma cópia dele.
- `cargo clippy` sem avisos e telas sem erro de lint. Tudo de uma vez: `.\rodar.ps1 -Acao testes`.
- Telas, comentários e documentação em português simples.

## 3. Cuidados

- Commit, push e tag só quando a pessoa pedir. Uma tag publica para todo mundo.
- Nada sai do computador sem passar pelo aceite dos modelos online.
- Nunca envie pesos de modelos, chaves, nem voz ou imagem de pessoas sem autorização.
- As conversas, os modelos baixados e as opções da pessoa nunca são apagados nem alterados por um teste.

## 4. Que modelo usar

É uma preferência: se o modelo não estiver disponível, siga com o que houver e avise.

| Tarefa | Claude | Outra IA |
| --- | --- | --- |
| Difícil: achar a causa de um defeito, portar um modelo, bater com a implementação oficial, desempenho na placa de vídeo, decidir o desenho e conferir uma entrega | Opus 5.6 (`tarefa-dificil`) | O mais capaz para código |
| Bem definida: textos, telas simples, documentação, notas da versão, rodar testes, mudança repetida já decidida | Sonnet 5.6 (`tarefa-definida`) | O rápido e mais barato |

- A tabela diz o modelo de quem **já foi escolhido** pela regra 5. Ela não manda abrir agente.
- Na dúvida, ou sem a causa conhecida, é difícil. Não troque o modelo no meio da tarefa. Saiu versão mais nova da mesma linha? Use a mais nova.

## 5. Quem faz: a principal ou um agente

A principal é a IA que fala com a pessoa. **O normal é ela fazer direto:** cada agente gasta o dinheiro de quem usa e não vê a conversa.

| Situação | Quem faz |
| --- | --- |
| Achar a causa, decidir o desenho, mexer em código que várias partes usam | Principal |
| Tarefa curta, ou em que o próximo passo depende da resposta | Principal |
| Juntar o código, carregar modelo grande, conferir a entrega | Sempre a principal |
| Uma parte grande, sem arquivo em comum com outra frente | Agente do modelo mais capaz, na cópia dele |
| Trabalho longo, repetido e já decidido | Agente do modelo mais barato |
| Ler muitos arquivos para tirar uma conclusão só | Agente que só lê |

- **No máximo 2 agentes ao mesmo tempo**, a não ser que a pessoa peça mais, e só com folga: processador abaixo de 60% e 8 GB de memória livre. Acabou, feche.
- **Uma sessão só por pasta.** Antes de escrever, veja se há outra mexendo nela. Se houver, a segunda só lê ou trabalha em outra cópia.
- **Uma compilação pesada por vez e um modelo grande na placa de vídeo por vez**, com fila. Medida de desempenho roda sozinha.
- **O agente recebe por escrito:** o objetivo; os arquivos dele e os que não pode tocar; o que já se sabe e o que já foi descartado; quando acabou; e que não faz commit.
- **Ele devolve uma vez só, no fim:** o que mudou por arquivo, o resultado real dos testes, o que é suposição e o que falta. A principal confere no código antes de repassar.

## 6. Do pedido ao pronto

1. **Faça** a mudança, com uma regra que valha para todos os parecidos, e não um conserto por caso. Levantar tudo o que existe só quando a regra precisar.
2. **Teste o essencial.** Teste automático só para o que quebra fácil ou já quebrou: o contrato com o ModBridge, a conta de um modelo, o que fica guardado e a atualização. Mudança pequena, texto e tela simples não
   pedem teste novo. Rode só os do que mudou, uma vez; o GitHub roda o resto.
3. **Carregue o modelo uma vez** e veja se responde certo, com a versão final. Junte nessa carga o que mais estiver esperando por ele. Não precisa de roteiro nem ensaio.
   Se não der para carregar, siga e diga que não foi visto.
4. **Publique quando a pessoa pedir**, somando 1 ao último número da versão, sem `-beta`. As notas dizem o que não foi testado.
5. **Deu errado no uso?** A pessoa manda o registro, e se conserta.

**O que não pode falhar**, e por isso merece cuidado mesmo que demore: não perder nada da pessoa, nada sair do computador sem aceite, não travar o computador nem a placa, o contrato com o ModBridge, e instalar e atualizar.
O resto pode sair com defeito pequeno conhecido, dito nas notas.

### Quando algo dá errado

- Primeiro veja se o teste criou mesmo a situação e se a versão era a certa. Depois ache a causa no código. Diga "suspeita" enquanto for suspeita.
- **Falhou duas vezes?** Pare e conte à pessoa: o que tentou, o que acha que é e o que recomenda. Ela decide se vale insistir.
- O conserto que não resolveu sai do código antes do próximo. Não repita o que já passou, a não ser que aquele código mude.

### Uma frente por vez, e o que é pendência

- Faça uma parte grande por vez, e entregue quando ela servir para usar. Quem decide a ordem é a pessoa.
- **Pendência é só o que não está feito, ou o que espera uma decisão ou permissão da pessoa.** Ela usar, testar ou mandar a alguém não é pendência. O que ficou pronto sai do plano.

### O que dizer à pessoa

- Curto: o que mudou para quem usa, o que não foi testado e o que ela precisa decidir. Mudou a imagem ou a tela? Mostre a foto.
- **Falta fazer**, **falta testar** e **visto funcionando** são coisas diferentes. Essas três bastam. Não diga que funciona o que nunca foi visto funcionando.
