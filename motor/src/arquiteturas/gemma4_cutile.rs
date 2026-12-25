//! Gemma 4 — forward residente na GPU pelo **cutile** (só Linux; feature `cutile`). Histórico do estudo:
//! o app do Windows usa o backend nativo (`gemma4_cuda.rs`).

use super::*;
use crate::gpu::{Gpu, PesoGpu};
use crate::residente::{Buf, Grafo, ptr_de};
use cutile::prelude::Tensor;
use std::sync::Arc;
use std::time::Instant;

// ─── forward residente na GPU ─────────────────────────────────────────────────────────────────────
//
// O mesmo forward de cima, enfileirado inteiro na placa (`crate::residente`): a ativação não sai de lá.
// Por token sobem o embedding (1536), a linha do PLE (8960), os cos/sen do RoPE e as posições; descem
// os logits. O corpo do token (PLE + 35 camadas, ~600 kernels) é gravado num grafo CUDA e repetido com
// um lançamento só: nenhum argumento muda de um token para o outro — o que muda (posição, faixa da
// atenção, cos/sen) mora em buffers da placa. O prompt entra token a token pelo mesmo caminho (a cabeça
// só roda no último).

/// Os pesos de uma camada na placa (os mesmos do cache linear a linear — não duplica memória).
struct CamadaGpu {
    qkv: PesoGpu,
    qkv_saida: usize,
    o: PesoGpu,
    gu: PesoGpu,
    inter: usize,
    down: PesoGpu,
    porta: PesoGpu,
    proj: PesoGpu,
    n_entrada: Arc<Tensor<f32>>,
    n_pos_atencao: Arc<Tensor<f32>>,
    n_pre_ffn: Arc<Tensor<f32>>,
    n_pos_ffn: Arc<Tensor<f32>>,
    n_pos_ple: Arc<Tensor<f32>>,
    q_norm: Arc<Tensor<f32>>,
    k_norm: Option<Arc<Tensor<f32>>>,
    /// FLOPs das lineares desta camada (para o Medidor)
    flops: u64,
}

/// A memória de geração na placa: pesos já localizados, KV cache, buffers de trabalho e o grafo.
struct EstadoGpu {
    camadas: Vec<CamadaGpu>,
    ple_modelo: PesoGpu,
    ple_norma: Arc<Tensor<f32>>,
    norma_final: Arc<Tensor<f32>>,
    cabeca: PesoGpu,
    /// KV cache `[cap, nkv·d]` das camadas não compartilhadas
    kv: Vec<Option<(Buf, Buf)>>,
    cap: usize,
    /// maior dimensão de cabeça (layout do buffer de RoPE: `[camada][cos d/2 | sen d/2]`, passo `dmax`)
    dmax: usize,
    um: Buf,
    zero: Buf,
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
    rope: Buf,
    /// `[pos, 0, 0, 0 | (ini, fim, 0, 0) por camada]` — 4 por item, para cada ponteiro ficar alinhado
    /// a 16 bytes (o cutile também especializa pelo alinhamento do ponteiro)
    posicoes: Buf,
    logits: Buf,
    /// rascunho do split-K do gemv (`2 · saida` das matrizes divididas)
    partes: Buf,
    host_rope: Vec<f32>,
    host_posicoes: Vec<f32>,
    /// o corpo do token gravado (vale enquanto `cap` não mudar: os ponteiros do KV estão nele)
    grafo: Option<(Grafo, usize)>,
    /// `cap` com que o corpo já rodou fora do grafo (kernels compilados): no próximo token, grava
    aquecido: Option<usize>,
}

