# motor-llm: instruções para a IA que trabalha neste repositório

Resumo do que [CONTRIBUTING.md](CONTRIBUTING.md) e [docs/VERSOES.md](docs/VERSOES.md) já dizem. Vale o que está lá.

## O que mora onde

| Repositório | O que mora nele |
| --- | --- |
| `motor-llm` (este) | A IA local: modelos, voz, transcrição, imagem e 3D |
| `modbridge` | O programa, o bridge, o Studio e tudo o que serve a mais de um jogo |
| `modbridge-conectores` | Um conector por jogo |

Os três ficam lado a lado, na mesma pasta.

- **Se a mudança é do vizinho, faça lá**, e siga o `AGENTS.md` dele. Procure só um nível acima, por esses nomes, e confira pelo endereço do git.
- Ler, alterar e testar no vizinho já é permitido: avise a pessoa. Commit, push e publicação continuam só a pedido, em cada um.
- Não desfaça nem misture o que estiver lá sem commit. Se o vizinho não estiver baixado, diga qual falta; não baixe sem a pessoa pedir.

## Regras do código

- Telas, comentários e documentação em português do Brasil.
- `.\rodar.ps1 -Acao testes`: testes, clippy sem avisos, build e lint das telas. Diga o que você conseguiu rodar.
- Um modelo novo precisa bater com a implementação oficial: [PROTOTIPO.md](PROTOTIPO.md).
- `protocolo/proto/motorllm.proto` só cresce: não mude nem reaproveite números de campos. O ModBridge tem uma cópia dele.
- Nada sai do computador sem passar pelo aceite dos modelos online.
- Nunca envie pesos de modelos, chaves, nem voz ou imagem de pessoas sem autorização.

## Que modelo usar

Definido por quem mantém o projeto, para qualquer computador. É uma preferência: se o modelo não estiver disponível, siga com o que houver e avise.

| Tarefa | Claude | Outra IA |
| --- | --- | --- |
| Difícil: achar a causa de um defeito, portar um modelo, bater com a implementação oficial, desempenho na placa de vídeo, decidir o desenho e conferir uma entrega | Opus 5.6 | O mais capaz para código |
| Bem definida: textos, telas simples, documentação, notas da versão, rodar testes, mudança repetida já decidida | Sonnet 5.6 | O rápido e mais barato |

- Ao passar uma tarefa a outro agente, escolha por esta tabela. No Claude Code já existem dois: `tarefa-dificil` (Opus) e `tarefa-definida` (Sonnet).
- Na dúvida, ou se a causa ainda não é conhecida, é difícil. Se a tarefa definida travar ou a causa for outra, ela volta para o modelo mais capaz.
- Não troque o modelo de uma tarefa no meio: quem já conhece o problema termina. Quem confere a entrega é o modelo mais capaz.
- Saiu uma versão mais nova da mesma linha? Use a mais nova.

## Quantas frentes em paralelo

Não há número fixo: quem coordena decide pela folga da máquina e pelo que está parado na fila.

- **Meça antes de abrir outra frente**, por uns 10 segundos e com o trabalho normal rodando: processador, memória livre, placa de vídeo e disco. No Windows: `Get-CimInstance Win32_Processor` (`LoadPercentage`), `Get-CimInstance Win32_OperatingSystem` (`FreePhysicalMemory`) e `nvidia-smi`.
- **Há folga** com o processador abaixo de 60%, pelo menos 8 GB de memória livre e disco para mais uma compilação: abra uma frente e meça de novo. Sem folga, não abra; se a máquina ficar lenta para a pessoa, reduza.
- **Mais uma só ajuda se tiver o que fazer sem esperar.** Se todas esperam a mesma coisa, diminua a fila em vez de abrir outra.
- Cada frente tem os seus arquivos. Duas não mexem no mesmo trecho ao mesmo tempo; o arquivo disputado passa por quem coordena.
- **Uma compilação pesada por vez e um modelo grande na placa de vídeo por vez**, com fila entre as frentes. Medida de desempenho roda sozinha.
- Um limite que a pessoa der vale mais que esta conta. Diga a ela quantas frentes há e o que segura cada uma.

### Junte os testes que esperam

- Antes de carregar um modelo, veja o que as outras frentes têm para provar nele e **faça tudo o que couber na mesma carga**.
- Use uma versão só, com tudo o que já entrou no código principal. O que ainda está numa cópia não entra.
- Cada teste diz do que precisa, quanto demora, e deixa tudo como achou. Primeiro os que pedem o estado intocado; por último os que podem derrubar o programa.
- Um que falha não impede os outros. Se o programa cair, o suspeito roda sozinho depois.
- Ficam separados: comparação com outra versão, medida de desempenho e gravação de imagem para mostrar.
- O resultado sai numa lista só: provado, falhou ou não deu para ver, com a prova.
