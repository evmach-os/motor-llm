// O que o Rust usa do xatlas: malha -> cortes e coordenadas de textura, num quadro só.
#include "xatlas.h"
#include <algorithm>
#include <cmath>
#include <cstring>

extern "C" {
struct Aberta {
    xatlas::Atlas *atlas;
    uint32_t vertices, indices, largura, altura;
};

// 0 = pronto
int malha_abrir(const float *pontos, const float *normais, uint32_t n, const uint32_t *indices, uint32_t ni, uint32_t lado, uint32_t folga, Aberta *saida) {
    xatlas::Atlas *a = xatlas::Create();
    xatlas::MeshDecl d;
    d.vertexPositionData = pontos;
    d.vertexPositionStride = 12;
    d.vertexNormalData = normais;
    d.vertexNormalStride = 12;
    d.vertexCount = n;
    d.indexData = indices;
    d.indexCount = ni;
    d.indexFormat = xatlas::IndexFormat::UInt32;
    if (xatlas::AddMesh(a, d, 1) != xatlas::AddMeshError::Success) {
        xatlas::Destroy(a);
        return 1;
    }
    xatlas::ChartOptions c;
    c.normalSeamWeight = 1001.0f; // quina viva = corte na textura
    c.maxIterations = 4;
    xatlas::PackOptions p;
    p.padding = folga;
    p.bilinear = true;
    p.blockAlign = true; // muito mais rápido
    xatlas::ComputeCharts(a, c);
    // com o tamanho fixo, o xatlas abriria um segundo quadro para o que sobra: a escala é que se ajusta ao lado pedido
    double area = 0;
    for (uint32_t i = 0; i + 2 < ni; i += 3) {
        const float *x = pontos + 3 * indices[i], *y = pontos + 3 * indices[i + 1], *z = pontos + 3 * indices[i + 2];
        double u[3], v[3];
        for (int k = 0; k < 3; k++) u[k] = y[k] - x[k], v[k] = z[k] - x[k];
        double q[3] = {u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]};
        area += 0.5 * std::sqrt(q[0] * q[0] + q[1] * q[1] + q[2] * q[2]);
    }
    p.texelsPerUnit = (float)(lado * std::sqrt(0.6 / std::max(area, 1e-30)));
    for (int vez = 0; vez < 3; vez++) {
        xatlas::PackCharts(a, p);
        double k = lado / std::sqrt((double)a->width * a->height);
        if (a->width == 0 || a->height == 0 || (k > 0.93 && k < 1.07)) break;
        p.texelsPerUnit *= (float)k;
    }
    if (a->meshCount != 1 || a->atlasCount != 1 || a->width == 0 || a->height == 0) {
        xatlas::Destroy(a);
        return 2;
    }
    *saida = {a, a->meshes[0].vertexCount, a->meshes[0].indexCount, a->width, a->height};
    return 0;
}

// `quadro` = -1 para o vértice que ficou fora
void malha_copiar(const Aberta *s, float *uv, uint32_t *origem, int32_t *quadro, uint32_t *indices) {
    const xatlas::Mesh &m = s->atlas->meshes[0];
    for (uint32_t i = 0; i < m.vertexCount; i++) {
        uv[2 * i] = m.vertexArray[i].uv[0];
        uv[2 * i + 1] = m.vertexArray[i].uv[1];
        origem[i] = m.vertexArray[i].xref;
        quadro[i] = m.vertexArray[i].atlasIndex;
    }
    std::memcpy(indices, m.indexArray, sizeof(uint32_t) * m.indexCount);
}

void malha_soltar(Aberta *s) { xatlas::Destroy(s->atlas); }
}
