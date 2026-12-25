//! Forward RESIDENTE na GPU: a ativação não sai da placa entre uma conta e outra.
//!
//! No caminho "linear a linear" (`gpu.rs`), cada linear sobe a entrada, aloca a saída, roda o kernel,
//! sincroniza e baixa o resultado. Isso custa ~0,3 ms fixos por chamada, mais a CPU fazendo normas,
//! atenção e GELU entre uma chamada e outra. A carga chega em rajadas e a placa nem sai do modo de
//! economia (ver `docs/PERFIL_GPU_GEMMA.md`).
//!
//! Aqui o token inteiro é enfileirado numa fila (stream) só, com `async_on`: residual, normas, RoPE,
//! KV cache, atenção, GELU, PLE, cabeça e softcap. Os buffers são alocados uma vez, por conversa. Uma
//! sincronização por token, quando os logits descem.
//!
//! Os kernels recebem PONTEIROS da placa + tamanhos (com deslocamento: "a linha `pos` do KV cache",
//! "a parte `u` do gate+up fundido"), então escrevem direto no lugar, sem alocar. Cada um é a mesma
//! conta da função de `ops`/`comum` que substitui; a ordem das somas muda (redução em árvore), então o
//! resultado bate com a CPU a ~1e-6, não bit a bit. O teste `tests/residente.rs` confere cada kernel.

#![allow(unsafe_op_in_unsafe_fn)] // os kernels cutile são `unsafe fn` (ponteiros) e o DSL não aceita blocos `unsafe` em todo lugar

use crate::gpu::{Gpu, PesoGpu, erro};
use anyhow::Result;
use cutile::cuda_async::device_buffer::DevicePointer;
use cutile::prelude::*;

#[cutile::module]
mod residentes {
    use cutile::core::*;

    unsafe fn vetor<T: ElementType>(p: *mut T, n: i32) -> Tensor<T, { [-1] }> {
        let forma: Shape<{ [-1] }> = Shape::<{ [-1] }> { dims: &[n] };
        let passos: Array<{ [-1] }> = Array::<{ [-1] }> { dims: &[1i32] };
        let pt: PointerTile<*mut T, { [] }> = pointer_to_tile(p);
        make_tensor_view(pt, forma, passos, new_token_unordered())
    }

    unsafe fn matriz<T: ElementType>(p: *mut T, linhas: i32, colunas: i32) -> Tensor<T, { [-1, -1] }> {
        let forma: Shape<{ [-1, -1] }> = Shape::<{ [-1, -1] }> { dims: &[linhas, colunas] };
        let passos: Array<{ [-1, -1] }> = Array::<{ [-1, -1] }> { dims: &[colunas, 1i32] };
        let pt: PointerTile<*mut T, { [] }> = pointer_to_tile(p);
        make_tensor_view(pt, forma, passos, new_token_unordered())
    }

    /// z = W·x, W `[saida, K]` em f32. Bloco = 16 saídas; K percorrido em fatias de 128.
    #[cutile::entry()]
    unsafe fn gemv_f32<const K: i32>(z: *mut f32, w: *mut f32, x: *mut f32, saida: i32) {
        let wt: Tensor<f32, { [-1, -1] }> = matriz(w, saida, K);
        let xt: Tensor<f32, { [-1] }> = vetor(x, K);
        let mut zt: Tensor<f32, { [-1] }> = vetor(z, saida);
        let pw = wt.partition(shape![16, 128]);
        let px = xt.partition(shape![128]);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let mut acc: Tile<f32, { [16] }> = constant(0.0f32, shape![16]);
        for i in 0i32..(K / 128) {
            let tw: Tile<f32, { [16, 128] }> = pw.load([pid.0, i]);
            let tx: Tile<f32, { [128] }> = px.load([i]);
            let txb: Tile<f32, { [16, 128] }> = tx.reshape(shape![1, 128]).broadcast(shape![16, 128]);
            let parcial: Tile<f32, { [16] }> = reduce_sum(tw * txb, 1i32);
            acc = acc + parcial;
        }
        zt.partition_mut(shape![16]).store(acc, [pid.0]);
    }

    /// O mesmo com W em bf16 (convertido para f32 na fatia — exato).
    #[cutile::entry()]
    unsafe fn gemv_bf16<const K: i32>(z: *mut f32, w: *mut bf16, x: *mut f32, saida: i32) {
        let wt: Tensor<bf16, { [-1, -1] }> = matriz(w, saida, K);
        let xt: Tensor<f32, { [-1] }> = vetor(x, K);
        let mut zt: Tensor<f32, { [-1] }> = vetor(z, saida);
        let pw = wt.partition(shape![16, 128]);
        let px = xt.partition(shape![128]);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let mut acc: Tile<f32, { [16] }> = constant(0.0f32, shape![16]);
        for i in 0i32..(K / 128) {
            let tw: Tile<bf16, { [16, 128] }> = pw.load([pid.0, i]);
            let twf: Tile<f32, { [16, 128] }> = convert_tile(tw);
            let tx: Tile<f32, { [128] }> = px.load([i]);
            let txb: Tile<f32, { [16, 128] }> = tx.reshape(shape![1, 128]).broadcast(shape![16, 128]);
            let parcial: Tile<f32, { [16] }> = reduce_sum(twf * txb, 1i32);
            acc = acc + parcial;
        }
        zt.partition_mut(shape![16]).store(acc, [pid.0]);
    }

