# whisper.cpp vendorizado

Cópia sem alterações da versão **v1.9.6** de <https://github.com/ggml-org/whisper.cpp> (licença MIT, `LICENSE`), só
com o que o backend de CPU x86-64 precisa: `include/whisper.h`, `src/whisper*`, `ggml/include` e `ggml/src` (base +
`ggml-cpu`). Ficaram de fora os backends de placa de vídeo, os exemplos e as ligações com outras linguagens.

Para atualizar: baixar a versão nova, copiar os mesmos arquivos, trocar os números em `../build.rs` e rodar
`cargo test -p fala`.
