# VS Code: o chat e o agente com os modelos do motor

## Ligar

1. Com o EvMach Motor LLM aberto, vá em **Conexões › VS Code › Instalar no VS Code** (ou baixe o `.vsix` e use “Instalar do VSIX…”).
2. Recarregue o VS Code e escolha o modelo no seletor do chat. Se ele não aparecer, abra “Gerenciar modelos” e marque os do EvMach Motor LLM.

Os modelos baixados aparecem sozinhos, com o contexto, a visão e o suporte a ferramentas de cada um. O comando **Motor LLM: verificar a conexão** diz o que está errado quando algo falha.

Sem entrar no GitHub, o VS Code pode pedir um modelo para os títulos e resumos: aponte `chat.utilityModel` e `chat.utilitySmallModel` para um modelo daqui. As sugestões enquanto se digita são outro serviço do VS Code e não passam pela extensão.

## O que funciona

- **Anexos**: arquivos, pastas, seleções e imagens (só nos modelos que veem; nos outros, a imagem vira um aviso).
- **Ferramentas**: todas as do VS Code e as dos servidores MCP. O motor não tem limite de quantidade; o VS Code agrupa as que passam de 128 (`github.copilot.chat.virtualTools.threshold`). Cada ferramenta ocupa contexto: desligue as que não usa.
- **Pesquisa na internet**: a do motor (`busca_web`), se estiver ligada em Configurações.
- **Raciocínio**: `motorLlm.pensar` nas configurações do VS Code.

## Contexto e memória

A janela anunciada é o máximo do modelo, ou o que cabe na memória livre deixando a folga (2 GB; Configurações › *VRAM livre na conversa*). O cache dobra de tamanho quando enche (64k → 128k → 256k → 512k), então a conta é feita pelo próximo dobro.

A conversa é compactada quando:

- chega a **90% da janela**; ou
- o próximo dobro do cache **não deixaria a folga livre** na placa, mesmo com a janela do modelo longe do fim.

A medida é refeita a cada passo do agente. Ao compactar, o modelo escreve o objetivo, as decisões, os arquivos, onde parou e o **plano de etapas** (feitas e por fazer). Isso fica em `dados\memorias\<conversa>.md` e entra no lugar do começo da conversa; as mensagens recentes ficam inteiras. Cada compactação atualiza o plano anterior.

O próprio VS Code também resume a conversa no modo agente, por volta de 80% da janela. Quando ele chega primeiro, o resumo dele é gravado na mesma pasta.

Com **usar a RAM quando a placa encher** desligado, o modelo só usa a placa: se nem compactado couber, o pedido termina com um aviso.

## Outros programas

A API segue o formato da OpenAI em `http://127.0.0.1:47951/v1` (`/models`, `/chat/completions`), com qualquer chave. Só atende esta máquina e recusa páginas da web. A porta muda em Configurações.
