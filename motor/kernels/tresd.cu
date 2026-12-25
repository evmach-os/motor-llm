// Kernels do TripoSR nativo que não existem em motor.cu (o gemm e a atenção são os de lá). Num fatbin à parte
// (`kernels/tresd.fatbin`), carregado só quando se gera um modelo 3D. Mesma compilação: `rodar.ps1 -Acao kernels`.
#include <stddef.h>

// LayerNorm por linha: y = w ⊙ (x − média) / sqrt(variância + eps) + b. Bloco = linha.
__device__ float somar_bloco(float v) {
    __shared__ float parc[256];
    parc[threadIdx.x] = v;
    __syncthreads();
    for (int s = blockDim.x / 2; s > 0; s >>= 1) {
        if (threadIdx.x < s) parc[threadIdx.x] += parc[threadIdx.x + s];
        __syncthreads();
    }
    float t = parc[0];
    __syncthreads();
    return t;
}

extern "C" __global__ void t3_norma(float* __restrict__ y, const float* __restrict__ x, const float* __restrict__ w, const float* __restrict__ b, int n, float eps) {
    const float* xr = x + (size_t)blockIdx.x * n;
    float* yr = y + (size_t)blockIdx.x * n;
    float s = 0.0f;
    for (int i = threadIdx.x; i < n; i += blockDim.x) s += xr[i];
    float m = somar_bloco(s) / (float)n;
    s = 0.0f;
    for (int i = threadIdx.x; i < n; i += blockDim.x) s = fmaf(xr[i] - m, xr[i] - m, s);
    float inv = 1.0f / sqrtf(somar_bloco(s) / (float)n + eps);
    for (int i = threadIdx.x; i < n; i += blockDim.x) yr[i] = fmaf(w[i], (xr[i] - m) * inv, b[i]);
}

__device__ __forceinline__ float gelu(float v) { return 0.5f * v * (1.0f + erff(v * 0.70710678118654752f)); }

// modo 0: x = gelu(x); modo 1: x = silu(x).
extern "C" __global__ void t3_ativar(float* x, size_t n, int modo) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) x[i] = modo ? x[i] / (1.0f + expf(-x[i])) : gelu(x[i]);
}

// GEGLU: cada linha de x tem 2n valores; y = x[..n] ⊙ gelu(x[n..]).
extern "C" __global__ void t3_geglu(float* __restrict__ y, const float* __restrict__ x, int linhas, int n) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= (size_t)linhas * n) return;
    size_t r = i / n, c = i % n;
    y[i] = x[r * 2 * n + c] * gelu(x[r * 2 * n + n + c]);
}

// y[r][c] += b[r·passo + c] (passo 0 = a mesma linha para todas: o viés de uma linear).
extern "C" __global__ void t3_somar(float* __restrict__ y, const float* __restrict__ b, int linhas, int n, int passo) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i < (size_t)linhas * n) y[i] += b[(i / n) * passo + i % n];
}

// Amostra bilinear dos três planos (grid_sample, align_corners=False, zeros fora). planos `[3][lado][lado][c]`,
// pontos `[n][3]` em −1..1, y `[n][larg]` com 3·c valores e o resto zero.
extern "C" __global__ void t3_amostrar(float* __restrict__ y, const float* __restrict__ planos, const float* __restrict__ pontos, int n, int lado, int c, int larg) {
    size_t i = (size_t)blockIdx.x * blockDim.x + threadIdx.x;
    if (i >= (size_t)n * larg) return;
    int p = i / larg, k = i % larg, plano = k / c, canal = k % c;
    if (plano > 2) {
        y[i] = 0.0f;
        return;
    }
    const float* q = pontos + (size_t)p * 3;
    float u = plano == 2 ? q[1] : q[0], v = plano == 0 ? q[1] : q[2];
    float fx = ((u + 1.0f) * lado - 1.0f) * 0.5f, fy = ((v + 1.0f) * lado - 1.0f) * 0.5f;
    float x0 = floorf(fx), y0 = floorf(fy), s = 0.0f;
    for (int j = 0; j < 4; j++) {
        int xi = (int)x0 + (j & 1), yi = (int)y0 + (j >> 1);
        float peso = ((j & 1) ? fx - x0 : x0 + 1.0f - fx) * ((j >> 1) ? fy - y0 : y0 + 1.0f - fy);
        if (xi >= 0 && xi < lado && yi >= 0 && yi < lado) s = fmaf(peso, planos[(((size_t)plano * lado + yi) * lado + xi) * c + canal], s);
    }
    y[i] = s;
}
