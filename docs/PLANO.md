# Plano: o que falta

> Revisto em 01/01/2027. Só o que não está feito ou espera uma decisão. O que já foi feito está no histórico do git.
> Nada aqui tem ordem nem data: quem decide é a pessoa.

## Falta fazer

| O que | Por quê |
| --- | --- |
| Qwen e LFM3 com a conta inteira na placa | Hoje vão parte por parte, e o processador espera |
| Família do Llama inteira na placa, como o Gemma | A decisão de NPC leva de 1,4 a 5,9 s; cairia para frações de segundo |
| Rodar na placa sem a cópia dos pesos na RAM | Um modelo de 3 GB na placa ocupa 3 GB também na RAM |
| Ouvir com o Gemma 4 (áudio nativo) | O contrato já reserva o lugar |
| "Medir nesta máquina" | Recomendar modelos com os números do computador da pessoa |
| Modelos de texto em GGUF | Adiado em 23/12/2026 |
| Trocar o cliente C# daqui (`clientes/csharp`) pelo do ModBridge e refazer o `validar-integracao.ps1` | A cópia do ModBridge é a que vale (decidido em 01/01/2027). Até lá, o script não passa |
