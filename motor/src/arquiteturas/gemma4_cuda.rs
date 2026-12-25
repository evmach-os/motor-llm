//! Gemma 4 — forward RESIDENTE na GPU NATIVA (`crate::gpu`, feature `cuda`).
//!
//! O mesmo forward da CPU, enfileirado na placa: a ativação não sai de lá.
//! - **decode** (1 token): o token inteiro (PLE + 35 camadas + norma final + cabeça + softcap, ~500 kernels)
//!   é gravado num grafo CUDA e repetido com um lançamento só. Nenhum argumento muda de um token para o
//!   outro: a posição e a faixa da atenção de cada camada moram num buffer da placa (`posicoes`), e o
//!   RoPE é calculado ali dentro (sen/cos da posição × frequências da camada). Sobem o embedding e a linha
//!   do PLE do token; descem os logits.
//! - **prefill** (vários tokens): em LOTE, em blocos de até 512 tokens — gemm nas lineares, atenção causal
//!   de várias queries, KV escrito direto nas linhas das posições.
//! - **cache KV** em f32, bf16, Q8 ou Q6 (`KvPlaca`): em f32 a norma escreve direto na linha do cache; nos outros, num
//!   rascunho, e um kernel a mais converte e grava.
//! - com observador (teste de referência, painel "camadas"): o caminho em lote, esperando a placa em cada
//!   parte e baixando a saída de cada camada.

use super::*;
use crate::gpu::{Buf, Gpu, Grafo, KvPlaca, PesoGpu, mais};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Tokens por bloco do prefill em lote.
const LOTE_MAX: usize = 512;

struct CamadaGpu {
    qkv: Arc<PesoGpu>,
    qkv_saida: usize,
    o: Arc<PesoGpu>,
    gu: Arc<PesoGpu>,
    inter: usize,
    down: Arc<PesoGpu>,
    porta: Arc<PesoGpu>,
    proj: Arc<PesoGpu>,
    n_entrada: Arc<Buf>,
    n_pos_atencao: Arc<Buf>,
    n_pre_ffn: Arc<Buf>,
    n_pos_ffn: Arc<Buf>,
    n_pos_ple: Arc<Buf>,
    q_norm: Arc<Buf>,
    k_norm: Option<Arc<Buf>>,
    inv_freq: Arc<Buf>,
    flops: u64,
}

/// Buffers de trabalho para `cap` tokens.
struct Trabalho {
    cap: usize,
    x: Buf,
    xn: Buf,
    qkv: Buf,
    q: Buf,
    at: Buf,
    o: Buf,
    gu: Buf,
    meio: Buf,
    mlp: Buf,
    pg: Buf,
    pg2: Buf,
    projm: Buf,
    ple_in: Buf,
    tok: Buf,
    /// K ou V em f32 antes de ir para o cache compacto (`None` com o cache em f32)
    kv: Option<Buf>,
}

struct Dims {
    h: usize,
    n: usize,
    ple: usize,
    nq: usize,
    dmax: usize,
    inter: usize,
    qkv_max: usize,
    /// valores de K por posição na maior camada
    kv_max: usize,
    cache: FormatoCache,
}

impl Trabalho {
    fn novo(g: &Gpu, cap: usize, d: &Dims) -> anyhow::Result<Self> {
        Ok(Self {
            cap,
            x: g.buf(cap * d.h)?,
            xn: g.buf(cap * d.h)?,
            qkv: g.buf(cap * d.qkv_max)?,
            q: g.buf(cap * d.nq * d.dmax)?,
            at: g.buf(cap * d.nq * d.dmax)?,
            o: g.buf(cap * d.h)?,
            gu: g.buf(cap * 2 * d.inter)?,
            meio: g.buf(cap * d.inter)?,
            mlp: g.buf(cap * d.h)?,
            pg: g.buf(cap * d.ple)?,
            pg2: g.buf(cap * d.ple)?,
            projm: g.buf(cap * d.n * d.ple)?,
            ple_in: g.buf(cap * d.n * d.ple)?,
            tok: g.buf(cap * d.n * d.ple)?,
            kv: if d.cache == FormatoCache::F32 { None } else { Some(g.buf(cap * d.kv_max)?) },
        })
    }
}

