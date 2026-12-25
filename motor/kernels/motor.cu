// Kernels de GPU do motor-llm (backend nativo, pela API do driver CUDA).
//
// Compilados para um fatbin (SASS das arquiteturas comuns + PTX compute_75 para as futuras) por
// `rodar.ps1 -Acao kernels`; o fatbin fica em `kernels/motor.fatbin` e entra no executável. Na máquina
// de destino só é preciso o driver NVIDIA.
//
// Convenções:
// - ativações sempre em f32; pesos em bf16 (os bits, u16), Q8 (blocos de 32 int8 + escala f16), Q6 (blocos de 32
//   valores de 6 bits + escala f16) ou f32; cache KV em f32, bf16, Q8 ou Q6;
// - matrizes no formato do PyTorch: W `[saida, entrada]`, linha a linha; y = x · Wᵀ;
// - cada kernel é a mesma conta da função de CPU que substitui (`ops`/`comum`); a ordem das somas muda
//   (redução em árvore), então bate com a CPU a ~1e-6, não bit a bit;
// - nada de --use_fast_math: tanh, exp, sqrt e sincos com a precisão padrão.

#include <cuda_fp16.h>
#include <stdint.h>

#define TOTAL_MENOS_INF (-__int_as_float(0x7f800000))

__device__ __forceinline__ float bf16f(unsigned short b) { return __uint_as_float(((unsigned int)b) << 16); }

__device__ __forceinline__ float soma_warp(float v) {
#pragma unroll
    for (int o = 16; o > 0; o >>= 1) v += __shfl_xor_sync(0xffffffffu, v, o);
    return v;
}

__device__ __forceinline__ float max_warp(float v) {
#pragma unroll
    for (int o = 16; o > 0; o >>= 1) v = fmaxf(v, __shfl_xor_sync(0xffffffffu, v, o));
    return v;
}

// Soma de um bloco inteiro (até 1024 threads); todos recebem o total.
__device__ float soma_bloco(float v) {
    __shared__ float parc[32];
    int lane = threadIdx.x & 31, w = threadIdx.x >> 5, nw = (blockDim.x + 31) >> 5;
    v = soma_warp(v);
    __syncthreads();
    if (lane == 0) parc[w] = v;
    __syncthreads();
    float t = (threadIdx.x < nw) ? parc[threadIdx.x] : 0.0f;
    if (w == 0) t = soma_warp(t);
    if (threadIdx.x == 0) parc[0] = t;
    __syncthreads();
    return parc[0];
}

// ─── gemv: matriz × vetor (decode, 1 token) ──────────────────────────────────────────────────────────
// Um warp por linha de saída; cada lane lê 16 bytes por vez (8 bf16, 16 int8 ou 4 f32). A entrada `x`
// é a mesma para todas as linhas e fica no cache.

extern "C" __global__ void gemv_bf16(float* __restrict__ z, const unsigned short* __restrict__ w, const float* __restrict__ x, int entrada, int saida) {
    int linha = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    if (linha >= saida) return;
    const uint4* wr = (const uint4*)(w + (size_t)linha * entrada);
    const float4* xv = (const float4*)x;
    float acc = 0.0f;
    int n8 = entrada >> 3;
    for (int i = lane; i < n8; i += 32) {
        uint4 p = __ldg(wr + i);
        float4 a = xv[2 * i], b = xv[2 * i + 1];
        acc = fmaf(__uint_as_float(p.x << 16), a.x, acc);
        acc = fmaf(__uint_as_float(p.x & 0xffff0000u), a.y, acc);
        acc = fmaf(__uint_as_float(p.y << 16), a.z, acc);
        acc = fmaf(__uint_as_float(p.y & 0xffff0000u), a.w, acc);
        acc = fmaf(__uint_as_float(p.z << 16), b.x, acc);
        acc = fmaf(__uint_as_float(p.z & 0xffff0000u), b.y, acc);
        acc = fmaf(__uint_as_float(p.w << 16), b.z, acc);
        acc = fmaf(__uint_as_float(p.w & 0xffff0000u), b.w, acc);
    }
    acc = soma_warp(acc);
    if (lane == 0) z[linha] = acc;
}

// Q8: `w` int8 `[saida, entrada]`, `esc` f16 `[saida, entrada/32]` (uma escala por bloco de 32).
extern "C" __global__ void gemv_q8(float* __restrict__ z, const signed char* __restrict__ w, const __half* __restrict__ esc, const float* __restrict__ x,
                                   int entrada, int saida) {
    int linha = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    if (linha >= saida) return;
    const int4* wr = (const int4*)(w + (size_t)linha * entrada);
    const __half* er = esc + (size_t)linha * (entrada >> 5);
    const float4* xv = (const float4*)x;
    float acc = 0.0f;
    int n16 = entrada >> 4;
    for (int i = lane; i < n16; i += 32) {
        int4 p = __ldg(wr + i);
        float s = __half2float(er[i >> 1]);
        const signed char* c = (const signed char*)&p;
        float4 x0 = xv[4 * i], x1 = xv[4 * i + 1], x2 = xv[4 * i + 2], x3 = xv[4 * i + 3];
        float t = 0.0f;
        t = fmaf((float)c[0], x0.x, t);
        t = fmaf((float)c[1], x0.y, t);
        t = fmaf((float)c[2], x0.z, t);
        t = fmaf((float)c[3], x0.w, t);
        t = fmaf((float)c[4], x1.x, t);
        t = fmaf((float)c[5], x1.y, t);
        t = fmaf((float)c[6], x1.z, t);
        t = fmaf((float)c[7], x1.w, t);
        t = fmaf((float)c[8], x2.x, t);
        t = fmaf((float)c[9], x2.y, t);
        t = fmaf((float)c[10], x2.z, t);
        t = fmaf((float)c[11], x2.w, t);
        t = fmaf((float)c[12], x3.x, t);
        t = fmaf((float)c[13], x3.y, t);
        t = fmaf((float)c[14], x3.z, t);
        t = fmaf((float)c[15], x3.w, t);
        acc = fmaf(s, t, acc);
    }
    acc = soma_warp(acc);
    if (lane == 0) z[linha] = acc;
}