    /// gemv bf16, bloco = 16 saídas, fatias de BK na entrada, a entrada dividida em S partes (split-K:
    /// `grid = (saida/16, S)`); cada parte escreve sua soma parcial em `z[s]` (`[S, saida]`) e
    /// `somar_partes` junta. Com S = 1 escreve direto. (16 fixo: com BM genérico o JIT mistura `[BM]` e `[16]`.)
    #[cutile::entry()]
    unsafe fn gemv_bf16_16<const BK: i32, const K: i32, const S: i32>(z: *mut f32, w: *mut bf16, x: *mut f32, saida: i32) {
        let wt: Tensor<bf16, { [-1, -1] }> = matriz(w, saida, K);
        let xt: Tensor<f32, { [-1] }> = vetor(x, K);
        let mut zt: Tensor<f32, { [-1, -1] }> = matriz(z, S, saida);
        let pw = wt.partition(shape![16, BK]);
        let px = xt.partition(shape![BK]);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let passos: i32 = K / BK / S;
        let i0: i32 = pid.1 * passos;
        let mut acc: Tile<f32, { [16] }> = constant(0.0f32, shape![16]);
        for i in i0..(i0 + passos) {
            let tw: Tile<bf16, { [16, BK] }> = pw.load([pid.0, i]);
            let twf: Tile<f32, { [16, BK] }> = convert_tile(tw);
            let tx: Tile<f32, { [BK] }> = px.load([i]);
            let txb: Tile<f32, { [16, BK] }> = tx.reshape(shape![1, BK]).broadcast(shape![16, BK]);
            let prod: Tile<f32, { [16, BK] }> = twf * txb;
            let parcial: Tile<f32, { [16] }> = reduce_sum(prod, 1i32);
            acc = acc + parcial;
        }
        let acc2: Tile<f32, { [1, 16] }> = acc.reshape(shape![1, 16]);
        zt.partition_mut(shape![1, 16]).store(acc2, [pid.1, pid.0]);
    }

    /// gemv bf16, bloco = 8 saídas, fatias de BK na entrada, a entrada dividida em S partes (split-K:
    /// `grid = (saida/8, S)`); cada parte escreve sua soma parcial em `z[s]` (`[S, saida]`) e
    /// `somar_partes` junta. Com S = 1 escreve direto. (8 fixo: com BM genérico o JIT mistura `[BM]` e `[8]`.)
    #[cutile::entry()]
    unsafe fn gemv_bf16_8<const BK: i32, const K: i32, const S: i32>(z: *mut f32, w: *mut bf16, x: *mut f32, saida: i32) {
        let wt: Tensor<bf16, { [-1, -1] }> = matriz(w, saida, K);
        let xt: Tensor<f32, { [-1] }> = vetor(x, K);
        let mut zt: Tensor<f32, { [-1, -1] }> = matriz(z, S, saida);
        let pw = wt.partition(shape![8, BK]);
        let px = xt.partition(shape![BK]);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let passos: i32 = K / BK / S;
        let i0: i32 = pid.1 * passos;
        let mut acc: Tile<f32, { [8] }> = constant(0.0f32, shape![8]);
        for i in i0..(i0 + passos) {
            let tw: Tile<bf16, { [8, BK] }> = pw.load([pid.0, i]);
            let twf: Tile<f32, { [8, BK] }> = convert_tile(tw);
            let tx: Tile<f32, { [BK] }> = px.load([i]);
            let txb: Tile<f32, { [8, BK] }> = tx.reshape(shape![1, BK]).broadcast(shape![8, BK]);
            let prod: Tile<f32, { [8, BK] }> = twf * txb;
            let parcial: Tile<f32, { [8] }> = reduce_sum(prod, 1i32);
            acc = acc + parcial;
        }
        let acc2: Tile<f32, { [1, 8] }> = acc.reshape(shape![1, 8]);
        zt.partition_mut(shape![1, 8]).store(acc2, [pid.1, pid.0]);
    }

    /// z = Σ_s partes[s] — fecha o split-K (`partes`: `[S, n]`), bloco = C saídas.
    #[cutile::entry()]
    unsafe fn somar_partes<const C: i32, const S: i32>(z: *mut f32, partes: *mut f32, n: i32) {
        let pt: Tensor<f32, { [-1, -1] }> = matriz(partes, S, n);
        let mut zt: Tensor<f32, { [-1] }> = vetor(z, n);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let t: Tile<f32, { [S, C] }> = pt.partition(shape![S, C]).load([0i32, pid.0]);
        let soma: Tile<f32, { [C] }> = reduce_sum(t, 0i32);
        zt.partition_mut(shape![C]).store(soma, [pid.0]);
    }

    /// `ops::rmsnorm` por linha (bloco = linha), com a entrada multiplicada por `a` antes:
    /// y = w ⊙ ((a·x) / sqrt(média((a·x)²) + eps)). `n` múltiplo de C; `nf` = n em f32.
    #[cutile::entry()]
    unsafe fn rmsnorm<const C: i32>(y: *mut f32, x: *mut f32, w: *mut f32, linhas: i32, n: i32, nf: f32, eps: f32, a: f32) {
        let xt: Tensor<f32, { [-1, -1] }> = matriz(x, linhas, n);
        let wt: Tensor<f32, { [-1] }> = vetor(w, n);
        let mut yt: Tensor<f32, { [-1, -1] }> = matriz(y, linhas, n);
        let px = xt.partition(shape![1, C]);
        let pw = wt.partition(shape![C]);
        let mut py = yt.partition_mut(shape![1, C]);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let ta: Tile<f32, { [1, C] }> = broadcast_scalar(a, shape![1, C]);
        let mut soma: Tile<f32, { [1, C] }> = constant(0.0f32, shape![1, C]);
        for i in 0i32..(n / C) {
            let t: Tile<f32, { [1, C] }> = px.load([pid.0, i]) * ta;
            soma = soma + t * t;
        }
        let s: Tile<f32, { [1] }> = reduce_sum(soma, 1i32);
        let tn: Tile<f32, { [1] }> = broadcast_scalar(nf, shape![1]);
        let te: Tile<f32, { [1] }> = broadcast_scalar(eps, shape![1]);
        let media: Tile<f32, { [1] }> = true_div(s, tn);
        let ms: Tile<f32, { [1] }> = media + te;
        let raiz: Tile<f32, { [1] }> = sqrt(ms, rounding::NearestEven, ftz::Disabled);
        let um: Tile<f32, { [1] }> = constant(1.0f32, shape![1]);
        let inv: Tile<f32, { [1] }> = true_div(um, raiz);
        let invb: Tile<f32, { [1, C] }> = inv.reshape(shape![1, 1]).broadcast(shape![1, C]);
        for i in 0i32..(n / C) {
            let t: Tile<f32, { [1, C] }> = px.load([pid.0, i]) * ta;
            let tw: Tile<f32, { [1, C] }> = pw.load([i]).reshape(shape![1, C]);
            let r: Tile<f32, { [1, C] }> = tw * (t * invb);
            py.store(r, [pid.0, i]);
        }
    }

