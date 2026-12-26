# Licença do motor-llm

Copyright (C) 2026 Evmach Tecnologia Ltda

O motor-llm tem **licença dupla**. Escolha uma:

1. **AGPL-3.0** (`AGPL-3.0-only`), no arquivo [LICENSE](LICENSE). É livre e gratuita, também para uso comercial. Quem distribui
   o programa, modificado ou não, ou oferece uma versão modificada pela rede, precisa entregar o código-fonte dela sob a mesma
   licença.
2. **Licença comercial da Evmach Tecnologia Ltda**, para quem quer usar o código num produto fechado, sem as obrigações da AGPL. Para pedir,
   abra uma [issue](https://github.com/evmach-os/motor-llm/issues/new/choose) com o assunto "Licença comercial", sem dados confidenciais.

Este resumo não substitui o texto das licenças.

## Permissões adicionais

Com base na seção 7 da AGPL-3.0, a Evmach Tecnologia Ltda acrescenta estas permissões ao código dela neste repositório:

- **Programas que só conversam com o motor** pelo contrato gRPC (named pipe ou TCP) ou pela API do painel são obras separadas. A
  AGPL do motor não alcança o código deles.
- **O contrato e o cliente C#** (`protocolo/proto/motorllm.proto` e `clientes/csharp/`) podem ser usados e copiados em qualquer
  programa, de qualquer licença, mantendo o aviso de copyright.
- **Bibliotecas do sistema e da placa:** é permitido combinar e distribuir o motor com o WebView2 da Microsoft e com o driver e o
  CUDA Runtime da NVIDIA, cada um sob a própria licença.
- **O que você gera** (textos, vozes, modelos 3D) não fica sob a AGPL por ter sido feito com o motor. Valem as regras do modelo usado.


Quem modifica o programa pode manter ou retirar estas permissões na própria versão.

## O que não está incluído

- **Terceiros:** o código e as bibliotecas de outros autores seguem as licenças deles, em
  [AVISOS-DE-TERCEIROS.txt](AVISOS-DE-TERCEIROS.txt) e [LICENCAS-DEPENDENCIAS.txt](LICENCAS-DEPENDENCIAS.txt). Os modelos de IA
  não vêm no repositório, e cada um tem a sua licença.
- **Marca:** o nome EvMach, da Evmach Tecnologia Ltda, os logotipos e os ícones não são licenciados pela AGPL. Uma versão modificada precisa de outro nome
  e outro logotipo.

O programa é entregue sem garantia, nos termos das seções 15 e 16 da AGPL-3.0.