extern "C" __global__ void gemv_f32(float* __restrict__ z, const float* __restrict__ w, const float* __restrict__ x, int entrada, int saida) {
    int linha = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    if (linha >= saida) return;
    const float4* wr = (const float4*)(w + (size_t)linha * entrada);
    const float4* xv = (const float4*)x;
    float acc = 0.0f;
    for (int i = lane; i < (entrada >> 2); i += 32) {
        float4 p = __ldg(wr + i), a = xv[i];
        acc = fmaf(p.x, a.x, fmaf(p.y, a.y, fmaf(p.z, a.z, fmaf(p.w, a.w, acc))));
    }
    acc = soma_warp(acc);
    if (lane == 0) z[linha] = acc;
}

// ─── Q6 ──────────────────────────────────────────────────────────────────────────────────────────────
// Bloco de 32 valores de 6 bits com sinal em 6 palavras de 32 bits: o valor k ocupa os bits 6k..6k+6 (o layout é o de
// `motor/src/formatos.rs`). Para ler: o campo vai para os 6 bits de cima e desce com sinal.

__device__ __forceinline__ int q6_ler(const unsigned int* bloco, int k) {
    int bit = 6 * k, p = bit >> 5;
    unsigned int lo = bloco[p], hi = bloco[p < 5 ? p + 1 : 5];  // na última palavra o campo nunca atravessa
    return ((int)(__funnelshift_r(lo, hi, bit) << 26)) >> 26;
}

// O valor K (0 a 15) de meio bloco, já nas três palavras `p`.
template <int K>
__device__ __forceinline__ float q6_de(const unsigned int* p) {
    constexpr int bit = 6 * K, i = bit >> 5, s = bit & 31;
    unsigned int v;
    if constexpr (s <= 26) v = p[i] << (26 - s);
    else v = __funnelshift_r(p[i], p[i + 1], s) << 26;
    return (float)(((int)v) >> 26);
}

// Q6: `w` `[saida, entrada/32]` blocos de 24 bytes, `esc` f16 por bloco. Cada lane lê meio bloco (16 valores) por vez.
extern "C" __global__ void gemv_q6(float* __restrict__ z, const unsigned int* __restrict__ w, const __half* __restrict__ esc, const float* __restrict__ x,
                                   int entrada, int saida) {
    int linha = (blockIdx.x * blockDim.x + threadIdx.x) >> 5, lane = threadIdx.x & 31;
    if (linha >= saida) return;
    int blocos = entrada >> 5;
    const unsigned int* wr = w + (size_t)linha * blocos * 6;
    const __half* er = esc + (size_t)linha * blocos;
    const float4* xv = (const float4*)x;
    float acc = 0.0f;
    int n16 = entrada >> 4;
    for (int i = lane; i < n16; i += 32) {
        unsigned int p[3] = {__ldg(wr + 3 * i), __ldg(wr + 3 * i + 1), __ldg(wr + 3 * i + 2)};
        float s = __half2float(er[i >> 1]);
        float4 x0 = xv[4 * i], x1 = xv[4 * i + 1], x2 = xv[4 * i + 2], x3 = xv[4 * i + 3];
        float t = 0.0f;
        t = fmaf(q6_de<0>(p), x0.x, t);
        t = fmaf(q6_de<1>(p), x0.y, t);
        t = fmaf(q6_de<2>(p), x0.z, t);
        t = fmaf(q6_de<3>(p), x0.w, t);
        t = fmaf(q6_de<4>(p), x1.x, t);
        t = fmaf(q6_de<5>(p), x1.y, t);
        t = fmaf(q6_de<6>(p), x1.z, t);
        t = fmaf(q6_de<7>(p), x1.w, t);
        t = fmaf(q6_de<8>(p), x2.x, t);
        t = fmaf(q6_de<9>(p), x2.y, t);
        t = fmaf(q6_de<10>(p), x2.z, t);
        t = fmaf(q6_de<11>(p), x2.w, t);
        t = fmaf(q6_de<12>(p), x3.x, t);
        t = fmaf(q6_de<13>(p), x3.y, t);
        t = fmaf(q6_de<14>(p), x3.z, t);
        t = fmaf(q6_de<15>(p), x3.w, t);
        acc = fmaf(s, t, acc);
    }
    acc = soma_warp(acc);
    if (lane == 0) z[linha] = acc;
}

