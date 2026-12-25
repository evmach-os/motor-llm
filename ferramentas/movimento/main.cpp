// movimento.exe: o vídeo de uma pessoa em esqueleto animado, com o gem-x.cpp e o SAM 3D Body (sam3d.cpp).
//
// Uma etapa por execução, chamada pelo motor (nucleo/src/movimento). Cada processo carrega um modelo só e, ao sair,
// devolve toda a memória da placa:
//
//   movimento detectar YOLOX SAIDA                          quadros → as pessoas de cada quadro
//   movimento pontos   VITPOSE CAIXAS SAIDA                 quadros → 77 pontos do corpo por quadro
//   movimento corpo    DINOV3 POSE MHR CAIXAS SAIDA         quadros → a leitura do corpo, 1024 números por quadro
//   movimento animar   GEMX PONTOS CAIXAS CORPO|- LARGURA ALTURA PES SUAVIZAR SAIDA
//
// Opção em todas: --placa "nome" (a placa em Vulkan; sem ela, a primeira).
// Os quadros vêm pela entrada padrão: largura e altura (u32) e os bytes RGB, um atrás do outro, até o fim do cano.
// Na saída padrão, uma linha "Q n" por quadro pronto. Erro: uma linha "ERRO ..." em stderr e código 1.
// Arquivos: números de 4 bytes, na ordem do processador (little-endian). CAIXAS: x0,y0,x1,y1 por quadro.
#include "gemx.h"
#include "sam3d_model.h"
#include "ggml-backend.h"
#include "gguf.h"
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#endif