/// A memória de geração na placa: pesos já localizados, KV cache, buffers e o grafo do decode.
struct EstadoGpu {
    camadas: Vec<CamadaGpu>,
    ple_modelo: Arc<PesoGpu>,
    ple_norma: Arc<Buf>,
    norma_final: Arc<Buf>,
    cabeca: Arc<PesoGpu>,
    /// KV cache `[cap, nkv·d]` das camadas não compartilhadas
    kv: Vec<Option<(KvPlaca, KvPlaca)>>,
    cap: usize,
    dims: Dims,
    um: Trabalho,
    lote: Option<Trabalho>,
    /// `[pos, 0, 0, 0 | ini, fim, 0, 0 por camada]` em f32 (exato até 2²⁴)
    posicoes: Buf,
    host_posicoes: Vec<f32>,
    xn_final: Buf,
    logits: Buf,
    /// o id do decode guloso (argmax na placa), em float
    id: Buf,
    /// rascunho da atenção do decode em partes: (acc, m/l)
    parc: (Buf, Buf),
    /// o token do decode gravado (vale enquanto `cap` não mudar: os ponteiros do KV estão nele)
    grafo: Option<(Grafo, usize)>,
    aquecido: Option<usize>,
}

impl EstadoExterno for EstadoGpu {
    fn bytes(&self) -> usize {
        self.kv.iter().flatten().map(|(k, v)| k.bytes() + v.bytes()).sum()
    }
    fn como_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
    /// As posições além de `n` ficam no cache, mas nada as lê (a faixa da atenção para em `fim`) e o próximo
    /// token as sobrescreve.
    fn truncar(&mut self, _n: usize) -> bool {
        true
    }
}

/// Partes da atenção do decode (mais partes = mais blocos em voo com contexto longo).
fn partes_atencao(cap: usize) -> usize {
    (cap / 256).clamp(1, 32)
}

impl Gemma4 {
    /// Os kernels nativos cobrem este checkpoint? (sem SRQ; cabeças de 32 a 512)
    pub(super) fn cabe_residente_cuda(&self) -> bool {
        if std::env::var_os("MOTOR_SEM_RESIDENTE").is_some() {
            return false;
        }
        let c = &self.cfg;
        let mut ls: Vec<&Linear> = vec![&self.ple_projecao_modelo, &self.cabeca];
        for cam in &self.camadas {
            ls.extend([&cam.at.q, &cam.at.o, &cam.gate, &cam.up, &cam.down, &cam.ple_porta, &cam.ple_projecao]);
            if let Some((k, v, _)) = &cam.at.kv {
                ls.extend([k, v]);
            }
        }
        ls.iter().all(|l| l.srq_entrada == 0.0 && l.srq_saida == 0.0 && l.entrada % 32 == 0)
            && c.num_attention_heads.is_multiple_of(c.num_key_value_heads)
            && self.camadas.iter().all(|cam| cam.at.d % 32 == 0 && cam.at.d <= 512)
    }