// ─── gemm: vários tokens (prefill) ───────────────────────────────────────────────────────────────────
// Y[t][o] = Σ_k X[t][k] · W[o][k]. Bloco = 64 saídas × 64 tokens, fatias de 16 em k; 256 threads, cada
// uma calcula 4 × 4. O peso é convertido para f32 ao entrar na memória compartilhada (exato para bf16).
// `entrada` múltiplo de 16 (de 32 no Q8 e no Q6); saída e tokens quaisquer.

#define GM 64
#define GN 64
#define GK 16

template <int TIPO>  // 0 = f32, 1 = bf16, 2 = q8, 3 = q6
__device__ __forceinline__ float ler_peso(const void* w, const __half* esc, size_t linha, int k, int entrada) {
    if (TIPO == 0) return ((const float*)w)[linha * entrada + k];
    if (TIPO == 1) return bf16f(((const unsigned short*)w)[linha * entrada + k]);
    if (TIPO == 3) {
        size_t b = linha * (entrada >> 5) + (k >> 5);
        return (float)q6_ler((const unsigned int*)w + b * 6, k & 31) * __half2float(esc[b]);
    }
    return (float)((const signed char*)w)[linha * entrada + k] * __half2float(esc[linha * (entrada >> 5) + (k >> 5)]);
}

template <int TIPO>
__device__ void gemm_corpo(float* __restrict__ y, const void* __restrict__ w, const __half* __restrict__ esc, const float* __restrict__ x, int entrada, int saida,
                           int tokens) {
    __shared__ float ws[GK][GM + 4];
    __shared__ float xs[GK][GN + 4];
    int o0 = blockIdx.x * GM, t0 = blockIdx.y * GN;
    int tx = threadIdx.x & 15, ty = threadIdx.x >> 4;  // 16 × 16 threads, cada uma 4 saídas × 4 tokens
    float acc[4][4] = {};
    for (int k0 = 0; k0 < entrada; k0 += GK) {
        // 64 × 16 pesos e 64 × 16 entradas: 4 de cada por thread
        for (int r = 0; r < 4; r++) {
            int idx = threadIdx.x + r * 256;
            int lin = idx / GK, kk = idx % GK;
            int o = o0 + lin, t = t0 + lin;
            ws[kk][lin] = (o < saida) ? ler_peso<TIPO>(w, esc, (size_t)o, k0 + kk, entrada) : 0.0f;
            xs[kk][lin] = (t < tokens) ? x[(size_t)t * entrada + k0 + kk] : 0.0f;
        }
        __syncthreads();
#pragma unroll
        for (int kk = 0; kk < GK; kk++) {
            float a[4], b[4];
#pragma unroll
            for (int i = 0; i < 4; i++) a[i] = ws[kk][tx * 4 + i];
#pragma unroll
            for (int j = 0; j < 4; j++) b[j] = xs[kk][ty * 4 + j];
#pragma unroll
            for (int i = 0; i < 4; i++)
#pragma unroll
                for (int j = 0; j < 4; j++) acc[i][j] = fmaf(a[i], b[j], acc[i][j]);
        }
        __syncthreads();
    }
#pragma unroll
    for (int j = 0; j < 4; j++) {
        int t = t0 + ty * 4 + j;
        if (t >= tokens) continue;
#pragma unroll
        for (int i = 0; i < 4; i++) {
            int o = o0 + tx * 4 + i;
            if (o < saida) y[(size_t)t * saida + o] = acc[i][j];
        }
    }
}

extern "C" __global__ void gemm_f32(float* y, const float* w, const float* x, int entrada, int saida, int tokens) {
    gemm_corpo<0>(y, w, nullptr, x, entrada, saida, tokens);
}
extern "C" __global__ void gemm_bf16(float* y, const unsigned short* w, const float* x, int entrada, int saida, int tokens) {
    gemm_corpo<1>(y, w, nullptr, x, entrada, saida, tokens);
}
extern "C" __global__ void gemm_q8(float* y, const signed char* w, const __half* esc, const float* x, int entrada, int saida, int tokens) {
    gemm_corpo<2>(y, w, esc, x, entrada, saida, tokens);
}
extern "C" __global__ void gemm_q6(float* y, const unsigned int* w, const __half* esc, const float* x, int entrada, int saida, int tokens) {
    gemm_corpo<3>(y, w, esc, x, entrada, saida, tokens);
}

// ─── normas ──────────────────────────────────────────────────────────────────────────────────────────

// y = w ⊙ ((a·x) / sqrt(média((a·x)²) + eps)), por linha (bloco = linha).
extern "C" __global__ void rmsnorm(float* __restrict__ y, const float* __restrict__ x, const float* __restrict__ w, int n, float eps, float a) {
    const float* xr = x + (size_t)blockIdx.x * n;
    float* yr = y + (size_t)blockIdx.x * n;
    float s = 0.0f;
    for (int i = threadIdx.x; i < n; i += blockDim.x) {
        float v = xr[i] * a;
        s = fmaf(v, v, s);
    }
    float inv = 1.0f / sqrtf(soma_bloco(s) / (float)n + eps);
    for (int i = threadIdx.x; i < n; i += blockDim.x) yr[i] = w[i] * ((xr[i] * a) * inv);
}

