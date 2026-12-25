# Segurança

## Como avisar de uma falha

**Não abra uma issue pública.** Use o aviso privado do GitHub: [Security › Report a vulnerability](https://github.com/evmach-os/motor-llm/security/advisories/new).
Diga a versão, os passos para repetir e o que a falha permite. Nunca envie chaves de API, tokens ou dados de outras pessoas.

Só a versão mais recente do motor-llm recebe correções.

## O que mais interessa

- Dados saindo do computador sem o aceite dos modelos online.
- Chaves ou tokens aparecendo em telas, registros, exportações ou no contrato gRPC. Em `dados/`, eles ficam criptografados para o
  usuário do Windows (DPAPI).
- Acesso de fora da máquina. O gRPC e o painel atendem só em 127.0.0.1 e no named pipe, **sem senha**: qualquer programa do mesmo
  computador pode usar o motor. Isso é do projeto; não exponha as portas na rede.
- Arquivo de modelo, imagem, áudio ou `.zip` que faça o motor gravar fora da pasta dele ou executar código.
- Página da web conseguindo usar a API do painel, que confere `Host` e `Origin`.