    fn preparar_cuda(&self, g: &Gpu, cache: FormatoCache) -> anyhow::Result<EstadoGpu> {
        let c = &self.cfg;
        let (h, n, ple, nq, nkv) = (c.hidden_size, c.num_hidden_layers, c.hidden_size_per_layer_input, c.num_attention_heads, c.num_key_value_heads);
        let fl = |l: &Linear| 2 * (l.entrada * l.saida) as u64;
        let mut camadas = Vec::with_capacity(n);
        for cam in &self.camadas {
            let at = &cam.at;
            let (qkv, qkv_saida, k_norm, f_kv) = match &at.kv {
                Some((k, v, kn)) => (g.peso_fundido(&[&at.q, k, v])?, at.q.saida + k.saida + v.saida, Some(g.vetor_residente(kn)?), fl(k) + fl(v)),
                None => (g.peso_de(&at.q)?, at.q.saida, None, 0),
            };
            camadas.push(CamadaGpu {
                qkv,
                qkv_saida,
                o: g.peso_de(&at.o)?,
                gu: g.peso_fundido(&[&cam.gate, &cam.up])?,
                inter: cam.down.entrada,
                down: g.peso_de(&cam.down)?,
                porta: g.peso_de(&cam.ple_porta)?,
                proj: g.peso_de(&cam.ple_projecao)?,
                n_entrada: g.vetor_residente(&cam.norma_entrada)?,
                n_pos_atencao: g.vetor_residente(&cam.norma_pos_atencao)?,
                n_pre_ffn: g.vetor_residente(&cam.norma_pre_ffn)?,
                n_pos_ffn: g.vetor_residente(&cam.norma_pos_ffn)?,
                n_pos_ple: g.vetor_residente(&cam.norma_pos_ple)?,
                q_norm: g.vetor_residente(&at.q_norm)?,
                k_norm,
                inv_freq: g.vetor_residente(&at.inv_freq)?,
                flops: fl(&at.q) + f_kv + fl(&at.o) + fl(&cam.gate) + fl(&cam.up) + fl(&cam.down) + fl(&cam.ple_porta) + fl(&cam.ple_projecao),
            });
        }
        let dims = Dims {
            h,
            n,
            ple,
            nq,
            dmax: self.camadas.iter().map(|c| c.at.d).max().unwrap_or(256),
            inter: self.camadas.iter().map(|c| c.down.entrada).max().unwrap_or(0),
            qkv_max: camadas.iter().map(|c| c.qkv_saida).max().unwrap_or(0),
            kv_max: nkv * self.camadas.iter().map(|c| c.at.d).max().unwrap_or(256),
            cache,
        };
        let cap = 256;
        let mut kv = Vec::with_capacity(n);
        for cam in &self.camadas {
            kv.push(match cam.at.kv {
                Some(_) => Some((g.kv(cache, cap, nkv * cam.at.d)?, g.kv(cache, cap, nkv * cam.at.d)?)),
                None => None,
            });
        }
        Ok(EstadoGpu {
            camadas,
            ple_modelo: g.peso_de(&self.ple_projecao_modelo)?,
            ple_norma: g.vetor_residente(&self.ple_norma)?,
            norma_final: g.vetor_residente(&self.norma_final)?,
            cabeca: g.peso_de(&self.cabeca)?,
            kv,
            cap,
            um: Trabalho::novo(g, 1, &dims)?,
            lote: None,
            posicoes: g.buf(4 * (n + 1))?,
            host_posicoes: vec![0.0; 4 * (n + 1)],
            xn_final: g.buf(h)?,
            logits: g.buf(self.cabeca.saida)?,
            id: g.buf(1)?,
            parc: (g.buf(nq * 32 * dims.dmax)?, g.buf(nq * 32 * 2)?),
            dims,
            grafo: None,
            aquecido: None,
        })
    }

    /// KV cache com lugar para `posicoes`: dobra (copia o que já tem) quando falta. O grafo gravado aponta
    /// para o cache antigo: fica inválido e é gravado de novo.
    fn garantir_cap_cuda(&self, g: &Gpu, e: &mut EstadoGpu, posicoes: usize) -> anyhow::Result<()> {
        if posicoes <= e.cap {
            return Ok(());
        }
        let novo = posicoes.next_power_of_two().max(2 * e.cap);
        e.grafo = None;
        for kv in &mut e.kv {
            if let Some((k, v)) = kv {
                let (k2, v2) = (g.kv_crescer(k, e.cap, novo)?, g.kv_crescer(v, e.cap, novo)?);
                g.esperar()?; // o antigo só pode ser liberado depois da cópia
                *kv = Some((k2, v2));
            }
        }
        e.cap = novo;
        Ok(())
    }

    pub(super) fn forward_cuda(&self, g: &Gpu, calc: &dyn Calculo, tokens: &[Entrada], estado: &mut Estado, obs: Option<&mut dyn Observador>) -> anyhow::Result<Vec<f32>> {
        self.forward_cuda_resumo(g, calc, tokens, estado, obs, None)
    }

