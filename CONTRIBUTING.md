# Como contribuir com o motor-llm

Correções, modelos novos, documentação e relatos de problema são bem-vindos. Para algo grande, abra antes uma
[issue](https://github.com/evmach-os/motor-llm/issues/new/choose) para combinarmos o caminho.

## Preparar

Windows 10/11 de 64 bits, com:

- Rust estável (MSVC) e o Visual Studio Build Tools com C++ e CMake;
- Node.js 22 ou mais novo, com o Corepack (`corepack enable`);
- opcional: placa NVIDIA com driver 580 ou mais novo. O CUDA Toolkit só é preciso para mudar os kernels.

```powershell
.\rodar.ps1 -Acao portable   # gera portable\EvMachMotorLLM.exe
.\rodar.ps1 -Acao testes     # testes, clippy, build e lint das telas
```

Alguns testes usam modelos baixados e são pulados ou falham sem eles. Diga no pull request o que você conseguiu rodar.

## Regras do código

- O texto das telas, os comentários e a documentação são em português do Brasil.
- `cargo clippy` sem avisos e telas sem erro de lint.
- Um modelo novo precisa bater com a implementação oficial. O passo a passo está em [PROTOTIPO.md](PROTOTIPO.md).
- O contrato (`protocolo/proto/motorllm.proto`) só cresce: não mude nem reaproveite números de campos.
- Nada sai do computador sem passar pelo aceite dos modelos online.
- Nunca envie pesos de modelos, chaves, nem voz ou imagem de pessoas sem autorização.

## Pull request

Um assunto por pull request, com o motivo e o que foi testado. Aceite o [acordo de contribuição](CLA.md) e siga o
[código de conduta](CODE_OF_CONDUCT.md). Falhas de segurança vão por [SECURITY.md](SECURITY.md).
