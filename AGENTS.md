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