// Residual com pós-norma, por linha: x = (x + w ⊙ rmsnorm(r)) · s.
extern "C" __global__ void somar_norma(float* __restrict__ x, const float* __restrict__ r, const float* __restrict__ w, int n, float eps, float s) {
    float* xr = x + (size_t)blockIdx.x * n;
    const float* rr = r + (size_t)blockIdx.x * n;
    float q = 0.0f;
    for (int i = threadIdx.x; i < n; i += blockDim.x) q = fmaf(rr[i], rr[i], q);
    float inv = 1.0f / sqrtf(soma_bloco(q) / (float)n + eps);
    for (int i = threadIdx.x; i < n; i += blockDim.x) xr[i] = (xr[i] + w[i] * (rr[i] * inv)) * s;
}

// Por cabeça: RMSNorm de dimensão d (peso `w`; nulo = 1), depois RoPE "rotate_half" com o ângulo
// pos · inv_freq[j] (nulo = sem giro). Bloco = (token t, cabeça c); a linha do token t em `x` começa em
// t · passo_x (q, k e v vêm intercalados na saída fundida qkv).
// A posição do token t é `pos_placa[0] + t` (decode no grafo: lida da memória) ou `pos0 + t`.
// Destino: linha `pos` de `y` (KV cache) se `linha_e_pos`, senão linha `t` (q).
extern "C" __global__ void norma_rope(float* __restrict__ y, const float* __restrict__ x, int passo_x, const float* __restrict__ w, const float* __restrict__ inv_freq,
                                      int cabecas, int d, float eps, const float* __restrict__ pos_placa, int pos0, int linha_e_pos) {
    int t = blockIdx.x / cabecas, c = blockIdx.x % cabecas;
    int pos = (pos_placa ? (int)pos_placa[0] : pos0) + t;
    const float* xr = x + (size_t)t * passo_x + (size_t)c * d;
    size_t linha = linha_e_pos ? (size_t)pos : (size_t)t;
    float* yr = y + (linha * cabecas + c) * d;
    float q = 0.0f;
    for (int i = threadIdx.x; i < d; i += blockDim.x) q = fmaf(xr[i], xr[i], q);
    float inv = 1.0f / sqrtf(soma_bloco(q) / (float)d + eps);
    int m = d >> 1;
    for (int j = threadIdx.x; j < m; j += blockDim.x) {
        float n1 = (w ? w[j] : 1.0f) * (xr[j] * inv);
        float n2 = (w ? w[j + m] : 1.0f) * (xr[j + m] * inv);
        if (inv_freq) {
            float sn, cs;
            sincosf((float)pos * inv_freq[j], &sn, &cs);
            yr[j] = n1 * cs - n2 * sn;
            yr[j + m] = n2 * cs + n1 * sn;
        } else {
            yr[j] = n1;
            yr[j + m] = n2;
        }
    }
}

// ─── atenção ─────────────────────────────────────────────────────────────────────────────────────────
// Softmax "online": cada warp percorre algumas posições, guardando o máximo, a soma e o acumulado
// ponderado de V (d/32 valores por lane); no fim os warps do bloco se juntam.

#define DMAX 512  // maior dimensão de cabeça (Gemma 4 global)

// Atenção de UMA query sobre as posições [a, b) do cache. Devolve (m, l, acc não normalizado) na
// memória compartilhada `sm_m`, `sm_l`, `sm_acc` (só a thread 0 e o warp 0 escrevem no fim).
__device__ void atencao_faixa(const float* __restrict__ q, const float* __restrict__ kc, const float* __restrict__ vc, int nkv, int d, int kvh, int a, int b,
                              float escala, float* sm_m, float* sm_l, float* sm_acc) {
    __shared__ float qs[DMAX];
    __shared__ float wm[32], wl[32];
    __shared__ float wacc[4][DMAX];  // até 4 warps por bloco
    int lane = threadIdx.x & 31, w = threadIdx.x >> 5, nw = blockDim.x >> 5;
    for (int i = threadIdx.x; i < d; i += blockDim.x) qs[i] = q[i];
    __syncthreads();
    int por = d >> 5;  // valores de d por lane (8 ou 16)
    float acc[DMAX / 32];
    for (int i = 0; i < por; i++) acc[i] = 0.0f;
    float m = TOTAL_MENOS_INF, l = 0.0f;
    size_t passo = (size_t)nkv * d;
    for (int j = a + w; j < b; j += nw) {
        const float* kr = kc + (size_t)j * passo + (size_t)kvh * d;
        float s = 0.0f;
        for (int i = 0; i < por; i++) s = fmaf(qs[lane + 32 * i], kr[lane + 32 * i], s);
        s = soma_warp(s) * escala;
        float mn = fmaxf(m, s);
        float alfa = expf(m - mn);  // m = −∞ na 1ª: alfa = 0
        float p = expf(s - mn);
        l = l * alfa + p;
        const float* vr = vc + (size_t)j * passo + (size_t)kvh * d;
        for (int i = 0; i < por; i++) acc[i] = fmaf(p, vr[lane + 32 * i], acc[i] * alfa);
        m = mn;
    }
    if (lane == 0) {
        wm[w] = m;
        wl[w] = l;
    }
    for (int i = 0; i < por; i++) wacc[w][lane + 32 * i] = acc[i];
    __syncthreads();
    // junta os warps
    float M = TOTAL_MENOS_INF;
    for (int k = 0; k < nw; k++) M = fmaxf(M, wm[k]);
    for (int i = threadIdx.x; i < d; i += blockDim.x) {
        float v = 0.0f;
        for (int k = 0; k < nw; k++)
            if (wm[k] != TOTAL_MENOS_INF) v += wacc[k][i] * expf(wm[k] - M);
        sm_acc[i] = v;
    }
    if (threadIdx.x == 0) {
        float L = 0.0f;
        for (int k = 0; k < nw; k++)
            if (wm[k] != TOTAL_MENOS_INF) L += wl[k] * expf(wm[k] - M);
        *sm_m = M;
        *sm_l = L;
    }
    __syncthreads();
}