    /// `forward_cuda` que também baixa o resumo (a saída da última camada no último token), sem esperar a placa
    /// camada a camada como o observador faz.
    pub(super) fn forward_cuda_resumo(
        &self,
        g: &Gpu,
        calc: &dyn Calculo,
        tokens: &[Entrada],
        estado: &mut Estado,
        obs: Option<&mut dyn Observador>,
        resumo: Option<&mut Vec<f32>>,
    ) -> anyhow::Result<Vec<f32>> {
        g.ativar()?;
        if estado.gpu.is_none() {
            estado.gpu = Some(Box::new(self.preparar_cuda(g, estado.formato_cache())?));
        }
        let e = estado.gpu.as_mut().expect("estado na placa").como_any().downcast_mut::<EstadoGpu>().expect("estado da placa de outro modelo");
        self.garantir_cap_cuda(g, e, estado.posicao + tokens.len())?;
        let pos0 = estado.posicao;
        let logits = if let ([Entrada::Token(id)], None, None) = (tokens, obs.as_ref(), resumo.as_ref()) {
            self.passo_decode(g, calc, e, *id, pos0)?
        } else {
            // blocos de até LOTE_MAX; o observador vê só o último (é o do último token)
            let mut ini = 0;
            while tokens.len() - ini > LOTE_MAX {
                self.lote(g, calc, e, &tokens[ini..ini + LOTE_MAX], pos0 + ini, false, None, None)?;
                ini += LOTE_MAX;
            }
            self.lote(g, calc, e, &tokens[ini..], pos0 + ini, true, obs, resumo)?
        };
        estado.posicao += tokens.len();
        Ok(logits)
    }

    /// Entradas das posições (na RAM): embedding · √h (ou o vetor pronto da mídia) e a linha do PLE · √ple (a
    /// do token de preenchimento, para a mídia).
    fn entradas_tokens(&self, tokens: &[Entrada]) -> (Vec<f32>, Vec<f32>) {
        let c = &self.cfg;
        let (h, n, ple) = (c.hidden_size, c.num_hidden_layers, c.hidden_size_per_layer_input);
        let (ee, ep) = ((h as f32).sqrt(), (ple as f32).sqrt());
        let mut x = vec![0.0f32; tokens.len() * h];
        let mut tok = vec![0.0f32; tokens.len() * n * ple];
        x.par_chunks_mut(h).zip(tok.par_chunks_mut(n * ple)).zip(tokens.par_iter()).for_each(|((xr, tr), e)| {
            let id_ple = match e {
                Entrada::Token(id) => {
                    for (d, v) in xr.iter_mut().zip(self.embedding.linha(*id as usize)) {
                        *d = v * ee;
                    }
                    *id
                }
                Entrada::Vetor(v) => {
                    xr.copy_from_slice(v);
                    c.pad_token_id
                }
            };
            for (d, v) in tr.iter_mut().zip(self.embedding_por_camada.linha(id_ple as usize)) {
                *d = v * ep;
            }
        });
        (x, tok)
    }

    /// O PLE dos `t` tokens: projeção do embedding · h^-½ → norma por bloco de `ple` → (+ linha do token) · 1/√2.
    fn ple_cuda(&self, g: &Gpu, e: &EstadoGpu, w: &Trabalho, t: usize) -> anyhow::Result<()> {
        let c = &self.cfg;
        let (h, n, ple, eps) = (c.hidden_size, c.num_hidden_layers, c.hidden_size_per_layer_input, c.rms_norm_eps);
        g.r_linear(w.projm.p, &e.ple_modelo, w.x.p, h, n * ple, t)?;
        g.r_rmsnorm(w.ple_in.p, w.projm.p, e.ple_norma.p, t * n, ple, eps, (h as f32).powf(-0.5))?;
        g.r_somar_escalar(w.ple_in.p, w.ple_in.p, w.tok.p, t * n * ple, std::f32::consts::FRAC_1_SQRT_2)
    }