    /// Residual com pós-norma: x = (x + rmsnorm(r, w)) · s — um bloco só (é o vetor `hidden`).
    #[cutile::entry()]
    unsafe fn somar_norma<const C: i32>(x: *mut f32, r: *mut f32, w: *mut f32, n: i32, nf: f32, eps: f32, s: f32) {
        let mut xt: Tensor<f32, { [-1] }> = vetor(x, n);
        let rt: Tensor<f32, { [-1] }> = vetor(r, n);
        let wt: Tensor<f32, { [-1] }> = vetor(w, n);
        let pr = rt.partition(shape![C]);
        let pw = wt.partition(shape![C]);
        let mut soma: Tile<f32, { [C] }> = constant(0.0f32, shape![C]);
        for i in 0i32..(n / C) {
            let t: Tile<f32, { [C] }> = pr.load([i]);
            soma = soma + t * t;
        }
        let soma2: Tile<f32, { [1, C] }> = soma.reshape(shape![1, C]);
        let tot: Tile<f32, { [1] }> = reduce_sum(soma2, 1i32);
        let tn: Tile<f32, { [1] }> = broadcast_scalar(nf, shape![1]);
        let te: Tile<f32, { [1] }> = broadcast_scalar(eps, shape![1]);
        let media: Tile<f32, { [1] }> = true_div(tot, tn);
        let ms: Tile<f32, { [1] }> = media + te;
        let raiz: Tile<f32, { [1] }> = sqrt(ms, rounding::NearestEven, ftz::Disabled);
        let um: Tile<f32, { [1] }> = constant(1.0f32, shape![1]);
        let inv: Tile<f32, { [1] }> = true_div(um, raiz);
        let invb: Tile<f32, { [C] }> = inv.broadcast(shape![C]);
        let ts: Tile<f32, { [C] }> = broadcast_scalar(s, shape![C]);
        let mut px = xt.partition_mut(shape![C]);
        for i in 0i32..(n / C) {
            let tx: Tile<f32, { [C] }> = px.load([i]);
            let t: Tile<f32, { [C] }> = pr.load([i]);
            let tw: Tile<f32, { [C] }> = pw.load([i]);
            let r: Tile<f32, { [C] }> = (tx + tw * (t * invb)) * ts;
            px.store(r, [i]);
        }
    }

    /// Por cabeça (bloco): RMSNorm de dimensão D com peso `w`, depois RoPE "rotate_half" com `cs`/`sn`
    /// (M = D/2 valores). Com w = 1, cs = 1, sn = 0 vira a norma sem peso e sem giro (o `v` do Gemma).
    /// O destino `y` é `[linhas_y, cabecas·D]` e a linha escrita vem da MEMÓRIA da placa (`yl[0]`, em
    /// f32): o KV cache escreve na linha `pos` sem que o argumento mude de um token para o outro — é o
    /// que deixa o token inteiro ser gravado num grafo CUDA e repetido.
    #[cutile::entry()]
    unsafe fn norma_rope<const D: i32, const M: i32>(
        y: *mut f32,
        x: *mut f32,
        w: *mut f32,
        cs: *mut f32,
        sn: *mut f32,
        cabecas: i32,
        nf: f32,
        eps: f32,
        yl: *mut f32,
        linhas_y: i32,
    ) {
        let lt: Tensor<f32, { [-1] }> = vetor(yl, 4i32);
        let l1: Tile<f32, { [1] }> = lt.partition(shape![1]).load([0i32]);
        let l0: Tile<f32, { [] }> = l1.reshape(shape![]);
        let lf: f32 = tile_to_scalar(l0);
        let linha: i32 = convert_scalar::<i32>(lf);
        let xt: Tensor<f32, { [-1, -1] }> = matriz(x, cabecas, D);
        let mut yt: Tensor<f32, { [-1, -1] }> = matriz(y, linhas_y, cabecas * D);
        let wt: Tensor<f32, { [-1] }> = vetor(w, D);
        let ct: Tensor<f32, { [-1] }> = vetor(cs, M);
        let st: Tensor<f32, { [-1] }> = vetor(sn, M);
        let px = xt.partition(shape![1, M]);
        let pw = wt.partition(shape![M]);
        let mut py = yt.partition_mut(shape![1, M]);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let x1: Tile<f32, { [1, M] }> = px.load([pid.0, 0i32]);
        let x2: Tile<f32, { [1, M] }> = px.load([pid.0, 1i32]);
        let q1: Tile<f32, { [1, M] }> = x1 * x1;
        let q2: Tile<f32, { [1, M] }> = x2 * x2;
        let s1: Tile<f32, { [1] }> = reduce_sum(q1, 1i32);
        let s2: Tile<f32, { [1] }> = reduce_sum(q2, 1i32);
        let s: Tile<f32, { [1] }> = s1 + s2;
        let tn: Tile<f32, { [1] }> = broadcast_scalar(nf, shape![1]);
        let te: Tile<f32, { [1] }> = broadcast_scalar(eps, shape![1]);
        let media: Tile<f32, { [1] }> = true_div(s, tn);
        let ms: Tile<f32, { [1] }> = media + te;
        let raiz: Tile<f32, { [1] }> = sqrt(ms, rounding::NearestEven, ftz::Disabled);
        let um: Tile<f32, { [1] }> = constant(1.0f32, shape![1]);
        let inv: Tile<f32, { [1] }> = true_div(um, raiz);
        let invb: Tile<f32, { [1, M] }> = inv.reshape(shape![1, 1]).broadcast(shape![1, M]);
        let w1: Tile<f32, { [1, M] }> = pw.load([0i32]).reshape(shape![1, M]);
        let w2: Tile<f32, { [1, M] }> = pw.load([1i32]).reshape(shape![1, M]);
        let n1: Tile<f32, { [1, M] }> = w1 * (x1 * invb);
        let n2: Tile<f32, { [1, M] }> = w2 * (x2 * invb);
        let c: Tile<f32, { [1, M] }> = ct.partition(shape![M]).load([0i32]).reshape(shape![1, M]);
        let sn1: Tile<f32, { [1, M] }> = st.partition(shape![M]).load([0i32]).reshape(shape![1, M]);
        let r1: Tile<f32, { [1, M] }> = n1 * c - n2 * sn1;
        let r2: Tile<f32, { [1, M] }> = n2 * c + n1 * sn1;
        py.store(r1, [linha, 2i32 * pid.0]);
        py.store(r2, [linha, 2i32 * pid.0 + 1i32]);
    }