// Decode: grade (cabeças de q, S partes); a faixa [ini, fim) vem da memória da placa (`faixa[0..2]`),
// dividida em S partes. Cada bloco escreve o parcial (m, l, acc) da sua parte; `atencao_juntar` combina.
extern "C" __global__ void atencao_parcial(float* __restrict__ parc_acc, float* __restrict__ parc_ml, const float* __restrict__ q, const float* __restrict__ kc,
                                           const float* __restrict__ vc, int nq, int nkv, int d, const float* __restrict__ faixa, float escala) {
    __shared__ float sm_acc[DMAX];
    __shared__ float sm_m, sm_l;
    int cab = blockIdx.x, s = blockIdx.y, S = gridDim.y;
    int ini = (int)faixa[0], fim = (int)faixa[1];
    int por = (fim - ini + S - 1) / S;
    int a = ini + s * por, b = min(fim, a + por);
    int kvh = cab / (nq / nkv);
    atencao_faixa(q + (size_t)cab * d, kc, vc, nkv, d, kvh, a, b, escala, &sm_m, &sm_l, sm_acc);
    float* pa = parc_acc + ((size_t)cab * S + s) * d;
    for (int i = threadIdx.x; i < d; i += blockDim.x) pa[i] = sm_acc[i];
    if (threadIdx.x == 0) {
        parc_ml[((size_t)cab * S + s) * 2] = sm_m;
        parc_ml[((size_t)cab * S + s) * 2 + 1] = sm_l;
    }
}

extern "C" __global__ void atencao_juntar(float* __restrict__ o, const float* __restrict__ parc_acc, const float* __restrict__ parc_ml, int d, int S) {
    int cab = blockIdx.x;
    const float* ml = parc_ml + (size_t)cab * S * 2;
    float M = TOTAL_MENOS_INF;
    for (int s = 0; s < S; s++) M = fmaxf(M, ml[2 * s]);
    float L = 0.0f;
    for (int s = 0; s < S; s++)
        if (ml[2 * s] != TOTAL_MENOS_INF) L += ml[2 * s + 1] * expf(ml[2 * s] - M);
    for (int i = threadIdx.x; i < d; i += blockDim.x) {
        float v = 0.0f;
        for (int s = 0; s < S; s++)
            if (ml[2 * s] != TOTAL_MENOS_INF) v += parc_acc[((size_t)cab * S + s) * d + i] * expf(ml[2 * s] - M);
        o[(size_t)cab * d + i] = v / L;
    }
}

// Prefill: grade (cabeças de q, tokens). O token t (posição pos0 + t) vê [max(0, fim − janela), fim)
// com fim = pos0 + t + 1 (janela 0 = sem janela). q `[tokens, nq·d]`, o `[tokens, nq·d]`.
extern "C" __global__ void atencao_lote(float* __restrict__ o, const float* __restrict__ q, const float* __restrict__ kc, const float* __restrict__ vc, int nq, int nkv,
                                        int d, int pos0, int janela, float escala) {
    __shared__ float sm_acc[DMAX];
    __shared__ float sm_m, sm_l;
    int cab = blockIdx.x, t = blockIdx.y;
    int fim = pos0 + t + 1;
    int ini = janela > 0 ? max(0, fim - janela) : 0;
    int kvh = cab / (nq / nkv);
    atencao_faixa(q + ((size_t)t * nq + cab) * d, kc, vc, nkv, d, kvh, ini, fim, escala, &sm_m, &sm_l, sm_acc);
    float* orow = o + ((size_t)t * nq + cab) * d;
    for (int i = threadIdx.x; i < d; i += blockDim.x) orow[i] = sm_acc[i] / sm_l;
}

// ─── cache KV compacto ───────────────────────────────────────────────────────────────────────────────
// O cache em bf16, Q8 ou Q6, `[pos][nkv · d]`, d múltiplo de 32: cada bloco de 32 é de uma cabeça só, e cada warp lê ou
// escreve um bloco por vez (lane = valor do bloco). Os kernels do cache em f32 ficam como estão, acima.

#define KV_BF16 1
#define KV_Q8 2
#define KV_Q6 3