    /// Uma camada para `t` tokens em `w`. Decode (`t` = 1, no grafo): posição e faixa lidas de `e.posicoes`;
    /// lote: posições `pos0..pos0+t`. `medir`: espera a placa no fim de cada parte (observador).
    #[allow(clippy::too_many_arguments)]
    fn camada_cuda(&self, g: &Gpu, e: &EstadoGpu, w: &Trabalho, i: usize, t: usize, decode: bool, pos0: usize, medir: bool) -> anyhow::Result<(Duration, Duration, Duration)> {
        let c = &self.cfg;
        let (h, n, ple, nq, nkv, eps) =
            (c.hidden_size, c.num_hidden_layers, c.hidden_size_per_layer_input, c.num_attention_heads, c.num_key_value_heads, c.rms_norm_eps);
        let (cam, cg) = (&self.camadas[i], &e.camadas[i]);
        let at = &cam.at;
        let d = at.d;
        let (qs, ks) = (nq * d, nkv * d);
        let pos = if decode { (e.posicoes.p, 0, false) } else { (0, pos0, false) };
        let pos_kv = (pos.0, pos.1, true);

        // atenção: pré-norma → q/k/v (fundidas) → norma + RoPE (k e v direto nas linhas das posições)
        let mut tm = Instant::now();
        g.r_rmsnorm(w.xn.p, w.x.p, cg.n_entrada.p, t, h, eps, 1.0)?;
        g.r_linear(w.qkv.p, &cg.qkv, w.xn.p, h, cg.qkv_saida, t)?;
        g.r_norma_rope(w.q.p, w.qkv.p, cg.qkv_saida, cg.q_norm.p, cg.inv_freq.p, (t, nq, d), eps, pos)?;
        if let Some(kn) = &cg.k_norm {
            let (kc, vc) = e.kv[i].as_ref().expect("camada com K/V sem cache");
            match &w.kv {
                None => {
                    g.r_norma_rope(kc.p(), mais(w.qkv.p, qs), cg.qkv_saida, kn.p, cg.inv_freq.p, (t, nkv, d), eps, pos_kv)?;
                    // v_norm sem peso e sem giro
                    g.r_norma_rope(vc.p(), mais(w.qkv.p, qs + ks), cg.qkv_saida, 0, 0, (t, nkv, d), eps, pos_kv)?;
                }
                // cache compacto: a mesma norma num rascunho (a fila roda em ordem: K e V dividem o mesmo)
                Some(r) => {
                    g.r_norma_rope(r.p, mais(w.qkv.p, qs), cg.qkv_saida, kn.p, cg.inv_freq.p, (t, nkv, d), eps, pos)?;
                    g.r_kv_gravar(kc, r.p, (t, nkv, d), (pos.0, pos.1))?;
                    g.r_norma_rope(r.p, mais(w.qkv.p, qs + ks), cg.qkv_saida, 0, 0, (t, nkv, d), eps, pos)?;
                    g.r_kv_gravar(vc, r.p, (t, nkv, d), (pos.0, pos.1))?;
                }
            }
        }
        let (kc, vc) = e.kv[at.fonte_kv].as_ref().expect("fonte sem KV");
        if decode {
            let partes = partes_atencao(e.cap);
            g.r_atencao_kv(w.at.p, w.q.p, (kc, vc), (nq, nkv, d), e.posicoes.em(4 * (i + 1)), 1.0, partes, (e.parc.0.p, e.parc.1.p))?;
        } else {
            g.r_atencao_lote_kv(w.at.p, w.q.p, (kc, vc), (nq, nkv, d), t, pos0, at.janela.unwrap_or(0), 1.0)?;
        }
        g.r_linear(w.o.p, &cg.o, w.at.p, qs, h, t)?;
        g.r_somar_norma(w.x.p, w.o.p, cg.n_pos_atencao.p, t, h, eps, 1.0)?;
        let d_op = marco(g, &mut tm, medir)?;

        // MLP: pré-norma → gate+up (fundidas) → GELU-tanh(g)·u → down → pós-norma + residual
        g.r_rmsnorm(w.xn.p, w.x.p, cg.n_pre_ffn.p, t, h, eps, 1.0)?;
        g.r_linear(w.gu.p, &cg.gu, w.xn.p, h, 2 * cg.inter, t)?;
        g.r_gelu_mul(w.meio.p, (w.gu.p, 2 * cg.inter), (mais(w.gu.p, cg.inter), 2 * cg.inter), t, cg.inter)?;
        g.r_linear(w.mlp.p, &cg.down, w.meio.p, cg.inter, h, t)?;
        g.r_somar_norma(w.x.p, w.mlp.p, cg.n_pos_ffn.p, t, h, eps, 1.0)?;
        let d_mlp = marco(g, &mut tm, medir)?;

        // PLE: porta(x) → GELU · PLE da camada → projeção → pós-norma + residual → · layer_scalar
        g.r_linear(w.pg.p, &cg.porta, w.x.p, h, ple, t)?;
        g.r_gelu_mul(w.pg2.p, (w.pg.p, ple), (mais(w.ple_in.p, i * ple), n * ple), t, ple)?;
        g.r_linear(w.o.p, &cg.proj, w.pg2.p, ple, h, t)?;
        g.r_somar_norma(w.x.p, w.o.p, cg.n_pos_ple.p, t, h, eps, cam.escalar)?;
        let d_ple = marco(g, &mut tm, medir)?;
        Ok((d_op, d_mlp, d_ple))
    }