    /// Atenção de UM token (decode), cabeça de q por bloco, softmax "online" em fatias de BN posições.
    /// `kc`/`vc`: `[cap, nkv·D]`; entram as posições `[ini, fim)` (janela deslizante + causal).
    /// Escala 1.0 (q e k já normados, como o Gemma 4). Fora de `[ini, fim)` o escore vira −∞ por
    /// `select` (não por soma: uma posição nunca escrita é zero, mas `select` não depende disso).
    #[cutile::entry()]
    unsafe fn atencao<const D: i32, const BN: i32>(
        o: *mut f32,
        q: *mut f32,
        kc: *mut f32,
        vc: *mut f32,
        nq: i32,
        nkv: i32,
        cap: i32,
        faixa: *mut f32,
    ) {
        // `[ini, fim]` vem da MEMÓRIA da placa (f32, exato até 2²⁴), não de argumento: (1) o cutile
        // especializa o kernel pela divisibilidade de cada inteiro recebido — com `fim` inteiro, cada
        // posição nova recompilava (JIT de segundos); (2) argumento fixo ⇒ o token cabe num grafo CUDA
        let ft: Tensor<f32, { [-1] }> = vetor(faixa, 4i32);
        let pf = ft.partition(shape![1]);
        let a1: Tile<f32, { [1] }> = pf.load([0i32]);
        let b1: Tile<f32, { [1] }> = pf.load([1i32]);
        let a0: Tile<f32, { [] }> = a1.reshape(shape![]);
        let b0: Tile<f32, { [] }> = b1.reshape(shape![]);
        let ini_f: f32 = tile_to_scalar(a0);
        let fim_f: f32 = tile_to_scalar(b0);
        let ini: i32 = convert_scalar::<i32>(ini_f);
        let fim: i32 = convert_scalar::<i32>(fim_f);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let cab = pid.0;
        let kvh = cab / (nq / nkv);
        let qt: Tensor<f32, { [-1, -1] }> = matriz(q, nq, D);
        let kt: Tensor<f32, { [-1, -1] }> = matriz(kc, cap, nkv * D);
        let vt: Tensor<f32, { [-1, -1] }> = matriz(vc, cap, nkv * D);
        let mut ot: Tensor<f32, { [-1, -1] }> = matriz(o, nq, D);
        let tq: Tile<f32, { [1, D] }> = qt.partition(shape![1, D]).load([cab, 0i32]);
        let tqb: Tile<f32, { [BN, D] }> = tq.broadcast(shape![BN, D]);
        let pk = kt.partition(shape![BN, D]);
        let pv = vt.partition(shape![BN, D]);
        let mut m: Tile<f32, { [1] }> = constant(f32::NEG_INFINITY, shape![1]);
        let mut l: Tile<f32, { [1] }> = constant(0.0f32, shape![1]);
        let mut acc: Tile<f32, { [1, D] }> = constant(0.0f32, shape![1, D]);
        let deslocs: Tile<i32, { [BN] }> = iota(shape![BN]);
        let deslocs: Tile<i32, { [1, BN] }> = deslocs.reshape(shape![1, BN]);
        let tini: Tile<i32, { [1, BN] }> = broadcast_scalar(ini, shape![1, BN]);
        let tfim: Tile<i32, { [1, BN] }> = broadcast_scalar(fim, shape![1, BN]);
        let menos_inf: Tile<f32, { [1, BN] }> = constant(f32::NEG_INFINITY, shape![1, BN]);
        let j0: i32 = ini / BN;
        let j1: i32 = ceil_div(fim, BN);
        for j in j0..j1 {
            let tk: Tile<f32, { [BN, D] }> = pk.load([j, kvh]);
            let prod: Tile<f32, { [BN, D] }> = tk * tqb;
            let esc: Tile<f32, { [BN] }> = reduce_sum(prod, 1i32);
            let esc: Tile<f32, { [1, BN] }> = esc.reshape(shape![1, BN]);
            let pos: Tile<i32, { [1, BN] }> = broadcast_scalar(j * BN, shape![1, BN]) + deslocs;
            let depois: Tile<bool, { [1, BN] }> = ge_tile(pos, tini);
            let antes: Tile<bool, { [1, BN] }> = lt_tile(pos, tfim);
            let dentro: Tile<bool, { [1, BN] }> = depois & antes;
            let esc: Tile<f32, { [1, BN] }> = select(dentro, esc, menos_inf);
            let mx: Tile<f32, { [1] }> = reduce_max(esc, 1i32);
            let mn: Tile<f32, { [1] }> = max_tile(m, mx);
            let mnb: Tile<f32, { [1, BN] }> = mn.reshape(shape![1, 1]).broadcast(shape![1, BN]);
            let dif: Tile<f32, { [1, BN] }> = esc - mnb;
            let p: Tile<f32, { [1, BN] }> = exp(dif);
            let difm: Tile<f32, { [1] }> = m - mn;
            let alfa: Tile<f32, { [1] }> = exp(difm);
            let lp: Tile<f32, { [1] }> = reduce_sum(p, 1i32);
            l = l * alfa + lp;
            let tv: Tile<f32, { [BN, D] }> = pv.load([j, kvh]);
            let pb: Tile<f32, { [BN, D] }> = p.reshape(shape![BN, 1]).broadcast(shape![BN, D]);
            let pv2: Tile<f32, { [BN, D] }> = pb * tv;
            let contrib: Tile<f32, { [D] }> = reduce_sum(pv2, 0i32);
            let alfab: Tile<f32, { [1, D] }> = alfa.reshape(shape![1, 1]).broadcast(shape![1, D]);
            let contrib: Tile<f32, { [1, D] }> = contrib.reshape(shape![1, D]);
            acc = acc * alfab + contrib;
            m = mn;
        }
        let lb: Tile<f32, { [1, D] }> = l.reshape(shape![1, 1]).broadcast(shape![1, D]);
        let saida: Tile<f32, { [1, D] }> = true_div(acc, lb);
        ot.partition_mut(shape![1, D]).store(saida, [cab, 0i32]);
    }