// O valor `lane` do bloco `b` (contado do começo do cache).
template <int TIPO>
__device__ __forceinline__ float kv_ler(const void* __restrict__ dados, const __half* __restrict__ esc, size_t b, int lane) {
    if constexpr (TIPO == KV_BF16) return bf16f(((const unsigned short*)dados)[b * 32 + lane]);
    else if constexpr (TIPO == KV_Q8) return (float)((const signed char*)dados)[b * 32 + lane] * __half2float(esc[b]);
    else return (float)q6_ler((const unsigned int*)dados + b * 6, lane) * __half2float(esc[b]);
}

// f32 → bf16 com empate para o par, como o `half::bf16::from_f32` da CPU.
__device__ __forceinline__ unsigned short para_bf16(float v) {
    unsigned int u = __float_as_uint(v);
    if (v != v) return (unsigned short)((u >> 16) | 0x40);  // NaN continua NaN
    return (unsigned short)((u + 0x7fffu + ((u >> 16) & 1u)) >> 16);
}

// Bloco = (token t, cabeça c) de `x` `[tokens, cabecas · d]` → linha pos + t do cache, com pos = `pos_placa[0]` (decode no
// grafo) ou `pos0`. A mesma conta de `Cache::acrescentar`: escala max|v|/127 (ou /31) em f16, limitada ao maior f16.
template <int TIPO>
__device__ __forceinline__ void kv_gravar_corpo(void* __restrict__ dados, __half* __restrict__ esc, const float* __restrict__ x, int cabecas, int d,
                                                const float* __restrict__ pos_placa, int pos0) {
    int t = blockIdx.x / cabecas, c = blockIdx.x % cabecas, lane = threadIdx.x & 31, warp = threadIdx.x >> 5, nw = blockDim.x >> 5;
    size_t linha = (size_t)((pos_placa ? (int)pos_placa[0] : pos0) + t);
    const float* xr = x + ((size_t)t * cabecas + c) * d;
    int blocos = d >> 5;
    size_t b0 = (linha * cabecas + c) * blocos;
    for (int b = warp; b < blocos; b += nw) {
        float v = xr[b * 32 + lane];
        if constexpr (TIPO == KV_BF16) {
            ((unsigned short*)dados)[(b0 + b) * 32 + lane] = para_bf16(v);
        } else {
            const float maximo = TIPO == KV_Q8 ? 127.0f : 31.0f;
            __half e = __float2half_rn(fminf(max_warp(fabsf(v)) / maximo, 65504.0f));
            float ef = __half2float(e);
            float inv = ef > 0.0f ? 1.0f / ef : 0.0f;
            int q = (int)fminf(fmaxf(roundf(v * inv), -maximo), maximo);
            if (lane == 0) esc[b0 + b] = e;
            if constexpr (TIPO == KV_Q8) {
                ((signed char*)dados)[(b0 + b) * 32 + lane] = (signed char)q;
            } else {
                // cada lane tem 6 bits de uma ou duas palavras: junta as 32 com OU e a lane i escreve a palavra i
                unsigned int campo = (unsigned int)q & 63u;
                int p = (6 * lane) >> 5, s = (6 * lane) & 31;
                unsigned int minha = 0u;
#pragma unroll
                for (int i = 0; i < 6; i++) {
                    unsigned int u = i == p ? campo << s : (i == p + 1 && s > 26 ? campo >> (32 - s) : 0u);
#pragma unroll
                    for (int o = 16; o > 0; o >>= 1) u |= __shfl_xor_sync(0xffffffffu, u, o);
                    if (lane == i) minha = u;
                }
                if (lane < 6) ((unsigned int*)dados)[(b0 + b) * 6 + lane] = minha;
            }
        }
    }
}

// `atencao_faixa` com o cache compacto: só muda a leitura de K e V.
template <int TIPO>
__device__ void atencao_faixa_kv(const float* __restrict__ q, const void* __restrict__ kc, const __half* __restrict__ ke, const void* __restrict__ vc,
                                 const __half* __restrict__ ve, int nkv, int d, int kvh, int a, int b, float escala, float* sm_m, float* sm_l, float* sm_acc) {
    __shared__ float qs[DMAX];
    __shared__ float wm[32], wl[32];
    __shared__ float wacc[4][DMAX];
    int lane = threadIdx.x & 31, w = threadIdx.x >> 5, nw = blockDim.x >> 5;
    for (int i = threadIdx.x; i < d; i += blockDim.x) qs[i] = q[i];
    __syncthreads();
    int por = d >> 5;
    float acc[DMAX / 32];
    for (int i = 0; i < por; i++) acc[i] = 0.0f;
    float m = TOTAL_MENOS_INF, l = 0.0f;
    for (int j = a + w; j < b; j += nw) {
        size_t b0 = ((size_t)j * nkv + kvh) * por;
        float s = 0.0f;
        for (int i = 0; i < por; i++) s = fmaf(qs[lane + 32 * i], kv_ler<TIPO>(kc, ke, b0 + i, lane), s);
        s = soma_warp(s) * escala;
        float mn = fmaxf(m, s);
        float alfa = expf(m - mn);
        float p = expf(s - mn);
        l = l * alfa + p;
        for (int i = 0; i < por; i++) acc[i] = fmaf(p, kv_ler<TIPO>(vc, ve, b0 + i, lane), acc[i] * alfa);
        m = mn;
    }
    if (lane == 0) {
        wm[w] = m;
        wl[w] = l;
    }
    for (int i = 0; i < por; i++) wacc[w][lane + 32 * i] = acc[i];
    __syncthreads();
    float M = TOTAL_MENOS_INF;
    for (int k = 0; k < nw; k++) M = fmaxf(M, wm[k]);
    for (int i = threadIdx.x; i < d; i += blockDim.x) {
        float v = 0.0f;
        for (int k = 0; k < nw; k++)
            if (wm[k] != TOTAL_MENOS_INF) v += wacc[k][i] * expf(wm[k] - M);
        sm_acc[i] = v;
    }
    if (threadIdx.x == 0) {
        float L = 0.0f;
        for (int k = 0; k < nw; k++)
            if (wm[k] != TOTAL_MENOS_INF) L += wl[k] * expf(wm[k] - M);
        *sm_m = M;
        *sm_l = L;
    }
    __syncthreads();
}