    /// Norma final + cabeça + softcap da linha `linha` de `w.x` → `e.logits`.
    fn cabeca_cuda(&self, g: &Gpu, e: &EstadoGpu, w: &Trabalho, linha: usize) -> anyhow::Result<()> {
        let c = &self.cfg;
        let h = c.hidden_size;
        let vocab = self.cabeca.saida;
        g.r_rmsnorm(e.xn_final.p, mais(w.x.p, linha * h), e.norma_final.p, 1, h, c.rms_norm_eps, 1.0)?;
        g.r_gemv(e.logits.p, &e.cabeca, e.xn_final.p, h, vocab)?;
        if let Some(cap) = c.final_logit_softcapping {
            g.r_softcap(e.logits.p, vocab, cap)?;
        }
        Ok(())
    }

    /// O token do decode inteiro na fila (só lê `e`: pode ser gravado uma vez e repetido).
    fn corpo_decode(&self, g: &Gpu, e: &EstadoGpu) -> anyhow::Result<()> {
        self.ple_cuda(g, e, &e.um, 1)?;
        for i in 0..self.camadas.len() {
            self.camada_cuda(g, e, &e.um, i, 1, true, 0, false)?;
        }
        self.cabeca_cuda(g, e, &e.um, 0)
    }

    fn passo_decode(&self, g: &Gpu, calc: &dyn Calculo, e: &mut EstadoGpu, id: u32, pos: usize) -> anyhow::Result<Vec<f32>> {
        self.rodar_decode(g, calc, e, id, pos)?;
        let mut l = vec![0.0f32; self.cabeca.saida];
        g.baixar(&mut l, e.logits.p)?; // a única espera do token
        Ok(l)
    }

    /// D7 — decode guloso: o token passa pela placa e o argmax também; desce só o id (4 bytes, não os 262 mil
    /// logits). Devolve o próximo token.
    pub(super) fn proximo_guloso_cuda(&self, g: &Gpu, calc: &dyn Calculo, id: u32, estado: &mut Estado) -> anyhow::Result<u32> {
        g.ativar()?;
        let e = estado.gpu.as_mut().expect("estado na placa").como_any().downcast_mut::<EstadoGpu>().expect("estado da placa de outro modelo");
        self.garantir_cap_cuda(g, e, estado.posicao + 1)?;
        self.rodar_decode(g, calc, e, id, estado.posicao)?;
        g.r_argmax(e.logits.p, self.cabeca.saida, e.id.p)?;
        let mut v = [0.0f32];
        g.baixar(&mut v, e.id.p)?; // a única espera do token
        estado.posicao += 1;
        Ok(v[0] as u32)
    }