    /// y = gelu_tanh(g) · u, elemento a elemento (`ops::gelu_tanh`, mesma ordem das contas).
    /// `k` = sqrt(2/π) calculado na CPU como lá.
    #[cutile::entry()]
    unsafe fn gelu_mul<const C: i32>(y: *mut f32, g: *mut f32, u: *mut f32, n: i32, k: f32) {
        let gt: Tensor<f32, { [-1] }> = vetor(g, n);
        let ut: Tensor<f32, { [-1] }> = vetor(u, n);
        let mut yt: Tensor<f32, { [-1] }> = vetor(y, n);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let v: Tile<f32, { [C] }> = gt.partition(shape![C]).load([pid.0]);
        let tu: Tile<f32, { [C] }> = ut.partition(shape![C]).load([pid.0]);
        let c3: Tile<f32, { [C] }> = constant(0.044715f32, shape![C]);
        let tk: Tile<f32, { [C] }> = broadcast_scalar(k, shape![C]);
        let meio: Tile<f32, { [C] }> = constant(0.5f32, shape![C]);
        let um: Tile<f32, { [C] }> = constant(1.0f32, shape![C]);
        let cubo: Tile<f32, { [C] }> = c3 * v * v * v;
        let dentro: Tile<f32, { [C] }> = tk * (v + cubo);
        let th: Tile<f32, { [C] }> = tanh(dentro);
        let ge: Tile<f32, { [C] }> = meio * v * (um + th);
        let r: Tile<f32, { [C] }> = ge * tu;
        yt.partition_mut(shape![C]).store(r, [pid.0]);
    }

    /// y = (a + b) · c, elemento a elemento.
    #[cutile::entry()]
    unsafe fn somar_escalar<const C: i32>(y: *mut f32, a: *mut f32, b: *mut f32, n: i32, c: f32) {
        let at: Tensor<f32, { [-1] }> = vetor(a, n);
        let bt: Tensor<f32, { [-1] }> = vetor(b, n);
        let mut yt: Tensor<f32, { [-1] }> = vetor(y, n);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let ta: Tile<f32, { [C] }> = at.partition(shape![C]).load([pid.0]);
        let tb: Tile<f32, { [C] }> = bt.partition(shape![C]).load([pid.0]);
        let tc: Tile<f32, { [C] }> = broadcast_scalar(c, shape![C]);
        let r: Tile<f32, { [C] }> = (ta + tb) * tc;
        yt.partition_mut(shape![C]).store(r, [pid.0]);
    }

    /// Softcap dos logits, no lugar: l = tanh(l / cap) · cap.
    #[cutile::entry()]
    unsafe fn softcap<const C: i32>(l: *mut f32, n: i32, cap: f32) {
        let mut lt: Tensor<f32, { [-1] }> = vetor(l, n);
        let pid: (i32, i32, i32) = get_tile_block_id();
        let mut pl = lt.partition_mut(shape![C]);
        let t: Tile<f32, { [C] }> = pl.load([pid.0]);
        let tc: Tile<f32, { [C] }> = broadcast_scalar(cap, shape![C]);
        let q: Tile<f32, { [C] }> = true_div(t, tc);
        let th: Tile<f32, { [C] }> = tanh(q);
        let r: Tile<f32, { [C] }> = th * tc;
        pl.store(r, [pid.0]);
    }
}

/// Tile do gemv bf16 por forma (bloco de saídas, fatia da entrada, partes do split-K), medido na bancada
/// (`examples/gemv_bancada.rs`, RTX 3080 Ti): bloco de 8 saídas rende ~2× o de 16 (mais blocos em voo);
/// fatia de 512 quando cabe; e as matrizes de entrada longa e saída estreita (down 12288×1536) dividem
/// a entrada em 2 — sem isso, 192 blocos percorrem 12 mil colunas cada um em série (61 → 237 GB/s).
pub(crate) fn variante_gemv(entrada: usize, saida: usize) -> (usize, usize, usize) {
    let bk = if entrada % 512 == 0 {
        512
    } else if entrada % 256 == 0 {
        256
    } else {
        128
    };
    let s = if entrada > 4096 && saida <= 4096 && (entrada / bk) % 2 == 0 { 2 } else { 1 };
    (8, bk, s)
}