template <int TIPO>
__device__ __forceinline__ void atencao_parcial_corpo(float* __restrict__ parc_acc, float* __restrict__ parc_ml, const float* __restrict__ q, const void* __restrict__ kc,
                                                      const __half* __restrict__ ke, const void* __restrict__ vc, const __half* __restrict__ ve, int nq, int nkv, int d,
                                                      const float* __restrict__ faixa, float escala) {
    __shared__ float sm_acc[DMAX];
    __shared__ float sm_m, sm_l;
    int cab = blockIdx.x, s = blockIdx.y, S = gridDim.y;
    int ini = (int)faixa[0], fim = (int)faixa[1];
    int por = (fim - ini + S - 1) / S;
    int a = ini + s * por, b = min(fim, a + por);
    int kvh = cab / (nq / nkv);
    atencao_faixa_kv<TIPO>(q + (size_t)cab * d, kc, ke, vc, ve, nkv, d, kvh, a, b, escala, &sm_m, &sm_l, sm_acc);
    float* pa = parc_acc + ((size_t)cab * S + s) * d;
    for (int i = threadIdx.x; i < d; i += blockDim.x) pa[i] = sm_acc[i];
    if (threadIdx.x == 0) {
        parc_ml[((size_t)cab * S + s) * 2] = sm_m;
        parc_ml[((size_t)cab * S + s) * 2 + 1] = sm_l;
    }
}

template <int TIPO>
__device__ __forceinline__ void atencao_lote_corpo(float* __restrict__ o, const float* __restrict__ q, const void* __restrict__ kc, const __half* __restrict__ ke,
                                                   const void* __restrict__ vc, const __half* __restrict__ ve, int nq, int nkv, int d, int pos0, int janela, float escala) {
    __shared__ float sm_acc[DMAX];
    __shared__ float sm_m, sm_l;
    int cab = blockIdx.x, t = blockIdx.y;
    int fim = pos0 + t + 1;
    int ini = janela > 0 ? max(0, fim - janela) : 0;
    int kvh = cab / (nq / nkv);
    atencao_faixa_kv<TIPO>(q + ((size_t)t * nq + cab) * d, kc, ke, vc, ve, nkv, d, kvh, ini, fim, escala, &sm_m, &sm_l, sm_acc);
    float* orow = o + ((size_t)t * nq + cab) * d;
    for (int i = threadIdx.x; i < d; i += blockDim.x) orow[i] = sm_acc[i] / sm_l;
}

#define KERNELS_KV(NOME, TIPO)                                                                                                                              \
    extern "C" __global__ void kv_gravar_##NOME(void* dados, __half* esc, const float* x, int cabecas, int d, const float* pos_placa, int pos0) {           \
        kv_gravar_corpo<TIPO>(dados, esc, x, cabecas, d, pos_placa, pos0);                                                                                  \
    }                                                                                                                                                       \
    extern "C" __global__ void atencao_parcial_##NOME(float* parc_acc, float* parc_ml, const float* q, const void* kc, const __half* ke, const void* vc,    \
                                                      const __half* ve, int nq, int nkv, int d, const float* faixa, float escala) {                         \
        atencao_parcial_corpo<TIPO>(parc_acc, parc_ml, q, kc, ke, vc, ve, nq, nkv, d, faixa, escala);                                                       \
    }                                                                                                                                                       \
    extern "C" __global__ void atencao_lote_##NOME(float* o, const float* q, const void* kc, const __half* ke, const void* vc, const __half* ve, int nq,    \
                                                   int nkv, int d, int pos0, int janela, float escala) {                                                    \
        atencao_lote_corpo<TIPO>(o, q, kc, ke, vc, ve, nq, nkv, d, pos0, janela, escala);                                                                   \
    }

KERNELS_KV(bf16, KV_BF16)
KERNELS_KV(q8, KV_Q8)
KERNELS_KV(q6, KV_Q6)

