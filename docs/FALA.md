# Fala para texto (contrato v5)

O motor transcreve trechos curtos de fala, **só neste computador e só no processador**: nenhuma VRAM é usada e nada sai pela
internet. Quem usa hoje é o ModBridge (tela Áudio).

## Contrato

| rpc | O que faz |
| --- | --- |
| `Fala` | Os modelos, o que está baixado, o andamento do download e se a CPU roda (precisa de AVX2) |
| `BaixarFala` | Começa a baixar um modelo (só quando a pessoa pede). Volta na hora |
| `Transcrever` | Um trecho de até 29 s, WAV ou PCM em qualquer taxa. Sem o modelo: `UNAVAILABLE` com motivo `modelo_ausente`. Cancelar a chamada para no meio |
| `DescarregarFala` | Tira o modelo da memória (também sai sozinho após 5 min parado) |

Quem chama já separou o trecho com fala; `Transcricao.descartada` diz quando o texto não deve ser usado. Nem o áudio nem o
texto vão para o disco, para o registro ou para o painel: o registro guarda só duração e tempo.

Sem `modelo` no pedido, vale o padrão da função (Configurações), ou a reserva dele enquanto o principal não está baixado
(`docs/VOZ.md`).

Em **Modelos › Locais › Audição**, **Carregar na memória** deixa o modelo pronto antes da primeira fala, e **Pré-carregar ao abrir o app** faz isso na abertura
(um só; ele não sai por ficar parado). Ali também dá para baixar, remover e adicionar outro Whisper (`ggml`). Os arquivos ficam em `dados\fala`, vêm de
uma versão fixa de `huggingface.co/ggerganov/whisper.cpp` e têm o SHA-256 conferido ao baixar e ao abrir.

## Por que Whisper pelo whisper.cpp

| Opção | Licença | Português | CPU no Windows | Decisão |
| --- | --- | --- | --- | --- |
| **Whisper + whisper.cpp 1.9.6** | MIT (código e pesos) | sim | sim, C++ puro, compila estático | **escolhido** |
| Whisper + faster-whisper | MIT | sim | exige Python e CTranslate2 | fora: o app é um executável só |
| Modelos de fala em ONNX (onnxruntime) | varia por modelo | varia | mais uma DLL grande para distribuir | fora |
| Áudio direto no Gemma 4 | Apache 2.0 | não avaliado | o motor ainda não tem a torre de áudio | futuro |

A tabela compara requisitos, não desempenho: só o Whisper foi medido aqui.

Os modelos são os quantizados oficiais: `small-q5_1` (190 MB, recomendado), `base-q5_1` (60 MB) e `large-v3-turbo-q5_0`
(574 MB, **não medido**). Medidas em português e com ruído: `docs/AUDIO.md` do ModBridge. Repetir:
`cargo run --release -p fala --example medir -- <modelo.bin> <pasta com .wav e .txt> [threads]`.

## Decisões na crate `fala`

- whisper.cpp **vendorizado** (`fala/whisper.cpp`, 4 MB, sem alterações) e compilado pela `cc`: basta o compilador C++ que o
  Rust já usa no Windows. Sem cmake, sem libclang, sem DLL.
- `audio_ctx` proporcional ao trecho: o Whisper sempre processaria 30 s. O mínimo é 512 posições; com 384 ou 256 ele passa a
  repetir palavras em trechos curtos (medido).
- Sem novas tentativas com temperatura: no ruído elas inventam texto e multiplicam o tempo.
- Probabilidade de não-fala calculada na ponte, logo após o token de início. A que o whisper.cpp devolve é lida depois do
  prompt inteiro e fica sempre perto de 0.
- `fala::motivo_para_descartar`: derruba frases típicas de legenda ("Amara.org"), repetições, só marcação ("[Música]"),
  não-fala provável e certeza abaixo de 0,31.
- No máximo 8 threads, para sobrar processador para o jogo.