impl EstadoExterno for EstadoGpu {
    fn bytes(&self) -> usize {
        self.kv.iter().flatten().map(|(k, v)| (k.n + v.n) * 4).sum()
    }
    fn como_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl Gemma4 {
    /// Os kernels residentes cobrem este modelo? (sem SRQ; tamanhos múltiplos das fatias dos kernels)
    /// `MOTOR_SEM_RESIDENTE=1` força o caminho linear a linear (comparação, perfil).
    fn cabe_residente(&self) -> bool {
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
        let p = crate::residente::PEDACO;
        ls.iter().all(|l| l.srq_entrada == 0.0 && l.srq_saida == 0.0 && l.entrada % 128 == 0 && l.saida % 16 == 0)
            && c.hidden_size % p == 0
            && c.hidden_size_per_layer_input % p == 0
            && self.cabeca.saida % p == 0
            && self.camadas.iter().all(|cam| cam.down.entrada % p == 0 && cam.at.d.is_power_of_two() && (256..=4096).contains(&cam.at.d))
    }

    fn preparar_gpu(&self, g: &Gpu) -> Result<EstadoGpu> {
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
                flops: fl(&at.q) + f_kv + fl(&at.o) + fl(&cam.gate) + fl(&cam.up) + fl(&cam.down) + fl(&cam.ple_porta) + fl(&cam.ple_projecao),
            });
        }
        let dmax = self.camadas.iter().map(|c| c.at.d).max().unwrap_or(256);
        let inter = self.camadas.iter().map(|c| c.down.entrada).max().unwrap_or(0);
        let qkv_max = camadas.iter().map(|c| c.qkv_saida).max().unwrap_or(0);
        let cap = 256;
        let mut kv = Vec::with_capacity(n);
        for cam in &self.camadas {
            kv.push(match cam.at.kv {
                Some(_) => Some((Buf::novo(cap * nkv * cam.at.d)?, Buf::novo(cap * nkv * cam.at.d)?)),
                None => None,
            });
        }
        let um = Buf::novo(dmax)?;
        g.subir(um.p(), &vec![1.0f32; dmax])?;
        Ok(EstadoGpu {
            camadas,
            ple_modelo: g.peso_de(&self.ple_projecao_modelo)?,
            ple_norma: g.vetor_residente(&self.ple_norma)?,
            norma_final: g.vetor_residente(&self.norma_final)?,
            cabeca: g.peso_de(&self.cabeca)?,
            kv,
            cap,
            dmax,
            um,
            zero: Buf::novo(dmax / 2)?,
            x: Buf::novo(h)?,
            xn: Buf::novo(h)?,
            qkv: Buf::novo(qkv_max)?,
            q: Buf::novo(nq * dmax)?,
            at: Buf::novo(nq * dmax)?,
            o: Buf::novo(h)?,
            gu: Buf::novo(2 * inter)?,
            meio: Buf::novo(inter)?,
            mlp: Buf::novo(h)?,
            pg: Buf::novo(ple)?,
            pg2: Buf::novo(ple)?,
            projm: Buf::novo(n * ple)?,
            ple_in: Buf::novo(n * ple)?,
            tok: Buf::novo(n * ple)?,
            rope: Buf::novo(n * dmax)?,
            posicoes: Buf::novo(4 * (n + 1))?,
            logits: Buf::novo(self.cabeca.saida)?,
            partes: Buf::novo(2 * 4096)?,
            host_rope: vec![0.0; n * dmax],
            host_posicoes: vec![0.0; 4 * (n + 1)],
            grafo: None,
            aquecido: None,
        })
    }

    /// KV cache com lugar para `posicoes`: dobra (copia o que já tem na placa) quando falta. O grafo
    /// gravado fica inválido (aponta para o cache antigo) e é gravado de novo.
    fn garantir_cap(&self, g: &Gpu, e: &mut EstadoGpu, posicoes: usize) -> Result<()> {
        if posicoes <= e.cap {
            return Ok(());
        }
        let novo = posicoes.next_power_of_two().max(2 * e.cap);
        let nkv = self.cfg.num_key_value_heads;
        e.grafo = None;
        for (cam, kv) in self.camadas.iter().zip(e.kv.iter_mut()) {
            if let Some((k, v)) = kv {
                let ks = nkv * cam.at.d;
                let (k2, v2) = (Buf::novo(novo * ks)?, Buf::novo(novo * ks)?);
                g.copiar(k2.p(), k.p(), e.cap * ks)?;
                g.copiar(v2.p(), v.p(), e.cap * ks)?;
                g.esperar()?; // o antigo só pode ser liberado depois da cópia
                *kv = Some((k2, v2));
            }
        }
        e.cap = novo;
        Ok(())
    }

    fn forward_gpu(&self, g: &Gpu, calc: &dyn Calculo, tokens: &[u32], estado: &mut Estado, obs: Option<&mut dyn Observador>) -> Result<Vec<f32>> {
        if estado.gpu.is_none() {
            estado.gpu = Some(Box::new(self.preparar_gpu(g)?));
        }
        let e = estado.gpu.as_mut().unwrap().como_any().downcast_mut::<EstadoGpu>().expect("estado da placa de outro modelo");
        self.garantir_cap(g, e, estado.posicao + tokens.len())?;
        let (ultimo, antes) = tokens.split_last().expect("forward sem tokens");
        for &id in antes {
            self.passo_gpu(g, calc, e, id, estado.posicao, false, None)?;
            estado.posicao += 1;
        }
        let logits = self.passo_gpu(g, calc, e, *ultimo, estado.posicao, true, obs)?.expect("logits do último token");
        estado.posicao += 1;
        Ok(logits)
    }

    /// Um token: sobe as entradas, roda o corpo (gravado em grafo, ou direto) e, no último, a cabeça.
    /// Com `obs`, o corpo roda direto, sincronizando em cada parte para medir e baixando a saída de cada
    /// camada (é o que o teste de referência e o painel "camadas" usam) — mais lento, só para ver.
    #[allow(clippy::too_many_arguments)]
    fn passo_gpu(
        &self,
        g: &Gpu,
        calc: &dyn Calculo,
        e: &mut EstadoGpu,
        id: u32,
        pos: usize,
        ultimo: bool,
        mut obs: Option<&mut dyn Observador>,
    ) -> Result<Option<Vec<f32>>> {
        let c = &self.cfg;
        let (h, ple, eps) = (c.hidden_size, c.hidden_size_per_layer_input, c.rms_norm_eps);
        let fl = |l: &Linear| 2 * (l.entrada * l.saida) as u64;

        // entradas do token: embedding · √h, linha do PLE · √ple, cos/sen do RoPE, posições
        let ini = Instant::now();
        let escala_emb = (h as f32).sqrt();
        let x0: Vec<f32> = self.embedding.linha(id as usize).into_iter().map(|v| v * escala_emb).collect();
        let escala_ple = (ple as f32).sqrt();
        let tok: Vec<f32> = self.embedding_por_camada.linha(id as usize).into_iter().map(|v| v * escala_ple).collect();
        let dmax = e.dmax;
        let fim = pos + 1;
        e.host_posicoes[0] = pos as f32;
        for (i, cam) in self.camadas.iter().enumerate() {
            let meio = cam.at.d / 2;
            for (j, f) in cam.at.inv_freq.iter().enumerate() {
                let (sn, cs) = (pos as f32 * f).sin_cos();
                e.host_rope[i * dmax + j] = cs;
                e.host_rope[i * dmax + meio + j] = sn;
            }
            e.host_posicoes[4 * (i + 1)] = cam.at.janela.map(|w| fim.saturating_sub(w)).unwrap_or(0) as f32;
            e.host_posicoes[4 * (i + 1) + 1] = fim as f32;
        }
        g.subir(e.x.p(), &x0)?;
        g.subir(e.tok.p(), &tok)?;
        g.subir(e.rope.p(), &e.host_rope)?;
        g.subir(e.posicoes.p(), &e.host_posicoes)?;
        if let Some(o) = obs.as_deref_mut() {
            o.camada(0, &x0, ini.elapsed(), &[]);
        }

        if obs.is_some() {
            self.corpo_gpu(g, e, obs)?;
        } else if let Some((grafo, cap)) = &e.grafo
            && *cap == e.cap
        {
            g.rodar(grafo)?;
        } else if e.aquecido == Some(e.cap) {
            // kernels já compilados com este cache: grava o corpo e roda o grafo
            let grafo = g.gravar(|| self.corpo_gpu(g, e, None))?;
            g.rodar(&grafo)?;
            e.grafo = Some((grafo, e.cap));
        } else {
            // primeira vez com este cache: roda direto (compila os kernels que faltarem)
            self.corpo_gpu(g, e, None)?;
            e.aquecido = Some(e.cap);
        }
        let mut flops = fl(&self.ple_projecao_modelo) + e.camadas.iter().map(|c| c.flops).sum::<u64>();
        let mut chamadas = 1 + 6 * e.camadas.len() as u64;

        let mut saida = None;
        if ultimo {
            let vocab = self.cabeca.saida;
            g.r_rmsnorm(e.xn.p(), e.x.p(), ptr_de(&e.norma_final), 1, h, eps, 1.0)?;
            g.r_gemv(e.logits.p(), &e.cabeca, e.xn.p(), h, vocab, e.partes.p())?;
            if let Some(cap) = c.final_logit_softcapping {
                g.r_softcap(e.logits.p(), vocab, cap)?;
            }
            let mut l = vec![0.0f32; vocab];
            g.baixar(&mut l, e.logits.p())?; // a única espera do token
            flops += fl(&self.cabeca);
            chamadas += 1;
            saida = Some(l);
        }
        calc.anotar(flops, chamadas);
        Ok(saida)
    }

    /// O corpo do token na fila: PLE do token + as camadas. Só lê `e` (os argumentos dos kernels não
    /// dependem da posição — ela está em `e.posicoes`), então pode ser gravado uma vez e repetido.
    fn corpo_gpu(&self, g: &Gpu, e: &EstadoGpu, mut obs: Option<&mut dyn Observador>) -> Result<()> {
        let c = &self.cfg;
        let (h, n, ple, nq, nkv, eps) =
            (c.hidden_size, c.num_hidden_layers, c.hidden_size_per_layer_input, c.num_attention_heads, c.num_key_value_heads, c.rms_norm_eps);
        let medir = obs.is_some();
        let dmax = e.dmax;
        let pp = e.partes.p();

        // PLE do token: projeção do embedding · h^-½ → norma por bloco de `ple` → (+ linha do token) · 1/√2
        g.r_gemv(e.projm.p(), &e.ple_modelo, e.x.p(), h, n * ple, pp)?;
        g.r_rmsnorm(e.ple_in.p(), e.projm.p(), ptr_de(&e.ple_norma), n, ple, eps, (h as f32).powf(-0.5))?;
        g.r_somar_escalar(e.ple_in.p(), e.ple_in.p(), e.tok.p(), n * ple, std::f32::consts::FRAC_1_SQRT_2)?;

        // com observador: espera a fila e mede cada parte; sem, só enfileira
        let marco = |t: &mut Instant| -> Result<std::time::Duration> {
            if medir {
                g.esperar()?;
            }
            let d = t.elapsed();
            *t = Instant::now();
            Ok(d)
        };
        let mut t = Instant::now();
        marco(&mut t)?;
        let linha_pos = (e.posicoes.p(), e.cap); // a linha `pos` do KV cache, lida da placa
        for (i, (cam, cg)) in self.camadas.iter().zip(&e.camadas).enumerate() {
            let at = &cam.at;
            let d = at.d;
            let (qs, ks) = (nq * d, nkv * d);
            let (cs, sn) = (e.rope.em(i * dmax), e.rope.em(i * dmax + d / 2));

            // atenção: pré-norma → q/k/v (fundidas) → norma+RoPE (k e v direto na linha `pos` do cache)
            g.r_rmsnorm(e.xn.p(), e.x.p(), ptr_de(&cg.n_entrada), 1, h, eps, 1.0)?;
            g.r_gemv(e.qkv.p(), &cg.qkv, e.xn.p(), h, cg.qkv_saida, pp)?;
            g.r_norma_rope(e.q.p(), e.qkv.p(), ptr_de(&cg.q_norm), cs, sn, nq, d, eps, (e.zero.p(), 1))?;
            if let Some(kn) = &cg.k_norm {
                let (kc, vc) = e.kv[i].as_ref().expect("camada com K/V sem cache");
                g.r_norma_rope(kc.p(), e.qkv.em(qs), ptr_de(kn), cs, sn, nkv, d, eps, linha_pos)?;
                // v_norm sem peso e sem giro: peso 1, cos 1, sen 0
                g.r_norma_rope(vc.p(), e.qkv.em(qs + ks), e.um.p(), e.um.p(), e.zero.p(), nkv, d, eps, linha_pos)?;
            }
            let (kc, vc) = e.kv[at.fonte_kv].as_ref().expect("fonte sem KV");
            g.r_atencao(e.at.p(), e.q.p(), kc.p(), vc.p(), (nq, nkv, d), e.cap, e.posicoes.em(4 * (i + 1)))?;
            g.r_gemv(e.o.p(), &cg.o, e.at.p(), qs, h, pp)?;
            g.r_somar_norma(e.x.p(), e.o.p(), ptr_de(&cg.n_pos_atencao), h, eps, 1.0)?;
            let d_op = marco(&mut t)?;

            // MLP: pré-norma → gate+up (fundidas) → GELU-tanh(g)·u → down → pós-norma + residual
            g.r_rmsnorm(e.xn.p(), e.x.p(), ptr_de(&cg.n_pre_ffn), 1, h, eps, 1.0)?;
            g.r_gemv(e.gu.p(), &cg.gu, e.xn.p(), h, 2 * cg.inter, pp)?;
            g.r_gelu_mul(e.meio.p(), e.gu.p(), e.gu.em(cg.inter), cg.inter)?;
            g.r_gemv(e.mlp.p(), &cg.down, e.meio.p(), cg.inter, h, pp)?;
            g.r_somar_norma(e.x.p(), e.mlp.p(), ptr_de(&cg.n_pos_ffn), h, eps, 1.0)?;
            let d_mlp = marco(&mut t)?;

            // PLE: porta(x) → GELU · PLE da camada → projeção → pós-norma + residual → · layer_scalar
            g.r_gemv(e.pg.p(), &cg.porta, e.x.p(), h, ple, pp)?;
            g.r_gelu_mul(e.pg2.p(), e.pg.p(), e.ple_in.em(i * ple), ple)?;
            g.r_gemv(e.o.p(), &cg.proj, e.pg2.p(), ple, h, pp)?;
            g.r_somar_norma(e.x.p(), e.o.p(), ptr_de(&cg.n_pos_ple), h, eps, cam.escalar)?;
            let d_ple = marco(&mut t)?;

            if let Some(o) = obs.as_deref_mut() {
                let mut xh = vec![0.0f32; h];
                g.baixar(&mut xh, e.x.p())?;
                o.camada(i + 1, &xh, d_op + d_mlp + d_ple, &[("operador", d_op), ("mlp", d_mlp), ("ple", d_ple)]);
                t = Instant::now();
            }
        }
        Ok(())
    }
}