// Atenção BIDIRECIONAL entre n posições (torre de visão): grade (n, cabeças) — os blocos vizinhos são da
// MESMA cabeça e dividem o K/V dela no cache L2; q, k, v e o `[n, nh·d]`.
extern "C" __global__ void atencao_cheia(float* __restrict__ o, const float* __restrict__ q, const float* __restrict__ k, const float* __restrict__ v, int nh, int d,
                                         int n, float escala) {
    __shared__ float sm_acc[DMAX];
    __shared__ float sm_m, sm_l;
    int t = blockIdx.x, cab = blockIdx.y;
    atencao_faixa(q + ((size_t)t * nh + cab) * d, k, v, nh, d, cab, 0, n, escala, &sm_m, &sm_l, sm_acc);
    float* orow = o + ((size_t)t * nh + cab) * d;
    for (int i = threadIdx.x; i < d; i += blockDim.x) orow[i] = sm_acc[i] / sm_l;
}

// Visão: RMSNorm por cabeça (peso `w`; nulo = sem peso e sem giro, o v) + RoPE 2D: a primeira metade da
// cabeça gira com o ângulo de x, a segunda com o de y; em cada metade, pares (i, i + f). `cs`/`sn`:
// `[n][2][f]`. Bloco = (token, cabeça); x e y `[n, nh·d]`.
extern "C" __global__ void norma_rope2d(float* __restrict__ y, const float* __restrict__ x, const float* __restrict__ w, const float* __restrict__ cs,
                                        const float* __restrict__ sn, int nh, int d, int f, float eps) {
    int t = blockIdx.x / nh, c = blockIdx.x % nh;
    const float* xr = x + ((size_t)t * nh + c) * d;
    float* yr = y + ((size_t)t * nh + c) * d;
    float q = 0.0f;
    for (int i = threadIdx.x; i < d; i += blockDim.x) q = fmaf(xr[i], xr[i], q);
    float inv = 1.0f / sqrtf(soma_bloco(q) / (float)d + eps);
    if (!w) {
        for (int i = threadIdx.x; i < d; i += blockDim.x) yr[i] = xr[i] * inv;
        return;
    }
    // cada thread cuida de um par (i, i + f) de uma metade
    for (int j = threadIdx.x; j < 2 * f; j += blockDim.x) {
        int eixo = j / f, i = j % f, b = eixo * 2 * f;
        float c0 = cs[((size_t)t * 2 + eixo) * f + i], s0 = sn[((size_t)t * 2 + eixo) * f + i];
        float a = w[b + i] * (xr[b + i] * inv), bb = w[b + i + f] * (xr[b + i + f] * inv);
        yr[b + i] = a * c0 - bb * s0;
        yr[b + i + f] = bb * c0 + a * s0;
    }
}

// y = clamp(x, lo, hi) (o recorte das lineares da visão).
extern "C" __global__ void limitar(float* __restrict__ y, const float* __restrict__ x, int n, float lo, float hi) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) y[i] = fminf(fmaxf(x[i], lo), hi);
}

// ─── elemento a elemento ─────────────────────────────────────────────────────────────────────────────

// y[r][i] = gelu_tanh(g[r·gp + i]) · u[r·up + i], para r < linhas, i < n. k = sqrt(2/π).
extern "C" __global__ void gelu_mul(float* __restrict__ y, const float* __restrict__ g, int gp, const float* __restrict__ u, int up, int linhas, int n, float k) {
    size_t idx = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= (size_t)linhas * n) return;
    size_t r = idx / n, i = idx % n;
    float v = g[r * gp + i];
    float ge = 0.5f * v * (1.0f + tanhf(k * (v + 0.044715f * v * v * v)));
    y[idx] = ge * u[r * up + i];
}

// y = (a + b) · c.
extern "C" __global__ void somar_escalar(float* __restrict__ y, const float* __restrict__ a, const float* __restrict__ b, int n, float c) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) y[i] = (a[i] + b[i]) * c;
}

// l = tanh(l / cap) · cap, no lugar.
// Argmax de `x[0..n)` (D7: o decode guloso desce só o id, não os 262 mil logits). Um bloco de 1024: o 1º índice
// do maior valor (empate → menor índice; NaN nunca vence), igual ao `ops::argmax` da CPU. Escreve o índice em
// float (exato até 2²⁴) em saida[0].
extern "C" __global__ void argmax(const float* __restrict__ x, int n, float* __restrict__ saida) {
    __shared__ float sv[1024];
    __shared__ int si[1024];
    float bv = -INFINITY;
    int bi = 0x7fffffff;
    for (int i = threadIdx.x; i < n; i += blockDim.x) {
        float v = x[i];
        if (v > bv) {
            bv = v;
            bi = i;
        }
    }
    sv[threadIdx.x] = bv;
    si[threadIdx.x] = bi;
    __syncthreads();
    for (int s = blockDim.x / 2; s > 0; s >>= 1) {
        if (threadIdx.x < s) {
            float v2 = sv[threadIdx.x + s];
            int i2 = si[threadIdx.x + s];
            if (v2 > sv[threadIdx.x] || (v2 == sv[threadIdx.x] && i2 < si[threadIdx.x])) {
                sv[threadIdx.x] = v2;
                si[threadIdx.x] = i2;
            }
        }
        __syncthreads();
    }
    if (threadIdx.x == 0) saida[0] = (float)(si[0] == 0x7fffffff ? 0 : si[0]);
}

extern "C" __global__ void softcap(float* __restrict__ l, int n, float cap) {
    int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) l[i] = tanhf(l[i] / cap) * cap;
}
