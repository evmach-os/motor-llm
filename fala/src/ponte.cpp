// A ponte entre o Rust e o whisper.cpp: poucas funções C com tipos simples. Assim o Rust não depende do layout de
// `whisper_full_params` (que muda entre versões) e o build não precisa de bindgen/libclang.
#include "whisper.h"
#include "aneforge/whisper-aneforge.h"

#include <algorithm>
#include <cmath>
#include <cstring>
#include <string>

extern "C" {

// O whisper.cpp 1.9.6 chama sempre este codificador da Apple, que abre uma biblioteca indicada por variável de
// ambiente. Aqui ele não existe: "indisponível", e o Whisper segue no codificador de CPU.
struct whisper_aneforge_context * whisper_aneforge_init(const char *) { return nullptr; }
void whisper_aneforge_encode(struct whisper_aneforge_context *, int64_t, int64_t, const float *, float *) {}
void whisper_aneforge_free(struct whisper_aneforge_context *) {}

struct fala_resultado {
    float confianca;   // média da probabilidade dos tokens de texto
    float sem_fala;    // probabilidade de "não há fala" que o Whisper deu ao trecho
    int idioma;        // whisper_lang_id
};

static void calado(enum ggml_log_level, const char *, void *) {}

void * fala_abrir(const char * caminho) {
    whisper_log_set(calado, nullptr);
    whisper_context_params p = whisper_context_default_params();
    p.use_gpu = false;
    p.flash_attn = true;
    return whisper_init_from_file_with_params(caminho, p);
}

void fala_fechar(void * ctx) {
    whisper_free(static_cast<whisper_context *>(ctx));
}

int fala_idioma(const char * nome) {
    return whisper_lang_id(nome);
}

const char * fala_nome_idioma(int id) {
    return whisper_lang_str(id);
}

// Probabilidade de o trecho não ter fala. O whisper.cpp a lê depois do prompt inteiro, onde ela é sempre ~0; o Whisper foi
// treinado para dá-la logo depois do token de início. Um passo do decodificador sobre o áudio já codificado.
static float sem_fala(whisper_context * ctx, int threads) {
    const whisper_token inicio = whisper_token_sot(ctx);
    if (whisper_decode(ctx, &inicio, 1, 0, threads) != 0) {
        return 0.0f;
    }
    const float * logits = whisper_get_logits(ctx);
    const int n = whisper_n_vocab(ctx);
    const float maior = *std::max_element(logits, logits + n);
    double soma = 0.0;
    for (int i = 0; i < n; i++) {
        soma += std::exp(static_cast<double>(logits[i] - maior));
    }
    return static_cast<float>(std::exp(static_cast<double>(logits[whisper_token_nosp(ctx)] - maior)) / soma);
}

// 0 = ok, 1 = falhou ou foi cancelada, 2 = o texto não coube (não acontece com 28 s de fala em 8 KB).
int fala_transcrever(void * ctx_, const float * amostras, int n, const char * idioma, const char * vocabulario, int threads,
                     int contexto_audio, bool (*cancelada)(void *), void * dados, char * texto, int capacidade, fala_resultado * r) {
    auto * ctx = static_cast<whisper_context *>(ctx_);
    whisper_full_params p = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    p.n_threads = threads;
    p.language = idioma;
    p.initial_prompt = vocabulario;
    p.audio_ctx = contexto_audio;
    p.no_context = true;
    p.no_timestamps = true;
    p.single_segment = true;
    p.suppress_blank = true;
    p.suppress_nst = true;
    p.greedy.best_of = 1;
    // sem novas tentativas com temperatura: no ruído elas inventam texto e multiplicam o tempo
    p.temperature_inc = 0.0f;
    // ninguém fala mais que isto: numa repetição sem fim, para cedo
    p.max_tokens = 16 + n / WHISPER_SAMPLE_RATE * 12;
    p.print_progress = false;
    p.print_realtime = false;
    p.print_timestamps = false;
    p.abort_callback = cancelada;
    p.abort_callback_user_data = dados;
    if (whisper_full(ctx, p, amostras, n) != 0) {
        return 1;
    }
    std::string saida;
    float soma = 0.0f;
    int tokens = 0;
    const whisper_token fim = whisper_token_eot(ctx);
    for (int i = 0; i < whisper_full_n_segments(ctx); i++) {
        saida += whisper_full_get_segment_text(ctx, i);
        for (int j = 0; j < whisper_full_n_tokens(ctx, i); j++) {
            if (whisper_full_get_token_id(ctx, i, j) < fim) {
                soma += whisper_full_get_token_p(ctx, i, j);
                tokens++;
            }
        }
    }
    if (static_cast<int>(saida.size()) >= capacidade) {
        return 2;
    }
    std::memcpy(texto, saida.c_str(), saida.size() + 1);
    r->confianca = tokens > 0 ? soma / tokens : 0.0f;
    r->idioma = whisper_full_lang_id(ctx);
    r->sem_fala = sem_fala(ctx, threads);
    return 0;
}

}