/// Tempo total parado esperando a placa (`baixar`), para o perfil separar CPU (enfileirar) × placa.
static ESPERA_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Segundos esperando a placa desde o início do processo (o perfil subtrai do tempo total).
pub fn segundos_esperando() -> f64 {
    ESPERA_NS.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e9
}

/// Fatia dos vetores elemento a elemento (todos os tamanhos usados são múltiplos de 256).
pub(crate) const PEDACO: usize = 256;

/// Endereço na placa (f32) — com deslocamento, aponta para o meio de um buffer.
pub type Ptr = DevicePointer<f32>;

/// `p + n` elementos.
pub fn mais(p: Ptr, n: usize) -> Ptr {
    // SAFETY: só se desloca dentro do buffer de origem (quem chama garante o tamanho).
    unsafe { DevicePointer::from_cu_deviceptr(p.cu_deviceptr() + (n * 4) as u64) }
}

/// Um buffer f32 na placa, alocado uma vez (zerado).
pub struct Buf {
    t: Tensor<f32>,
    pub n: usize,
}

impl Buf {
    pub fn novo(n: usize) -> Result<Self> {
        Ok(Self { t: api::zeros::<f32>(&[n.max(1)]).sync().map_err(erro)?, n })
    }
    pub fn p(&self) -> Ptr {
        self.t.device_pointer()
    }
    pub fn em(&self, desloc: usize) -> Ptr {
        mais(self.p(), desloc)
    }
}

/// Um grafo CUDA instanciado (ver `Gpu::gravar`).
pub(crate) struct Grafo {
    grafo: cutile::cuda_core::sys::CUgraph,
    exec: cutile::cuda_core::sys::CUgraphExec,
}

// SAFETY: identificadores opacos do driver; o driver sincroniza o uso por dentro.
unsafe impl Send for Grafo {}

impl Drop for Grafo {
    fn drop(&mut self) {
        unsafe {
            let _ = cutile::cuda_core::sys::cuGraphExecDestroy(self.exec);
            let _ = cutile::cuda_core::sys::cuGraphDestroy(self.grafo);
        }
    }
}

/// Ponteiro de um vetor residente (`Gpu::vetor_residente`).
pub(crate) fn ptr_de(t: &Tensor<f32>) -> Ptr {
    t.device_pointer()
}

fn grade(blocos: usize) -> (u32, u32, u32) {
    (blocos as u32, 1, 1)
}

impl Gpu {
    /// z = W·x (W residente `[saida, entrada]`), enfileirado. bf16 vai pela variante escolhida por
    /// `variante_gemv` (ver `examples/gemv_bancada.rs`); f32 (QAT desquantizado) pelo kernel simples.
    /// `partes`: rascunho de `2·saida` valores para o split-K.
    pub(crate) fn r_gemv(&self, z: Ptr, w: &PesoGpu, x: Ptr, entrada: usize, saida: usize, partes: Ptr) -> Result<()> {
        debug_assert!(entrada % 128 == 0 && saida % 16 == 0);
        match w {
            PesoGpu::Bf16(_) => self.r_gemv_g(z, w, x, entrada, saida, variante_gemv(entrada, saida), partes),
            PesoGpu::F32(t) => unsafe {
                residentes::gemv_f32(z, t.device_pointer(), x, saida as i32)
                    .generics(vec![entrada.to_string()])
                    .grid(grade(saida / 16))
                    .async_on(&self.fila)
                    .map(|_| ())
            }
            .map_err(erro),
        }
    }

