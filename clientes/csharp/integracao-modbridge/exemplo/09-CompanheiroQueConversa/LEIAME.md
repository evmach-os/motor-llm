# 09 — Companheiro que conversa

A **Lia** segue o jogador e conversa de verdade: quando o jogador interage com ela ou escreve no chat, a fala sai
do **motor-llm** (o app `EvMachMotorLLM.exe`, que roda o modelo nesta máquina). A ação **olhar-a-tela** faz ela
comentar o que está na tela do jogo, pela captura do bridge.

O motor é **opcional**: sem ele, a Lia responde frases prontas e o projeto roda igual — inclusive contra o `mock`.

| Pasta | O que faz |
|---|---|
| `Principal/ChamarLia.cs` | chama a Lia, faz ela seguir o jogador e avisa no log se o motor está no ar |
| `Compartilhado/Lia.cs` | a personagem: a persona (system prompt) e a fala (modelo ou frase pronta) |
| `Eventos/companion.interact/AoInteragir.cs` | o jogador interagiu: ela olha e responde |
| `Eventos/player.chat/AoEscrever.cs` | o jogador escreveu no chat: ela responde |
| `Acoes/Assincronas/OlharATela.cs` | ela comenta o que está na tela (motor + `media.screen`) |

Capacidades: `companion.spawn`, `companion.control`; `media.screen` só para olhar a tela. O motor-llm usa a sessão
`lia-<id>` — a conversa continua entre um hot reload e outro.