    /// O token pelo grafo do decode (até os logits, na placa).
    fn rodar_decode(&self, g: &Gpu, calc: &dyn Calculo, e: &mut EstadoGpu, id: u32, pos: usize) -> anyhow::Result<()> {
        let (x0, tok) = self.entradas_tokens(&[Entrada::Token(id)]);
        let fim = pos + 1;
        e.host_posicoes[0] = pos as f32;
        for (i, cam) in self.camadas.iter().enumerate() {
            e.host_posicoes[4 * (i + 1)] = cam.at.janela.map(|w| fim.saturating_sub(w)).unwrap_or(0) as f32;
            e.host_posicoes[4 * (i + 1) + 1] = fim as f32;
        }
        g.subir(e.um.x.p, &x0)?;
        g.subir(e.um.tok.p, &tok)?;
        g.subir(e.posicoes.p, &e.host_posicoes)?;
        if let Some((grafo, cap)) = &e.grafo
            && *cap == e.cap
        {
            g.rodar(grafo)?;
        } else if e.aquecido == Some(e.cap) {
            let grafo = g.gravar(|| self.corpo_decode(g, e))?;
            g.rodar(&grafo)?;
            e.grafo = Some((grafo, e.cap));
        } else {
            // primeira vez com este cache: roda direto (o driver carrega os kernels), grava no próximo
            self.corpo_decode(g, e)?;
            e.aquecido = Some(e.cap);
        }
        let fl = |l: &Linear| 2 * (l.entrada * l.saida) as u64;
        calc.anotar(fl(&self.ple_projecao_modelo) + e.camadas.iter().map(|c| c.flops).sum::<u64>() + fl(&self.cabeca), 2 + 7 * e.camadas.len() as u64);
        Ok(())
    }

    /// `tokens` em lote nas posições `pos0..`; devolve os logits do último (se `ultimo`).
    #[allow(clippy::too_many_arguments)]
    fn lote(
        &self,
        g: &Gpu,
        calc: &dyn Calculo,
        e: &mut EstadoGpu,
        tokens: &[Entrada],
        pos0: usize,
        ultimo: bool,
        mut obs: Option<&mut dyn Observador>,
        resumo: Option<&mut Vec<f32>>,
    ) -> anyhow::Result<Vec<f32>> {
        let t = tokens.len();
        let h = self.cfg.hidden_size;
        if e.lote.as_ref().is_none_or(|w| w.cap < t) {
            e.lote = None; // libera o antigo antes de alocar o novo
            e.lote = Some(Trabalho::novo(g, t.next_power_of_two().clamp(16, LOTE_MAX), &e.dims)?);
        }
        let ini = Instant::now();
        let (x0, tok) = self.entradas_tokens(tokens);
        let w = e.lote.as_ref().expect("lote");
        g.subir(w.x.p, &x0)?;
        g.subir(w.tok.p, &tok)?;
        if let Some(o) = obs.as_deref_mut() {
            o.camada(0, &x0[(t - 1) * h..], ini.elapsed(), &[]);
        }
        self.ple_cuda(g, e, w, t)?;
        let medir = obs.is_some();
        for i in 0..self.camadas.len() {
            let (a, b, c) = self.camada_cuda(g, e, w, i, t, false, pos0, medir)?;
            if let Some(o) = obs.as_deref_mut() {
                let mut xh = vec![0.0f32; h];
                g.baixar(&mut xh, mais(w.x.p, (t - 1) * h))?;
                o.camada(i + 1, &xh, a + b + c, &[("operador", a), ("mlp", b), ("ple", c)]);
            }
        }
        if let Some(r) = resumo {
            // a saída da última camada no último token (antes da norma final, que a cabeça aplica num buffer à parte)
            r.resize(h, 0.0);
            g.baixar(r, mais(w.x.p, (t - 1) * h))?;
        }
        let fl = |l: &Linear| 2 * (l.entrada * l.saida) as u64;
        let mut flops = t as u64 * (fl(&self.ple_projecao_modelo) + e.camadas.iter().map(|c| c.flops).sum::<u64>());
        let mut l = Vec::new();
        if ultimo {
            self.cabeca_cuda(g, e, w, t - 1)?;
            l = vec![0.0f32; self.cabeca.saida];
            g.baixar(&mut l, e.logits.p)?;
            flops += fl(&self.cabeca);
        } else {
            g.esperar()?;
        }
        calc.anotar(flops, 2 + 7 * e.camadas.len() as u64);
        Ok(l)
    }
}

/// Fim de uma parte da camada: com `medir`, espera a placa (o tempo é da parte); sem, só enfileirou.
fn marco(g: &Gpu, t: &mut Instant, medir: bool) -> anyhow::Result<Duration> {
    if medir {
        g.esperar()?;
    }
    let d = t.elapsed();
    *t = Instant::now();
    Ok(d)
}