    /// y = rmsnorm(a·x) por linha de `n`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn r_rmsnorm(&self, y: Ptr, x: Ptr, w: Ptr, linhas: usize, n: usize, eps: f32, a: f32) -> Result<()> {
        debug_assert!(n % PEDACO == 0);
        unsafe {
            residentes::rmsnorm(y, x, w, linhas as i32, n as i32, n as f32, eps, a)
                .generics(vec![PEDACO.to_string()])
                .grid(grade(linhas))
                .async_on(&self.fila)
        }
        .map(|_| ())
        .map_err(erro)
    }

    /// x = (x + rmsnorm(r, w)) · s.
    pub(crate) fn r_somar_norma(&self, x: Ptr, r: Ptr, w: Ptr, n: usize, eps: f32, s: f32) -> Result<()> {
        debug_assert!(n % PEDACO == 0);
        unsafe {
            residentes::somar_norma(x, r, w, n as i32, n as f32, eps, s)
                .generics(vec![PEDACO.to_string()])
                .grid(grade(1))
                .async_on(&self.fila)
        }
        .map(|_| ())
        .map_err(erro)
    }

    /// y[linha][c] = rope(rmsnorm(x[c], w)) para cada cabeça c de dimensão d; `y` tem `linhas_y` linhas
    /// de `cabecas·d` e a linha vem de `yl[0]` (na placa).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn r_norma_rope(&self, y: Ptr, x: Ptr, w: Ptr, cs: Ptr, sn: Ptr, cabecas: usize, d: usize, eps: f32, (yl, linhas_y): (Ptr, usize)) -> Result<()> {
        unsafe {
            residentes::norma_rope(y, x, w, cs, sn, cabecas as i32, d as f32, eps, yl, linhas_y as i32)
                .generics(vec![d.to_string(), (d / 2).to_string()])
                .grid(grade(cabecas))
                .async_on(&self.fila)
        }
        .map(|_| ())
        .map_err(erro)
    }

    /// Atenção de um token sobre as posições `[ini, fim)` do cache — `faixa` aponta para `[ini, fim]` na
    /// placa (f32).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn r_atencao(&self, o: Ptr, q: Ptr, kc: Ptr, vc: Ptr, (nq, nkv, d): (usize, usize, usize), cap: usize, faixa: Ptr) -> Result<()> {
        // fatia de posições: o tile [BN, D] fica em 4096 valores (16 × 256 ou 8 × 512)
        let bn = (4096 / d).max(1);
        debug_assert!(cap % bn == 0);
        unsafe {
            residentes::atencao(o, q, kc, vc, nq as i32, nkv as i32, cap as i32, faixa)
                .generics(vec![d.to_string(), bn.to_string()])
                .grid(grade(nq))
                .async_on(&self.fila)
        }
        .map(|_| ())
        .map_err(erro)
    }

    /// y = gelu_tanh(g) · u.
    pub(crate) fn r_gelu_mul(&self, y: Ptr, g: Ptr, u: Ptr, n: usize) -> Result<()> {
        debug_assert!(n % PEDACO == 0);
        let k = (2.0f32 / std::f32::consts::PI).sqrt();
        unsafe {
            residentes::gelu_mul(y, g, u, n as i32, k)
                .generics(vec![PEDACO.to_string()])
                .grid(grade(n / PEDACO))
                .async_on(&self.fila)
        }
        .map(|_| ())
        .map_err(erro)
    }

    /// y = (a + b) · c.
    pub(crate) fn r_somar_escalar(&self, y: Ptr, a: Ptr, b: Ptr, n: usize, c: f32) -> Result<()> {
        debug_assert!(n % PEDACO == 0);
        unsafe {
            residentes::somar_escalar(y, a, b, n as i32, c)
                .generics(vec![PEDACO.to_string()])
                .grid(grade(n / PEDACO))
                .async_on(&self.fila)
        }
        .map(|_| ())
        .map_err(erro)
    }

    /// l = tanh(l / cap) · cap.
    pub(crate) fn r_softcap(&self, l: Ptr, n: usize, cap: f32) -> Result<()> {
        debug_assert!(n % PEDACO == 0);
        unsafe { residentes::softcap(l, n as i32, cap).generics(vec![PEDACO.to_string()]).grid(grade(n / PEDACO)).async_on(&self.fila) }
            .map(|_| ())
            .map_err(erro)
    }

    /// Copia `v` da RAM para a placa (na fila; da memória paginável o driver copia antes de voltar).
    pub(crate) fn subir(&self, destino: Ptr, v: &[f32]) -> Result<()> {
        unsafe { cutile::cuda_core::memcpy_htod_async(destino.cu_deviceptr(), v.as_ptr(), v.len(), &self.fila) }.map_err(erro)
    }

    /// Copia da placa para `v` e espera a fila inteira terminar.
    pub(crate) fn baixar(&self, v: &mut [f32], origem: Ptr) -> Result<()> {
        let t = std::time::Instant::now();
        let r = unsafe {
            cutile::cuda_core::memcpy_dtoh_async(v.as_mut_ptr(), origem.cu_deviceptr(), v.len(), &self.fila).map_err(erro)?;
            self.fila.synchronize().map_err(erro)
        };
        ESPERA_NS.fetch_add(t.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
        r
    }

    /// Cópia dentro da placa (crescer o KV cache).
    pub(crate) fn copiar(&self, destino: Ptr, origem: Ptr, n: usize) -> Result<()> {
        unsafe { cutile::cuda_core::memcpy_dtod_async::<f32>(destino.cu_deviceptr(), origem.cu_deviceptr(), n, &self.fila) }.map_err(erro)
    }

    /// Grava num grafo CUDA tudo o que `f` enfileirar (nada roda agora); `rodar` repete o grafo inteiro
    /// com um lançamento só — no Gemma são ~600 kernels por token, e lançar cada um custa ~20 µs de CPU.
    /// Pré-requisito: os kernels já compilados (JIT) e argumentos que não mudam entre os tokens.
    pub(crate) fn gravar(&self, f: impl FnOnce() -> Result<()>) -> Result<Grafo> {
        use cutile::cuda_core::IntoResult;
        const RELAXADO: cutile::cuda_core::sys::CUstreamCaptureMode = 2;
        unsafe { self.fila.begin_capture(RELAXADO) }.map_err(erro)?;
        let r = f();
        let grafo = unsafe { self.fila.end_capture() }.map_err(erro)?; // fecha a captura mesmo com erro
        if let Err(e) = r {
            unsafe {
                let _ = cutile::cuda_core::sys::cuGraphDestroy(grafo);
            }
            return Err(e);
        }
        let mut exec = std::mem::MaybeUninit::uninit();
        unsafe { cutile::cuda_core::sys::cuGraphInstantiateWithFlags(exec.as_mut_ptr(), grafo, 0).result() }.map_err(erro)?;
        Ok(Grafo { grafo, exec: unsafe { exec.assume_init() } })
    }

    /// Enfileira o grafo gravado.
    pub(crate) fn rodar(&self, g: &Grafo) -> Result<()> {
        use cutile::cuda_core::IntoResult;
        unsafe { cutile::cuda_core::sys::cuGraphLaunch(g.exec, self.fila.cu_stream()).result() }.map_err(erro)
    }

    /// Espera tudo o que foi enfileirado.
    pub(crate) fn esperar(&self) -> Result<()> {
        unsafe { self.fila.synchronize() }.map_err(erro)
    }
}