namespace {
constexpr uint32_t JUNTAS = 77, JANELA = 120, SOBRA = 30;
char erro[512];

[[noreturn]] void falhar(const std::string &m) { throw std::runtime_error(m); }
void gemx(gemx_status s) { if (s != GEMX_OK) falhar(erro); }
void s3d(s3d_status s) { if (s != S3D_OK) falhar(erro); }
void andar(uint32_t n) { std::printf("Q %u\n", n); std::fflush(stdout); }

struct quadro {
    uint32_t largura = 0, altura = 0;
    std::vector<uint8_t> rgb;
};

bool ler_quadro(quadro &q) {
    uint32_t lado[2];
    const size_t veio = std::fread(lado, 1, sizeof lado, stdin);
    if (!veio) return false;
    if (veio != sizeof lado) falhar("quadro cortado");
    if (lado[0] < 8 || lado[1] < 8 || lado[0] > 16384 || lado[1] > 16384 || uint64_t(lado[0]) * lado[1] > 16'000'000)
        falhar("tamanho de quadro inválido");
    q.largura = lado[0]; q.altura = lado[1];
    q.rgb.resize(size_t(lado[0]) * lado[1] * 3);
    if (std::fread(q.rgb.data(), 1, q.rgb.size(), stdin) != q.rgb.size()) falhar("quadro cortado");
    return true;
}

template <class T> std::vector<T> ler(const std::string &caminho) {
    std::ifstream e(caminho, std::ios::binary | std::ios::ate);
    if (!e) falhar("não deu para abrir " + caminho);
    const auto bytes = static_cast<uint64_t>(e.tellg());
    if (!bytes || bytes % sizeof(T)) falhar("arquivo de tamanho inesperado: " + caminho);
    std::vector<T> v(bytes / sizeof(T));
    e.seekg(0);
    if (!e.read(reinterpret_cast<char *>(v.data()), static_cast<std::streamsize>(bytes))) falhar("leitura de " + caminho);
    return v;
}

class saida {
    std::ofstream s_;
public:
    explicit saida(const std::string &caminho) : s_(caminho, std::ios::binary | std::ios::trunc) {
        if (!s_) falhar("não deu para gravar " + caminho);
    }
    template <class T> void por(const T *v, size_t n) {
        s_.write(reinterpret_cast<const char *>(v), static_cast<std::streamsize>(n * sizeof(T)));
        if (!s_) falhar("não deu para gravar: o disco está cheio?");
    }
    template <class T> void por(const std::vector<T> &v) { por(v.data(), v.size()); }
    void fechar() { s_.close(); if (!s_) falhar("não deu para terminar de gravar"); }
};

/// A placa pelo nome. Com uma placa que não existe no Vulkan, erro: rodar noutra seria estourar a memória dela.
uint32_t achar_placa(const std::string &nome) {
    auto reg = ggml_backend_reg_by_name("Vulkan");
    const size_t n = reg ? ggml_backend_reg_dev_count(reg) : 0;
    if (!n) falhar("nenhuma placa com Vulkan: atualize o driver de vídeo");
    if (nome.empty()) return 0;
    for (size_t i = 0; i < n; ++i)
        if (nome == ggml_backend_dev_description(ggml_backend_reg_dev_get(reg, i))) return uint32_t(i);
    falhar("a placa \"" + nome + "\" não aparece no Vulkan: atualize o driver de vídeo");
}

struct programa {
    std::string eu, placa;
    gemx_session_config config(const std::string &modelo, uint32_t cache) const {
        return {modelo.c_str(), eu.c_str(), "Vulkan", "", achar_placa(placa), 4, cache};
    }
};

/// O recorte quadrado do GEM-X: a proporção 192:256 do detector, 20% maior.
std::array<float, 3> recorte(const float *c) {
    const float l = c[2] - c[0], a = c[3] - c[1];
    return {(c[0] + c[2]) * .5f, (c[1] + c[3]) * .5f, std::max(a, l / .75f) * 1.2f};
}

std::vector<float> ler_caixas(const std::string &caminho) {
    auto v = ler<float>(caminho);
    if (v.size() % 4) falhar("arquivo de caixas inválido");
    for (size_t i = 0; i < v.size(); i += 4)
        if (!(std::isfinite(v[i]) && std::isfinite(v[i + 1]) && std::isfinite(v[i + 2]) && std::isfinite(v[i + 3]) &&
              v[i + 2] > v[i] && v[i + 3] > v[i + 1]))
            falhar("caixa inválida");
    return v;
}

// SAIDA: por quadro, quantas pessoas (u32) e, de cada uma, x0,y0,x1,y1 e a nota.
void detectar(const programa &p, const std::string &modelo, const std::string &destino) {
    const auto cfg = p.config(modelo, 1);
    gemx_yolox *cru = nullptr;
    gemx(gemx_yolox_create(&cfg, &cru, erro, sizeof erro));
    std::unique_ptr<gemx_yolox, decltype(&gemx_yolox_destroy)> d(cru, gemx_yolox_destroy);
    andar(0);
    saida s(destino);
    quadro q;
    for (uint32_t n = 1; ler_quadro(q); ++n) {
        const gemx_rgb_frame f{q.rgb.data(), q.rgb.size(), q.largura, q.altura, uint64_t(q.largura) * 3, {}};
        std::array<gemx_detection, 50> v{};
        uint32_t quantas = 0;
        gemx(gemx_yolox_detect(d.get(), &f, .3f, .45f, v.data(), v.size(), &quantas, erro, sizeof erro));
        quantas = std::min<uint32_t>(quantas, uint32_t(v.size()));
        s.por(&quantas, 1);
        for (uint32_t i = 0; i < quantas; ++i) { s.por(v[i].box, 4); s.por(&v[i].score, 1); }
        andar(n);
    }
    s.fechar();
}

// SAIDA: 77 vezes x, y e confiança, por quadro.
void pontos(const programa &p, const std::string &modelo, const std::string &caixas, const std::string &destino) {
    const auto c = ler_caixas(caixas);
    const auto n = uint32_t(c.size() / 4);
    const auto cfg = p.config(modelo, 4);
    gemx_vitpose *cru = nullptr;
    gemx(gemx_vitpose_create(&cfg, &cru, erro, sizeof erro));
    std::unique_ptr<gemx_vitpose, decltype(&gemx_vitpose_destroy)> m(cru, gemx_vitpose_destroy);
    andar(0);
    saida s(destino);
    std::array<quadro, 4> q;
    for (uint32_t i = 0; i < n;) {
        std::array<gemx_rgb_frame, 4> f{};
        uint32_t lote = 0;
        for (; lote < 4 && i + lote < n && ler_quadro(q[lote]); ++lote) {
            const auto r = recorte(&c[size_t(i + lote) * 4]);
            f[lote] = {q[lote].rgb.data(), q[lote].rgb.size(), q[lote].largura, q[lote].altura, uint64_t(q[lote].largura) * 3, {r[0], r[1], r[2]}};
        }
        if (!lote) falhar("faltaram quadros");
        std::vector<float> v(size_t(lote) * JUNTAS * 3);
        gemx(gemx_vitpose_infer_rgb(m.get(), f.data(), lote, v.data(), v.size(), erro, sizeof erro));
        s.por(v);
        i += lote;
        andar(i);
    }
    s.fechar();
}

// SAIDA: 1024 números por quadro.
void corpo(const programa &p, const std::array<std::string, 3> &modelos, const std::string &caixas, const std::string &destino) {
    // o sam3d.cpp só aceita a precisão conferida (F32) e a lê do ambiente, antes de abrir a placa
#ifdef _WIN32
    for (const char *v : {"GGML_VK_DISABLE_F16", "GGML_VK_DISABLE_COOPMAT", "GGML_VK_DISABLE_COOPMAT2"}) _putenv_s(v, "1");
#else
    for (const char *v : {"GGML_VK_DISABLE_F16", "GGML_VK_DISABLE_COOPMAT", "GGML_VK_DISABLE_COOPMAT2"}) setenv(v, "1", 1);
#endif
    const auto c = ler_caixas(caixas);
    const auto n = uint32_t(c.size() / 4);
    s3d_runtime_options *o = nullptr;
    s3d(s3d_runtime_options_create(&o, erro, sizeof erro));
    std::unique_ptr<s3d_runtime_options, decltype(&s3d_runtime_options_free)> opcoes(o, s3d_runtime_options_free);
    s3d(s3d_runtime_options_set_body_feature_mode(o, S3D_BODY_FEATURES_GEM_X, erro, sizeof erro));
    s3d(s3d_runtime_options_set_backend(o, S3D_BACKEND_VULKAN, p.eu.data(), p.eu.size(), achar_placa(p.placa), 4, "", 0, erro, sizeof erro));
    for (uint32_t i = 0; i < 3; ++i) s3d(s3d_runtime_options_set_body_file(o, i, modelos[i].data(), modelos[i].size(), erro, sizeof erro));
    s3d_body_model *cru = nullptr;
    s3d(s3d_body_model_load(o, &cru, erro, sizeof erro));
    std::unique_ptr<s3d_body_model, decltype(&s3d_body_model_free)> m(cru, s3d_body_model_free);
    andar(0);
    saida s(destino);
    quadro q;
    for (uint32_t i = 0; i < n; ++i) {
        if (!ler_quadro(q)) falhar("faltaram quadros");
        s3d_body_request *pedido = nullptr;
        s3d(s3d_body_request_create(&pedido, erro, sizeof erro));
        std::unique_ptr<s3d_body_request, decltype(&s3d_body_request_free)> r(pedido, s3d_body_request_free);
        s3d(s3d_body_request_set_rgb(pedido, q.rgb.data(), q.rgb.size(), q.largura, q.altura, uint64_t(q.largura) * 3, erro, sizeof erro));
        const auto k = recorte(&c[size_t(i) * 4]);
        const float caixa[4] = {k[0] - k[2] * .5f, k[1] - k[2] * .5f, k[0] + k[2] * .5f, k[1] + k[2] * .5f};
        // sem a câmera de verdade, o foco que o SAM 3D Body supõe: a diagonal da imagem
        const float foco = std::sqrt(float(q.largura) * q.largura + float(q.altura) * q.altura);
        const float camera[4] = {foco, foco, q.largura * .5f, q.altura * .5f};
        s3d(s3d_body_request_set_geometry(pedido, caixa, 4, camera, 4, erro, sizeof erro));
        s3d_body_result *resultado = nullptr;
        s3d(s3d_body_model_infer(m.get(), pedido, &resultado, erro, sizeof erro));
        std::unique_ptr<s3d_body_result, decltype(&s3d_body_result_free)> guardado(resultado, s3d_body_result_free);
        uint32_t quantos = 0;
        s3d(s3d_body_result_get_count(resultado, &quantos, erro, sizeof erro));
        bool achou = false;
        for (uint32_t t = 0; t < quantos && !achou; ++t) {
            const char *nome = nullptr; const void *dados = nullptr;
            uint32_t tipo = 0, eixos = 0; uint64_t elementos = 0;
            s3d(s3d_body_result_get_tensor(resultado, t, &nome, &tipo, &eixos, &elementos, &dados, erro, sizeof erro));
            if (std::strcmp(nome, "pose_token")) continue;
            if (tipo != S3D_DTYPE_F32 || elementos != GEMX_BODY_FEATURE_DIM) falhar("a leitura do corpo veio em outro formato");
            s.por(static_cast<const float *>(dados), size_t(elementos));
            achou = true;
        }
        if (!achou) falhar("a leitura do corpo veio sem o que o GEM-X usa");
        andar(i + 1);
    }
    s.fechar();
}

/// Suaviza no tempo os números crus da rede (rotações em 6D e velocidades), antes da correção dos pés: assim o pé que
/// foi preso no chão continua preso.
void suavizar(std::vector<float> &v, uint32_t n, uint32_t colunas, float sigma) {
    if (sigma < .05f || n < 3) return;
    const int raio = std::max(1, int(std::ceil(sigma * 3)));
    std::vector<float> peso(raio + 1), novo(v.size());
    for (int i = 0; i <= raio; ++i) peso[i] = std::exp(-.5f * float(i * i) / (sigma * sigma));
    for (int64_t q = 0; q < n; ++q) {
        float total = 0;
        float *para = &novo[size_t(q) * colunas];
        for (int64_t d = -raio; d <= raio; ++d) {
            if (q + d < 0 || q + d >= n) continue;
            const float w = peso[size_t(std::abs(d))];
            const float *de = &v[size_t(q + d) * colunas];
            for (uint32_t c = 0; c < colunas; ++c) para[c] += w * de[c];
            total += w;
        }
        for (uint32_t c = 0; c < colunas; ++c) para[c] /= total;
    }
    v = std::move(novo);
}

/// Os nomes das juntas, que a API em C não devolve: vêm do próprio arquivo de pesos.
std::vector<std::string> nomes_das_juntas(const std::string &modelo) {
    std::unique_ptr<gguf_context, decltype(&gguf_free)> g(gguf_init_from_file(modelo.c_str(), {true, nullptr}), gguf_free);
    if (!g) falhar("não deu para ler " + modelo);
    const auto i = gguf_find_key(g.get(), "gemx.soma_joint_names");
    if (i < 0 || gguf_get_kv_type(g.get(), i) != GGUF_TYPE_ARRAY || gguf_get_arr_type(g.get(), i) != GGUF_TYPE_STRING ||
        gguf_get_arr_n(g.get(), i) != JUNTAS + 1)
        falhar("o arquivo do GEM-X não traz os nomes das juntas");
    std::vector<std::string> v;
    for (uint32_t j = 1; j <= JUNTAS; ++j) v.emplace_back(gguf_get_arr_str(g.get(), i, j)); // a 0 é a raiz do arquivo
    return v;
}

// SAIDA: "MOVIM01\0", quadros e juntas (u32); os pais (i32); os nomes (u32 e bytes); a pose de descanso (rotação xyzw e
// posição local de cada junta); e, por quadro, a rotação local xyzw das juntas e a posição do quadril, em metros, Y para cima.
void animar(const programa &p, char **a) {
    const std::string modelo = a[0];
    auto kp = ler<float>(a[1]);
    const auto caixas = ler_caixas(a[2]);
    const auto n = uint32_t(caixas.size() / 4);
    const bool leve = !std::strcmp(a[3], "-");
    std::vector<float> corpos = leve ? std::vector<float>{} : ler<float>(a[3]);
    const float largura = std::stof(a[4]), altura = std::stof(a[5]);
    const bool pes = !std::strcmp(a[6], "1");
    const float sigma = std::stof(a[7]);
    if (n > GEMX_MAX_FRAMES) falhar("trecho longo demais");
    if (kp.size() != size_t(n) * JUNTAS * 3 || (!leve && corpos.size() != size_t(n) * GEMX_BODY_FEATURE_DIM) || !(largura > 0) || !(altura > 0))
        falhar("as etapas não têm o mesmo número de quadros");

    const auto cfg = p.config(modelo, 3);
    gemx_session *cru = nullptr;
    gemx((leve ? gemx_session_create_live : gemx_session_create)(&cfg, &cru, erro, sizeof erro));
    std::unique_ptr<gemx_session, decltype(&gemx_session_destroy)> s(cru, gemx_session_destroy);
    andar(0);

    std::vector<float> recortes(size_t(n) * 3), k(size_t(n) * 9), giro(size_t(n) * 6);
    const float foco = std::max(largura, altura);
    for (uint32_t i = 0; i < n; ++i) {
        const auto r = recorte(&caixas[size_t(i) * 4]);
        std::copy(r.begin(), r.end(), &recortes[size_t(i) * 3]);
        const std::array<float, 9> m{foco, 0, largura * .5f, 0, foco, altura * .5f, 0, 0, 1};
        std::copy(m.begin(), m.end(), &k[size_t(i) * 9]);
        giro[size_t(i) * 6] = giro[size_t(i) * 6 + 4] = 1; // câmera parada: a rotação identidade em 6D
    }
    const auto vista = [&](uint32_t de, uint32_t quantos) {
        return gemx_sequence_view{quantos, &kp[size_t(de) * JUNTAS * 3], &recortes[size_t(de) * 3], &k[size_t(de) * 9],
                                  leve ? nullptr : &corpos[size_t(de) * GEMX_BODY_FEATURE_DIM], &giro[size_t(de) * 6]};
    };

    // Janelas de 120 com 30 em comum. A mistura é nos números crus; a trajetória e os pés são contas da sequência inteira.
    std::vector<float> x(size_t(n) * GEMX_MOTION_DIM), cam(size_t(n) * 3), contato(size_t(n) * 6), soma(n);
    for (uint32_t de = 0;;) {
        const uint32_t quantos = std::min(JANELA, n - de);
        const auto v = vista(de, quantos);
        std::vector<float> xj(size_t(quantos) * GEMX_MOTION_DIM), cj(size_t(quantos) * 3), tj(size_t(quantos) * 6);
        gemx(gemx_infer_contacts(s.get(), &v, xj.data(), xj.size(), cj.data(), cj.size(), tj.data(), tj.size(), erro, sizeof erro));
        const bool ultima = de + quantos >= n;
        for (uint32_t i = 0; i < quantos; ++i) {
            float w = 1;
            if (de) w = std::min(w, float(i + 1) / float(SOBRA + 1));
            if (!ultima) w = std::min(w, float(quantos - i) / float(SOBRA + 1));
            const size_t q = de + i;
            for (uint32_t c = 0; c < GEMX_MOTION_DIM; ++c) x[q * GEMX_MOTION_DIM + c] += w * xj[size_t(i) * GEMX_MOTION_DIM + c];
            for (uint32_t c = 0; c < 3; ++c) cam[q * 3 + c] += w * cj[size_t(i) * 3 + c];
            for (uint32_t c = 0; c < 6; ++c) contato[q * 6 + c] += w * tj[size_t(i) * 6 + c];
            soma[q] += w;
        }
        andar(de + quantos);
        if (ultima) break;
        // a última janela recua para ficar inteira: janela curta dá movimento pior
        de = std::min(de + JANELA - SOBRA, n - JANELA);
    }
    for (size_t q = 0; q < n; ++q) {
        for (uint32_t c = 0; c < GEMX_MOTION_DIM; ++c) x[q * GEMX_MOTION_DIM + c] /= soma[q];
        for (uint32_t c = 0; c < 3; ++c) cam[q * 3 + c] /= soma[q];
        for (uint32_t c = 0; c < 6; ++c) contato[q * 6 + c] /= soma[q];
    }
    suavizar(x, n, GEMX_MOTION_DIM, sigma);

    const auto tudo = vista(0, n);
    std::vector<float> pose(size_t(n) * 76 * 3), identidade(size_t(n) * 45), escalas(size_t(n) * 69), oc(size_t(n) * 3), tc(size_t(n) * 3),
        om(size_t(n) * 3), tm(size_t(n) * 3);
    const gemx_motion_view mov{n, pose.data(), identidade.data(), escalas.data(), oc.data(), tc.data(), om.data(), tm.data()};
    gemx(gemx_decode_predictions(s.get(), &tudo, x.data(), x.size(), cam.data(), cam.size(), &mov, erro, sizeof erro));
    if (pes && !leve) gemx(gemx_refine_contacts(s.get(), &mov, contato.data(), contato.size(), erro, sizeof erro));

    std::vector<float> posicoes(size_t(n) * JUNTAS * 3), rot(size_t(n) * JUNTAS * 4), trans(size_t(n) * JUNTAS * 3);
    std::array<int32_t, JUNTAS> pais{};
    const gemx_skeleton_view esq{n, posicoes.data(), rot.data(), pais.data(), trans.data()};
    gemx(gemx_build_skeleton(s.get(), &mov, &esq, erro, sizeof erro));

    // a pose de descanso, com as medidas desta pessoa: tudo zerado
    std::vector<float> pose0(76 * 3), zero(3), pos0(JUNTAS * 3), rot0(JUNTAS * 4), trans0(JUNTAS * 3);
    std::vector<float> id0(45), es0(69);
    for (uint32_t c = 0; c < 45; ++c) { for (uint32_t q = 0; q < n; ++q) id0[c] += identidade[size_t(q) * 45 + c]; id0[c] /= float(n); }
    for (uint32_t c = 0; c < 69; ++c) { for (uint32_t q = 0; q < n; ++q) es0[c] += escalas[size_t(q) * 69 + c]; es0[c] /= float(n); }
    const gemx_motion_view mov0{1, pose0.data(), id0.data(), es0.data(), zero.data(), zero.data(), zero.data(), zero.data()};
    const gemx_skeleton_view esq0{1, pos0.data(), rot0.data(), nullptr, trans0.data()};
    gemx(gemx_build_skeleton(s.get(), &mov0, &esq0, erro, sizeof erro));

    saida f(a[8]);
    f.por("MOVIM01", 8);
    const uint32_t cabeca[2] = {n, JUNTAS};
    f.por(cabeca, 2);
    f.por(pais.data(), pais.size());
    for (const auto &nome : nomes_das_juntas(modelo)) {
        const auto t = uint32_t(nome.size());
        f.por(&t, 1);
        f.por(nome.data(), nome.size());
    }
    f.por(rot0);
    f.por(trans0);
    for (uint32_t q = 0; q < n; ++q) {
        f.por(&rot[size_t(q) * JUNTAS * 4], JUNTAS * 4);
        f.por(&trans[size_t(q) * JUNTAS * 3], 3);
    }
    f.fechar();
}
} // namespace

int main(int argc, char **argv) {
#ifdef _WIN32
    _setmode(_fileno(stdin), _O_BINARY);
#endif
    try {
        programa p{argv[0], ""};
#ifdef _WIN32
        char *caminho = nullptr;
        if (!_get_pgmptr(&caminho) && caminho) p.eu = caminho;
#endif
        if (argc > 3 && !std::strcmp(argv[argc - 2], "--placa")) { p.placa = argv[argc - 1]; argc -= 2; }
        const std::string etapa = argc > 1 ? argv[1] : "";
        if (etapa == "detectar" && argc == 4) detectar(p, argv[2], argv[3]);
        else if (etapa == "pontos" && argc == 5) pontos(p, argv[2], argv[3], argv[4]);
        else if (etapa == "corpo" && argc == 7) corpo(p, {argv[2], argv[3], argv[4]}, argv[5], argv[6]);
        else if (etapa == "animar" && argc == 11) animar(p, argv + 2);
        else falhar("uso: movimento detectar|pontos|corpo|animar ... (veja ferramentas/movimento/main.cpp)");
        return 0;
    } catch (const std::exception &e) {
        std::fprintf(stderr, "ERRO %s\n", e.what());
        return 1;
    }
}