impl Gpu {
    /// gemv bf16 com tile (bm × bk) e split-K em `s` partes (`partes`: buffer `[s, saida]` quando s > 1).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn r_gemv_g(&self, z: Ptr, w: &PesoGpu, x: Ptr, entrada: usize, saida: usize, (bm, bk, s): (usize, usize, usize), partes: Ptr) -> Result<()> {
        let PesoGpu::Bf16(t) = w else { return self.r_gemv(z, w, x, entrada, saida, partes) };
        let destino = if s > 1 { partes } else { z };
        let g = vec![bk.to_string(), entrada.to_string(), s.to_string()];
        let grade_g = ((saida / bm) as u32, s as u32, 1);
        unsafe {
            match bm {
                16 => residentes::gemv_bf16_16(destino, t.device_pointer(), x, saida as i32).generics(g).grid(grade_g).async_on(&self.fila).map(|_| ()),
                8 => residentes::gemv_bf16_8(destino, t.device_pointer(), x, saida as i32).generics(g).grid(grade_g).async_on(&self.fila).map(|_| ()),
                _ => panic!("gemv: bloco de {bm} saídas não existe (16 ou 8)"),
            }
        }
        .map_err(erro)?;
        if s > 1 {
            let c = 128.min(saida);
            unsafe {
                residentes::somar_partes(z, partes, saida as i32)
                    .generics(vec![c.to_string(), s.to_string()])
                    .grid(grade(saida / c))
                    .async_on(&self.fila)
                    .map(|_| ())
            }
            .map_err(erro)?;
        }
        Ok(())
    }
}

// --- só para os testes de kernel (`tests/residente.rs`): cada kernel contra a função da CPU --------

/// Testes: sobe `v`, roda `f` com os ponteiros, baixa `n_saida` valores do primeiro buffer.
#[doc(hidden)]
pub fn testar(g: &Gpu, entradas: &[&[f32]], n_saida: usize, f: impl FnOnce(&Gpu, Ptr, &[Ptr]) -> Result<()>) -> Result<Vec<f32>> {
    let saida = Buf::novo(n_saida)?;
    let bufs: Vec<Buf> = entradas.iter().map(|v| Buf::novo(v.len())).collect::<Result<_>>()?;
    for (b, v) in bufs.iter().zip(entradas) {
        g.subir(b.p(), v)?;
    }
    let ps: Vec<Ptr> = bufs.iter().map(|b| b.p()).collect();
    f(g, saida.p(), &ps)?;
    let mut y = vec![0.0f32; n_saida];
    g.baixar(&mut y, saida.p())?;
    Ok(y)
}

#[doc(hidden)]
pub mod teste {
    //! Reexporta os lançadores para `tests/residente.rs` (o resto do crate usa `pub(crate)`).
    use super::*;
    pub fn rmsnorm(g: &Gpu, y: Ptr, x: Ptr, w: Ptr, linhas: usize, n: usize, eps: f32, a: f32) -> Result<()> {
        g.r_rmsnorm(y, x, w, linhas, n, eps, a)
    }
    pub fn somar_norma(g: &Gpu, x: Ptr, r: Ptr, w: Ptr, n: usize, eps: f32, s: f32) -> Result<()> {
        g.r_somar_norma(x, r, w, n, eps, s)
    }
    /// `linha`: `(ponteiro para [linha, …] na placa, linhas de y)`.
    #[allow(clippy::too_many_arguments)]
    pub fn norma_rope(g: &Gpu, y: Ptr, x: Ptr, w: Ptr, cs: Ptr, sn: Ptr, cabecas: usize, d: usize, eps: f32, linha: (Ptr, usize)) -> Result<()> {
        g.r_norma_rope(y, x, w, cs, sn, cabecas, d, eps, linha)
    }
    /// `faixa`: ponteiro para `[ini, fim]` na placa.
    #[allow(clippy::too_many_arguments)]
    pub fn atencao(g: &Gpu, o: Ptr, q: Ptr, kc: Ptr, vc: Ptr, dims: (usize, usize, usize), cap: usize, faixa: Ptr) -> Result<()> {
        g.r_atencao(o, q, kc, vc, dims, cap, faixa)
    }
    pub fn gelu_mul(g: &Gpu, y: Ptr, a: Ptr, b: Ptr, n: usize) -> Result<()> {
        g.r_gelu_mul(y, a, b, n)
    }
    pub fn softcap(g: &Gpu, l: Ptr, n: usize, cap: f32) -> Result<()> {
        g.r_softcap(l, n, cap)
    }
    pub fn gemv(g: &Gpu, z: Ptr, l: &crate::comum::Linear, x: Ptr) -> Result<()> {
        let w = g.peso_de(l)?;
        let partes = super::Buf::novo(2 * l.saida)?;
        g.r_gemv(z, &w, x, l.entrada, l.saida, partes.p())?;
        g.esperar() // `partes` é liberado ao sair
    }
    /// Variante de tile/split-K (bancada e teste).
    #[allow(clippy::too_many_arguments)]
    pub fn gemv_g(g: &Gpu, z: Ptr, l: &crate::comum::Linear, x: Ptr, v: (usize, usize, usize), partes: Ptr) -> Result<()> {
        let w = g.peso_de(l)?;
        g.r_gemv_g(z, &w, x, l.entrada, l.saida, v, partes)
    }
    pub fn esperar(g: &Gpu) -> Result<()> {
        g.esperar()
    }
    pub fn novo_buf(n: usize) -> Result<super::Buf> {
        super::Buf::novo(n)
    }
    pub fn subir(g: &Gpu, p: Ptr, v: &[f32]) -> Result<()> {
        g.subir(p, v)
    }
    pub fn baixar(g: &Gpu, v: &mut [f32], p: Ptr) -> Result<()> {
        g.baixar(v, p)
    }
    pub fn copiar(g: &Gpu, destino: Ptr, origem: Ptr, n: usize) -> Result<()> {
        g.copiar(destino, origem, n)
    }
    pub use super::{Ptr, mais};
}

