//! Peças comuns a todas as arquiteturas: camada linear (f32 ou inteiro quantizado), embedding
//! quantizado, estado de geração, atenção causal e o contrato `ModeloLLM`.

use crate::formatos::{self, Cache};
use crate::ops;
use crate::pesos::{Cru, Pesos};
use anyhow::{Result, bail};
use rayon::prelude::*;
use safetensors::Dtype;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// bf16 → f32: os 16 bits do bf16 são os 16 de cima do f32 — conversão EXATA, sem arredondamento.
#[inline]
pub fn bf16_para_f32(b: u16) -> f32 {
    f32::from_bits((b as u32) << 16)
}

/// Em que formato os pesos densos (bf16/f32 do arquivo) ficam na memória depois de carregados.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Precisao {
    /// como vieram do arquivo (bf16 fica bf16; f32 fica f32)
    Original,
    /// Q8: blocos de 32 int8 com uma escala f16 por bloco — metade dos bytes do bf16; o decode, que é
    /// limitado pela leitura dos pesos, fica quase 2× mais rápido. Perda medida em `examples/qualidade_q8.rs`.
    #[default]
    Q8,
    /// Q6 (experimental): blocos de 32 inteiros de 6 bits (24 bytes) com uma escala f16 — 26 bytes por bloco,
    /// contra 34 do Q8 e 64 do bf16. Pode ser desligado: ver `formatos::Q6_LIGADO`.
    Q6,
}

/// Em que formato o cache KV (as chaves e os valores da atenção) fica na memória. É independente de
/// [`Precisao`]. Estados recorrentes e de convolução não são cache KV: ficam sempre em f32.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FormatoCache {
    /// 4 bytes por valor, sem perda
    #[default]
    F32,
    /// 2 bytes por valor: o f32 arredondado para bf16
    Bf16,
    /// blocos de 32 int8 com uma escala f16 (34 bytes por bloco)
    Q8,
    /// blocos de 32 inteiros de 6 bits com uma escala f16 (26 bytes por bloco); experimental
    Q6,
}

thread_local! {
    static PRECISAO: std::cell::Cell<Precisao> = const { std::cell::Cell::new(Precisao::Original) };
}

/// Roda `f` (a carga de um modelo) com os pesos densos convertidos para `p`.
pub fn com_precisao<R>(p: Precisao, f: impl FnOnce() -> R) -> R {
    let antes = PRECISAO.with(|c| c.replace(p));
    let r = f();
    PRECISAO.with(|c| c.set(antes));
    r
}

thread_local! {
    static CACHE: std::cell::Cell<FormatoCache> = const { std::cell::Cell::new(FormatoCache::F32) };
}

/// Roda `f` (a carga de um modelo) com o cache KV das conversas dele no formato `c`.
pub fn com_cache<R>(c: FormatoCache, f: impl FnOnce() -> R) -> R {
    let antes = CACHE.with(|x| x.replace(c));
    let r = f();
    CACHE.with(|x| x.set(antes));
    r
}

/// O formato do cache pedido para a carga em andamento (cada arquitetura o guarda).
pub(crate) fn cache_da_carga() -> FormatoCache {
    CACHE.with(|c| c.get())
}

pub(crate) fn precisao_da_carga() -> Precisao {
    PRECISAO.with(|c| c.get())
}

thread_local! {
    static TABELA_NO_DISCO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Roda `f` (a carga de um modelo) com a tabela por camada lida do disco a cada token, em vez de copiada para a RAM.
pub fn com_tabela_no_disco<R>(sim: bool, f: impl FnOnce() -> R) -> R {
    let antes = TABELA_NO_DISCO.with(|c| c.replace(sim));
    let r = f();
    TABELA_NO_DISCO.with(|c| c.set(antes));
    r
}

/// f32 → bits de f16.
fn f16_bits(v: f32) -> u16 {
    half::f16::from_f32(v).to_bits()
}

pub fn f16_para_f32(b: u16) -> f32 {
    half::f16::from_bits(b).to_f32()
}

/// Quantiza `linhas × colunas` valores (lidos por `valor(linha, coluna)`) em Q8: por linha, blocos de 32
/// int8 com escala max|w|/127 em f16. `colunas` múltiplo de 32.
pub fn quantizar_q8(linhas: usize, colunas: usize, valor: impl Fn(usize, usize) -> f32 + Sync) -> (Vec<i8>, Vec<u16>) {
    let blocos = colunas / 32;
    let mut dados = vec![0i8; linhas * colunas];
    let mut escalas = vec![0u16; linhas * blocos];
    dados.par_chunks_mut(colunas).zip(escalas.par_chunks_mut(blocos)).enumerate().for_each(|(r, (dl, el))| {
        for b in 0..blocos {
            let max = (0..32).map(|k| valor(r, b * 32 + k).abs()).fold(0.0f32, f32::max);
            let bits = f16_bits(max / 127.0);
            el[b] = bits;
            let esc = f16_para_f32(bits);
            let inv = if esc > 0.0 { 1.0 / esc } else { 0.0 };
            for k in 0..32 {
                dl[b * 32 + k] = (valor(r, b * 32 + k) * inv).round().clamp(-127.0, 127.0) as i8;
            }
        }
    });
    (dados, escalas)
}

/// Q8 de um tensor bf16 `[linhas, colunas]` lido direto do mmap: o pico de RAM é só o resultado (≈ metade do
/// arquivo), sem a cópia bf16 inteira antes. `None` quando o tensor não está em bf16 cru (MLX quantizado).
/// (forma, int8, escalas f16) de um tensor quantizado em Q8.
type Q8Lido = (Vec<usize>, Vec<i8>, Vec<u16>);

fn q8_do_mapeado(p: &Pesos, nome: &str) -> Result<Option<Q8Lido>> {
    p.com_bf16_mapeado(nome, |forma, b| {
        let colunas = forma[1];
        let valor = |r: usize, c: usize| {
            let i = (r * colunas + c) * 2;
            bf16_para_f32(u16::from_le_bytes([b[i], b[i + 1]]))
        };
        let (dados, escalas) = quantizar_q8(forma[0], colunas, valor);
        Ok((forma.to_vec(), dados, escalas))
    })
}

/// (blocos, escalas f16) de um tensor quantizado em Q6.
type Q6Lido = (Arc<Vec<u8>>, Arc<Vec<u16>>);

/// A matriz `nome` em Q6 (`[linhas, colunas]`, `colunas` múltiplo de 32), lida direto do mmap quando está em bf16 cru.
fn ler_q6(p: &Pesos, nome: &str) -> Result<Q6Lido> {
    let bf16 = p.dtype(nome)? == Dtype::BF16;
    let mapeado = if bf16 {
        p.com_bf16_mapeado(nome, |forma, b| {
            let colunas = forma[1];
            Ok(formatos::quantizar_q6(forma[0], colunas, |r, c| {
                let i = (r * colunas + c) * 2;
                bf16_para_f32(u16::from_le_bytes([b[i], b[i + 1]]))
            }))
        })?
    } else {
        None
    };
    let (dados, escalas) = match mapeado {
        Some(q) => q,
        None if bf16 => {
            let (forma, w) = p.bf16(nome)?;
            formatos::quantizar_q6(forma[0], forma[1], |r, c| bf16_para_f32(w[r * forma[1] + c]))
        }
        None => {
            let t = p.tensor(nome)?;
            formatos::quantizar_q6(t.forma[0], t.forma[1], |r, c| t.dados[r * t.forma[1] + c])
        }
    };
    Ok((Arc::new(dados), Arc::new(escalas)))
}

/// Cronômetro curto para as partes de uma camada.
pub fn cronometrar<R>(f: impl FnOnce() -> R) -> (R, Duration) {
    let t = Instant::now();
    let r = f();
    (r, t.elapsed())
}

// ─── camada linear ────────────────────────────────────────────────────────────────────────────────

/// Como os pesos de uma linear estão guardados.
pub enum Formato {
    /// `[saida, entrada]` em f32 (checkpoint em f32).
    F32(Vec<f32>),
    /// `[saida, entrada]` em bf16, como veio do arquivo (os bits, em u16): metade da memória. A conta é
    /// em f32 — cada linha é convertida na hora, exatamente. `Arc` porque a cabeça de saída amarrada
    /// compartilha a matriz com o embedding, sem cópia.
    Bf16(Arc<Vec<u16>>),
    /// Inteiros com sinal de 2, 4 ou 8 bits, empacotados por linha, e uma escala por linha de saída
    /// (formato do Gemma "QAT": `transformers/integrations/gemma_quant.py`).
    Int { bits: u8, dados: Vec<u8>, escala: Vec<f32> },
    /// Q8: `[saida, entrada]` em int8, uma escala f16 (os bits) por bloco de 32 da linha (`[saida, entrada/32]`).
    /// `Arc` porque a cabeça amarrada compartilha com o embedding.
    Q8 { dados: Arc<Vec<i8>>, escalas: Arc<Vec<u16>> },
    /// Q6: 24 bytes por bloco de 32 da linha (o layout está em `formatos`), uma escala f16 por bloco.
    Q6 { dados: Arc<Vec<u8>>, escalas: Arc<Vec<u16>> },
}

/// `nn.Linear` sem bias. Com `srq_*` ≠ 0, arredonda entrada e saída numa grade int8 de passo fixo
/// (Static Range Quantization, como o `QuantizedLinear.forward` oficial).
pub struct Linear {
    pub entrada: usize,
    pub saida: usize,
    pub formato: Formato,
    pub srq_entrada: f32,
    pub srq_saida: f32,
}

impl Linear {
    /// Linear densa: bf16 fica bf16 (metade da memória); f32/f16 viram f32.
    pub fn f32(p: &Pesos, nome: &str) -> Result<Self> {
        let forma = p.forma(nome)?;
        if forma.len() != 2 {
            bail!("{nome}: linear com forma {forma:?}");
        }
        let (saida, entrada) = (forma[0], forma[1]);
        if precisao_da_carga() == Precisao::Q6 && entrada % 32 == 0 {
            let (dados, escalas) = ler_q6(p, nome)?;
            return Ok(Self { saida, entrada, formato: Formato::Q6 { dados, escalas }, srq_entrada: 0.0, srq_saida: 0.0 });
        }
        let q8 = precisao_da_carga() == Precisao::Q8 && entrada % 32 == 0;
        let mapeado = if q8 && p.dtype(nome)? == Dtype::BF16 { q8_do_mapeado(p, nome)? } else { None };
        let formato = if let Some((_, dados, escalas)) = mapeado {
            Formato::Q8 { dados: Arc::new(dados), escalas: Arc::new(escalas) }
        } else if p.dtype(nome)? == Dtype::BF16 {
            let w = p.bf16(nome)?.1;
            if q8 {
                let (dados, escalas) = quantizar_q8(saida, entrada, |r, c| bf16_para_f32(w[r * entrada + c]));
                Formato::Q8 { dados: Arc::new(dados), escalas: Arc::new(escalas) }
            } else {
                Formato::Bf16(Arc::new(w))
            }
        } else {
            let w = p.tensor(nome)?.dados;
            if q8 {
                let (dados, escalas) = quantizar_q8(saida, entrada, |r, c| w[r * entrada + c]);
                Formato::Q8 { dados: Arc::new(dados), escalas: Arc::new(escalas) }
            } else {
                Formato::F32(w)
            }
        };
        Ok(Self { saida, entrada, formato, srq_entrada: 0.0, srq_saida: 0.0 })
    }

    /// Bytes ocupados pelos pesos na RAM.
    pub fn bytes(&self) -> usize {
        match &self.formato {
            Formato::F32(w) => w.len() * 4,
            Formato::Bf16(w) => w.len() * 2,
            Formato::Int { dados, escala, .. } => dados.len() + escala.len() * 4,
            Formato::Q8 { dados, escalas } => dados.len() + escalas.len() * 2,
            Formato::Q6 { dados, escalas } => dados.len() + escalas.len() * 2,
        }
    }

    /// Lê `<prefixo>.weight`; se houver `<prefixo>.weight_scale`, é a linear quantizada do Gemma.
    /// `entrada` é necessária porque, empacotado, o peso não diz a largura real.
    pub fn carregar(p: &Pesos, prefixo: &str, entrada: usize) -> Result<Self> {
        let nome_escala = format!("{prefixo}.weight_scale");
        if !p.existe(&nome_escala) {
            return Self::f32(p, &format!("{prefixo}.weight"));
        }
        let cru = p.cru(&format!("{prefixo}.weight"))?;
        let saida = cru.forma[0];
        let bits = bits_do_empacotamento(&cru, entrada)?;
        let escala = p.vetor(&nome_escala)?;
        // MOTOR_SEM_SRQ=1 desliga o SRQ (só para validar contra a referência `--sem-srq`)
        let ligado = std::env::var_os("MOTOR_SEM_SRQ").is_none();
        let srq = |n: &str| {
            if ligado && p.existe(&format!("{prefixo}.{n}")) { p.escalar(&format!("{prefixo}.{n}")) } else { Ok(0.0) }
        };
        Ok(Self {
            entrada,
            saida,
            formato: Formato::Int { bits, dados: cru.bytes, escala },
            srq_entrada: srq("input_activation_scale")?,
            srq_saida: srq("output_activation_scale")?,
        })
    }

    /// Bytes por linha de saída no formato guardado.
    fn bytes_linha(&self, bits: u8) -> usize {
        (self.entrada * bits as usize).div_ceil(8)
    }

    /// Linha `o` dos pesos em f32 (desquantizada, se for o caso).
    pub fn linha(&self, o: usize, buf: &mut [f32]) {
        match &self.formato {
            Formato::F32(w) => buf.copy_from_slice(&w[o * self.entrada..(o + 1) * self.entrada]),
            Formato::Bf16(w) => {
                for (b, &v) in buf.iter_mut().zip(&w[o * self.entrada..(o + 1) * self.entrada]) {
                    *b = bf16_para_f32(v);
                }
            }
            Formato::Int { bits, dados, escala } => {
                let n = self.bytes_linha(*bits);
                desempacotar(*bits, &dados[o * n..(o + 1) * n], escala[o], buf);
            }
            Formato::Q8 { dados, escalas } => {
                let e = self.entrada;
                let (d, es) = (&dados[o * e..(o + 1) * e], &escalas[o * e / 32..(o + 1) * e / 32]);
                for (b, v) in buf.iter_mut().enumerate() {
                    *v = f32::from(d[b]) * f16_para_f32(es[b / 32]);
                }
            }
            Formato::Q6 { dados, escalas } => {
                let b = self.entrada / 32;
                formatos::linha_q6(&dados[o * b * formatos::BYTES_Q6..(o + 1) * b * formatos::BYTES_Q6], &escalas[o * b..(o + 1) * b], buf);
            }
        }
    }
}

fn bits_do_empacotamento(cru: &Cru, largura: usize) -> Result<u8> {
    let colunas = cru.forma[1];
    match (cru.dtype, colunas) {
        (Dtype::I8, c) if c == largura => Ok(8),
        (Dtype::U8, c) if c == largura.div_ceil(2) => Ok(4),
        (Dtype::U8, c) if c == largura.div_ceil(4) => Ok(2),
        (d, c) => bail!("empacotamento desconhecido: {d:?} com {c} colunas para largura {largura}"),
    }
}

/// Inteiros empacotados → f32 · escala. Igual a `_unpack_int4/_unpack_int2` oficiais:
/// int4: nibble baixo = 1º valor, alto = 2º, guardados em [0,15] → [-8,7];
/// int2: bits [1:0],[3:2],[5:4],[7:6] em [0,3] → [-2,1]; int8: com sinal direto.
pub fn desempacotar(bits: u8, bytes: &[u8], escala: f32, saida: &mut [f32]) {
    let n = saida.len();
    match bits {
        8 => {
            for (s, &b) in saida.iter_mut().zip(bytes) {
                *s = (b as i8) as f32 * escala;
            }
        }
        4 => {
            for (j, &b) in bytes.iter().enumerate() {
                let i = 2 * j;
                if i < n {
                    saida[i] = ((b & 0x0F) as i32 - 8) as f32 * escala;
                }
                if i + 1 < n {
                    saida[i + 1] = ((b >> 4) as i32 - 8) as f32 * escala;
                }
            }
        }
        2 => {
            for (j, &b) in bytes.iter().enumerate() {
                for k in 0..4 {
                    let i = 4 * j + k;
                    if i < n {
                        saida[i] = (((b >> (2 * k)) & 0x03) as i32 - 2) as f32 * escala;
                    }
                }
            }
        }
        _ => unreachable!("bits {bits}"),
    }
}

/// SRQ: arredonda para a grade int8 de passo `escala` (0 = camada não calibrada ⇒ não mexe).
pub fn srq(v: &mut [f32], escala: f32) {
    if escala == 0.0 {
        return;
    }
    for x in v.iter_mut() {
        *x = (*x / escala).round_ties_even().clamp(-128.0, 127.0) * escala;
    }
}

/// Quem faz as contas pesadas. A CPU é a referência; a GPU (cutile) entra pelo mesmo contrato.
pub trait Calculo: Sync {
    /// A GPU, quando o forward pode rodar INTEIRO nela (ativação residente, uma sincronização por
    /// token). Só a `Gpu` responde; quem embrulha só para medir (Medidor) repassa. Quem precisa ver cada
    /// linear (simulação de precisão, perfil) responde `None` e o modelo usa o caminho linear a linear.
    fn gpu(&self) -> Option<&crate::gpu::Gpu> {
        None
    }

    /// O forward residente avisa o que fez nas lineares (FLOPs, chamadas), já que elas não passam por
    /// `linear`/`lineares`. O tempo não se separa: está tudo na mesma fila da placa.
    fn anotar(&self, _flops: u64, _chamadas: u64) {}

    /// y = x · Wᵀ para `t` linhas.
    fn linear(&self, x: &[f32], t: usize, l: &Linear) -> Vec<f32>;

    /// y = x · Wᵀ com W cru `[saida, entrada]` em f32 — a cabeça amarrada ao embedding usa isto.
    /// O endereço de `w` identifica a matriz (a GPU a mantém residente na placa).
    fn matriz(&self, x: &[f32], t: usize, w: &[f32], entrada: usize, saida: usize) -> Vec<f32> {
        ops::linear(x, t, w, entrada, saida)
    }

    /// Várias lineares sobre a MESMA entrada (q/k/v, gate/up…). A CPU faz uma a uma; a GPU funde os
    /// pesos e faz uma multiplicação só (o custo fixo de cada ida à placa domina o decode).
    fn lineares(&self, x: &[f32], t: usize, ls: &[&Linear]) -> Vec<Vec<f32>> {
        ls.iter().map(|l| self.linear(x, t, l)).collect()
    }
}

pub struct Cpu;

/// `[linhas][colunas]` → `[colunas][linhas]`.
fn transpor(m: &[f32], linhas: usize, colunas: usize) -> Vec<f32> {
    if colunas == 1 {
        return m.to_vec();
    }
    let mut r = vec![0.0f32; m.len()];
    for (i, linha) in m.chunks(colunas).enumerate() {
        for (j, v) in linha.iter().enumerate() {
            r[j * linhas + i] = *v;
        }
    }
    r
}

impl Calculo for Cpu {
    fn linear(&self, x: &[f32], t: usize, l: &Linear) -> Vec<f32> {
        let mut xs = x.to_vec();
        srq(&mut xs, l.srq_entrada);
        let mut y = match &l.formato {
            Formato::F32(w) => ops::linear(&xs, t, w, l.entrada, l.saida),
            Formato::Bf16(w) if t == 1 => {
                // decode: cada linha de saída é um produto escalar direto do bf16, sem buffer
                let mut y = vec![0.0f32; l.saida];
                let e = l.entrada;
                y.par_iter_mut().enumerate().for_each(|(o, v)| *v = ops::dot_bf16(&w[o * e..(o + 1) * e], &xs));
                y
            }
            Formato::Bf16(w) => {
                // prefill: a linha fica no cache enquanto passa pelos `t` tokens
                let e = l.entrada;
                let mut yt = vec![0.0f32; l.saida * t];
                yt.par_chunks_mut(t).enumerate().for_each(|(o, col)| {
                    let wr = &w[o * e..(o + 1) * e];
                    for (ti, v) in col.iter_mut().enumerate() {
                        *v = ops::dot_bf16(wr, &xs[ti * e..(ti + 1) * e]);
                    }
                });
                transpor(&yt, l.saida, t)
            }
            Formato::Q8 { dados, escalas } => {
                let e = l.entrada;
                let mut yt = vec![0.0f32; l.saida * t];
                yt.par_chunks_mut(t).enumerate().for_each(|(o, col)| {
                    let (d, es) = (&dados[o * e..(o + 1) * e], &escalas[o * e / 32..(o + 1) * e / 32]);
                    for (ti, v) in col.iter_mut().enumerate() {
                        *v = ops::dot_q8(d, es, &xs[ti * e..(ti + 1) * e]);
                    }
                });
                transpor(&yt, l.saida, t)
            }
            Formato::Q6 { dados, escalas } => {
                let (e, b) = (l.entrada, l.entrada / 32);
                let mut yt = vec![0.0f32; l.saida * t];
                yt.par_chunks_mut(t).enumerate().for_each(|(o, col)| {
                    let (d, es) = (&dados[o * b * formatos::BYTES_Q6..(o + 1) * b * formatos::BYTES_Q6], &escalas[o * b..(o + 1) * b]);
                    for (ti, v) in col.iter_mut().enumerate() {
                        *v = ops::dot_q6(d, es, &xs[ti * e..(ti + 1) * e]);
                    }
                });
                transpor(&yt, l.saida, t)
            }
            Formato::Int { .. } => {
                // desquantiza linha a linha (cada thread com seu buffer) e faz o produto escalar
                let mut yt = vec![0.0f32; l.saida * t];
                yt.par_chunks_mut(t).enumerate().for_each_init(
                    || vec![0.0f32; l.entrada],
                    |buf, (o, col)| {
                        l.linha(o, buf);
                        for (ti, v) in col.iter_mut().enumerate() {
                            *v = ops::dot(buf, &xs[ti * l.entrada..(ti + 1) * l.entrada]);
                        }
                    },
                );
                transpor(&yt, l.saida, t)
            }
        };
        srq(&mut y, l.srq_saida);
        y
    }
}

// ─── embedding ────────────────────────────────────────────────────────────────────────────────────

/// Tabela de embedding: f32, ou inteiros empacotados com escala por blocos da linha
/// (`QuantizedEmbedding` oficial: escala `[linhas, blocos]`, cada bloco cobre `dim / blocos` colunas).
pub enum Embedding {
    F32 { dim: usize, dados: Vec<f32> },
    /// bf16 como veio do arquivo — `Arc` para a cabeça de saída amarrada usar a mesma matriz
    Bf16 { dim: usize, dados: Arc<Vec<u16>> },
    Int { dim: usize, bits: u8, dados: Vec<u8>, escala: Vec<f32>, blocos: usize },
    /// Q8 (blocos de 32 da linha, escala f16) — mesmo layout da `Linear` Q8, para a cabeça amarrada compartilhar
    Q8 { dim: usize, dados: Arc<Vec<i8>>, escalas: Arc<Vec<u16>> },
    /// Q6 — mesmo layout da `Linear` Q6
    Q6 { dim: usize, dados: Arc<Vec<u8>>, escalas: Arc<Vec<u16>> },
    /// bf16 no arquivo mapeado, a partir de `inicio`: o Windows traz do disco as páginas das linhas usadas e as solta
    /// quando outro programa precisa da memória
    NoDisco { dim: usize, linhas: usize, arquivo: Arc<memmap2::Mmap>, inicio: usize },
}

impl Embedding {
    /// A tabela por camada: no disco, se a carga pediu ([`com_tabela_no_disco`]) e o arquivo permite; senão, na RAM.
    pub fn por_camada(p: &Pesos, prefixo: &str, dim: usize) -> Result<Self> {
        let nome = format!("{prefixo}.weight");
        if TABELA_NO_DISCO.with(|c| c.get())
            && p.existe(&nome)
            && let Some((arquivo, inicio)) = p.bf16_no_disco(&nome)?
        {
            // as camadas já foram lidas (esta tabela é das últimas): o que passou por aqui não precisa ficar na RAM
            crate::pesos::soltar_paginas(&arquivo);
            return Ok(Self::NoDisco { dim, linhas: p.forma(&nome)?[0], arquivo, inicio });
        }
        Self::carregar(p, prefixo, dim)
    }

    /// Embedding denso: bf16 fica bf16; f32/f16 viram f32.
    pub fn f32(p: &Pesos, nome: &str) -> Result<Self> {
        let forma = p.forma(nome)?;
        if precisao_da_carga() == Precisao::Q6 && forma.len() == 2 && forma[1] % 32 == 0 {
            let (dados, escalas) = ler_q6(p, nome)?;
            return Ok(Self::Q6 { dim: forma[1], dados, escalas });
        }
        let q8 = precisao_da_carga() == Precisao::Q8 && forma.len() == 2 && forma[1] % 32 == 0;
        if q8
            && p.dtype(nome)? == Dtype::BF16
            && let Some((forma, dados, escalas)) = q8_do_mapeado(p, nome)?
        {
            return Ok(Self::Q8 { dim: forma[1], dados: Arc::new(dados), escalas: Arc::new(escalas) });
        }
        if p.dtype(nome)? == Dtype::BF16 {
            let (forma, dados) = p.bf16(nome)?;
            if q8 {
                let dim = forma[1];
                let (d, e) = quantizar_q8(forma[0], dim, |r, c| bf16_para_f32(dados[r * dim + c]));
                return Ok(Self::Q8 { dim, dados: Arc::new(d), escalas: Arc::new(e) });
            }
            return Ok(Self::Bf16 { dim: forma[1], dados: Arc::new(dados) });
        }
        let t = p.tensor(nome)?;
        if q8 {
            let dim = t.forma[1];
            let (d, e) = quantizar_q8(t.forma[0], dim, |r, c| t.dados[r * dim + c]);
            return Ok(Self::Q8 { dim, dados: Arc::new(d), escalas: Arc::new(e) });
        }
        Ok(Self::F32 { dim: t.forma[1], dados: t.dados })
    }

    /// A cabeça de saída AMARRADA a este embedding (logits = h · Eᵀ). Em bf16 compartilha a matriz
    /// (sem cópia de 0,5–1 GB); em f32, copia.
    pub fn cabeca(&self) -> Result<Linear> {
        let (entrada, formato, linhas) = match self {
            Self::Bf16 { dim, dados } => (*dim, Formato::Bf16(dados.clone()), dados.len() / dim),
            Self::F32 { dim, dados } => (*dim, Formato::F32(dados.clone()), dados.len() / dim),
            Self::Q8 { dim, dados, escalas } => (*dim, Formato::Q8 { dados: dados.clone(), escalas: escalas.clone() }, dados.len() / dim),
            Self::Q6 { dim, dados, escalas } => (*dim, Formato::Q6 { dados: dados.clone(), escalas: escalas.clone() }, escalas.len() * 32 / dim),
            Self::NoDisco { .. } => bail!("cabeça amarrada a uma tabela no disco não implementada"),
            Self::Int { .. } => bail!("cabeça amarrada a embedding quantizado não implementada"),
        };
        Ok(Linear { entrada, saida: linhas, formato, srq_entrada: 0.0, srq_saida: 0.0 })
    }

    /// Bytes da cabeça além deste embedding: zero quando ela usa a mesma matriz.
    pub fn bytes_da_cabeca(&self, cabeca: &Linear) -> usize {
        let mesma = match (self, &cabeca.formato) {
            (Self::Bf16 { dados: a, .. }, Formato::Bf16(b)) => Arc::ptr_eq(a, b),
            (Self::Q8 { dados: a, .. }, Formato::Q8 { dados: b, .. }) => Arc::ptr_eq(a, b),
            (Self::Q6 { dados: a, .. }, Formato::Q6 { dados: b, .. }) => Arc::ptr_eq(a, b),
            _ => false,
        };
        if mesma { 0 } else { cabeca.bytes() }
    }

    /// Bytes ocupados na RAM.
    pub fn bytes(&self) -> usize {
        match self {
            Self::F32 { dados, .. } => dados.len() * 4,
            Self::Bf16 { dados, .. } => dados.len() * 2,
            Self::Int { dados, escala, .. } => dados.len() + escala.len() * 4,
            Self::Q8 { dados, escalas, .. } => dados.len() + escalas.len() * 2,
            Self::Q6 { dados, escalas, .. } => dados.len() + escalas.len() * 2,
            Self::NoDisco { .. } => 0,
        }
    }

    /// `<prefixo>.embedding_quantized` + `<prefixo>.embedding_scale` (Gemma QAT), senão `<prefixo>.weight`.
    pub fn carregar(p: &Pesos, prefixo: &str, dim: usize) -> Result<Self> {
        let q = format!("{prefixo}.embedding_quantized");
        if !p.existe(&q) {
            return Self::f32(p, &format!("{prefixo}.weight"));
        }
        let cru = p.cru(&q)?;
        let bits = bits_do_empacotamento(&cru, dim)?;
        let esc = p.tensor(&format!("{prefixo}.embedding_scale"))?;
        Ok(Self::Int { dim, bits, dados: cru.bytes, blocos: esc.forma[1], escala: esc.dados })
    }

    pub fn dim(&self) -> usize {
        match self {
            Self::F32 { dim, .. } | Self::Bf16 { dim, .. } | Self::Int { dim, .. } | Self::Q8 { dim, .. } | Self::Q6 { dim, .. } | Self::NoDisco { dim, .. } => *dim,
        }
    }

    pub fn linha(&self, id: usize) -> Vec<f32> {
        match self {
            Self::F32 { dim, dados } => dados[id * dim..(id + 1) * dim].to_vec(),
            Self::Bf16 { dim, dados } => dados[id * dim..(id + 1) * dim].iter().map(|&b| bf16_para_f32(b)).collect(),
            Self::Q8 { dim, dados, escalas } => {
                let (d, e) = (&dados[id * dim..(id + 1) * dim], &escalas[id * dim / 32..(id + 1) * dim / 32]);
                d.iter().enumerate().map(|(i, &v)| f32::from(v) * f16_para_f32(e[i / 32])).collect()
            }
            Self::Q6 { dim, dados, escalas } => {
                let (b, mut out) = (dim / 32, vec![0.0f32; *dim]);
                formatos::linha_q6(&dados[id * b * formatos::BYTES_Q6..(id + 1) * b * formatos::BYTES_Q6], &escalas[id * b..(id + 1) * b], &mut out);
                out
            }
            Self::NoDisco { dim, linhas, arquivo, inicio } => {
                assert!(id < *linhas, "token {id} fora da tabela");
                let linha = &arquivo[inicio + id * dim * 2..inicio + (id + 1) * dim * 2];
                linha.as_chunks::<2>().0.iter().map(|b| bf16_para_f32(u16::from_le_bytes(*b))).collect()
            }
            Self::Int { dim, bits, dados, escala, blocos } => {
                let bytes_linha = (dim * *bits as usize).div_ceil(8);
                let bloco = dim / blocos;
                let bytes_bloco = bloco * *bits as usize / 8;
                let mut out = vec![0.0f32; *dim];
                let linha = &dados[id * bytes_linha..(id + 1) * bytes_linha];
                for b in 0..*blocos {
                    desempacotar(
                        *bits,
                        &linha[b * bytes_bloco..(b + 1) * bytes_bloco],
                        escala[id * blocos + b],
                        &mut out[b * bloco..(b + 1) * bloco],
                    );
                }
                out
            }
        }
    }
}

// ─── estado de geração ────────────────────────────────────────────────────────────────────────────

/// Memória de cada camada entre um token e o próximo.
#[derive(Clone)]
pub enum EstadoCamada {
    /// convolução curta: as últimas `largura-1` entradas
    Conv { historico: Vec<f32> },
    /// atenção: KV cache `[posição][cabeças_kv · dim]`, no formato escolhido para o modelo
    Kv { k: Cache, v: Cache },
    /// atenção linear (Gated DeltaNet): histórico da convolução + estado recorrente por cabeça
    Delta { historico: Vec<f32>, s: Vec<f32> },
    /// camada que lê o KV de outra (Gemma 4: KV compartilhado)
    Compartilhado,
}

pub struct Estado {
    pub posicao: usize,
    pub camadas: Vec<EstadoCamada>,
    /// memória de geração que mora na placa (KV cache do forward residente); `None` na CPU
    pub gpu: Option<Box<dyn EstadoExterno>>,
}

/// Estado guardado fora da RAM (na placa). `bytes` entra na conta da memória de geração.
pub trait EstadoExterno: Send {
    fn bytes(&self) -> usize;
    fn como_any(&mut self) -> &mut dyn std::any::Any;
    /// Volta a memória para as primeiras `n` posições (reaproveitar o prefixo de uma conversa). `false` =
    /// este estado não sabe voltar.
    fn truncar(&mut self, _n: usize) -> bool {
        false
    }
}

// ─── atenção causal ───────────────────────────────────────────────────────────────────────────────

/// Atenção causal com GQA, janela opcional e softcap opcional.
/// `q`: `[t, nq·d]` dos tokens novos (posições `pos0..pos0+t`); `kc`/`vc`: o cache inteiro
/// `[pos][nkv·d]`, já incluindo os novos. Janela `w`: só `kv > q − w` (como o transformers).
#[allow(clippy::too_many_arguments)]
pub fn atencao(
    q: &[f32],
    t: usize,
    pos0: usize,
    (nq, nkv, d): (usize, usize, usize),
    kc: &[f32],
    vc: &[f32],
    janela: Option<usize>,
    escala: f32,
) -> Vec<f32> {
    atencao_com(
        q,
        t,
        pos0,
        (nq, nkv, d),
        |ini, qv| ops::dot(qv, &kc[ini..ini + d]),
        |ini, a, out| {
            for (o, vv) in out.iter_mut().zip(&vc[ini..ini + d]) {
                *o += a * vv;
            }
        },
        janela,
        escala,
    )
}

/// A mesma [`atencao`] sobre o cache no formato em que ele estiver. Em f32 é a mesma conta, bit a bit.
#[allow(clippy::too_many_arguments)]
pub fn atencao_cache(
    q: &[f32],
    t: usize,
    pos0: usize,
    (nq, nkv, d): (usize, usize, usize),
    kc: &Cache,
    vc: &Cache,
    janela: Option<usize>,
    escala: f32,
) -> Vec<f32> {
    if let (Cache::F32(k), Cache::F32(v)) = (kc, vc) {
        return atencao(q, t, pos0, (nq, nkv, d), k, v, janela, escala);
    }
    atencao_com(q, t, pos0, (nq, nkv, d), |ini, qv| kc.dot(ini, qv), |ini, a, out| vc.somar(ini, a, out), janela, escala)
}

/// O corpo da atenção: `dot(ini, q)` = q · chave que começa em `ini`; `somar(ini, a, saida)` = saida += a · valor.
#[allow(clippy::too_many_arguments)]
#[inline]
fn atencao_com(
    q: &[f32],
    t: usize,
    pos0: usize,
    (nq, nkv, d): (usize, usize, usize),
    dot: impl Fn(usize, &[f32]) -> f32 + Sync,
    somar: impl Fn(usize, f32, &mut [f32]) + Sync,
    janela: Option<usize>,
    escala: f32,
) -> Vec<f32> {
    let grupo = nq / nkv;
    let mut saida = vec![0.0f32; t * nq * d];
    saida.par_chunks_mut(d).enumerate().for_each(|(idx, out)| {
        let (ti, cab) = (idx / nq, idx % nq);
        let p = pos0 + ti;
        let inicio = janela.map(|w| (p + 1).saturating_sub(w)).unwrap_or(0);
        let kv = cab / grupo; // GQA: cada cabeça de K/V serve `grupo` cabeças de Q
        let qv = &q[(ti * nq + cab) * d..(ti * nq + cab + 1) * d];
        let mut pesos: Vec<f32> =
            (inicio..=p).map(|j| dot((j * nkv + kv) * d, qv) * escala).collect();
        let max = pesos.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let mut soma = 0.0;
        for w in pesos.iter_mut() {
            *w = (*w - max).exp();
            soma += *w;
        }
        for (i, j) in (inicio..=p).enumerate() {
            let a = pesos[i] / soma;
            somar((j * nkv + kv) * d, a, out);
        }
    });
    saida
}

/// Frequências inversas do RoPE com "cauda zerada": as primeiras `fator·dim/2` seguem a progressão
/// da dimensão INTEIRA; as demais são 0 (aquelas dimensões não giram). É o RoPE parcial do LFM3 e o
/// "proportional" do Gemma 4. Com `fator = 1` é o RoPE padrão.
pub fn inv_freq_cauda_zerada(theta: f64, dim: usize, fator: f64) -> Vec<f32> {
    let angulos = ((fator * dim as f64) as usize) / 2;
    (0..dim / 2)
        .map(|i| if i < angulos { (1.0 / theta.powf((2 * i) as f64 / dim as f64)) as f32 } else { 0.0 })
        .collect()
}

// ─── observação (testes, painel) ──────────────────────────────────────────────────────────────────

/// Quem quer acompanhar o forward por dentro. `indice` 0 = embedding; `i` = saída da camada `i-1`.
/// `saida` é a linha do ÚLTIMO token; `partes` é o tempo de cada parte da camada.
pub trait Observador {
    fn camada(&mut self, indice: usize, saida: &[f32], duracao: Duration, partes: &[(&'static str, Duration)]);
}

/// O observador mais simples: guarda a saída de cada camada (é o que o teste de referência usa).
impl Observador for Vec<Vec<f32>> {
    fn camada(&mut self, _indice: usize, saida: &[f32], _d: Duration, _p: &[(&'static str, Duration)]) {
        self.push(saida.to_vec());
    }
}

impl Estado {
    /// O formato do cache KV deste estado (f32 se nenhuma camada tem cache).
    pub fn formato_cache(&self) -> FormatoCache {
        self.camadas.iter().find_map(|c| if let EstadoCamada::Kv { k, .. } = c { Some(k.formato()) } else { None }).unwrap_or_default()
    }

    /// Dá para voltar a uma posição anterior (`truncar`)? Só quando toda a memória é KV cache.
    pub fn truncavel(&self) -> bool {
        self.camadas.iter().all(|c| matches!(c, EstadoCamada::Kv { .. } | EstadoCamada::Compartilhado))
    }

    /// Cópia do estado (para guardar um instantâneo e recomeçar dele depois). `None` quando parte do estado
    /// mora na placa.
    pub fn clonar(&self) -> Option<Estado> {
        if self.gpu.is_some() {
            return None;
        }
        Some(Estado { posicao: self.posicao, camadas: self.camadas.clone(), gpu: None })
    }

    /// Volta o estado para as primeiras `n` posições, para reaproveitar o prefixo comum entre dois pedidos
    /// da mesma conversa. Só dá quando toda a memória é KV cache (atenção): convolução curta e regra delta
    /// guardam um resumo do passado, que não se desfaz. Devolve `false` sem mexer em nada nesse caso.
    pub fn truncar(&mut self, n: usize) -> bool {
        if n > self.posicao {
            return false;
        }
        if n == self.posicao {
            return true;
        }
        if !self.truncavel() {
            return false;
        }
        if let Some(g) = self.gpu.as_mut()
            && !g.truncar(n)
        {
            return false;
        }
        let antes = self.posicao;
        for c in &mut self.camadas {
            if let EstadoCamada::Kv { k, v } = c {
                // vazio quando o KV mora na placa
                k.truncar(antes, n);
                v.truncar(antes, n);
            }
        }
        self.posicao = n;
        true
    }

    /// Memória da geração: KV cache, históricos de convolução e estados recorrentes.
    pub fn bytes(&self) -> usize {
        self.camadas
            .iter()
            .map(|c| match c {
                EstadoCamada::Conv { historico } => historico.len() * 4,
                EstadoCamada::Kv { k, v } => k.bytes() + v.bytes(),
                EstadoCamada::Delta { historico, s } => (historico.len() + s.len()) * 4,
                EstadoCamada::Compartilhado => 0,
            })
            .sum::<usize>()
            + self.gpu.as_ref().map_or(0, |g| g.bytes())
    }
}

// ─── entrada mista e mídia ───────────────────────────────────────────────────────────────────────

/// Uma posição do prompt: um token, ou um vetor pronto no espaço do modelo (o soft token de uma imagem).
#[derive(Clone, Copy, Debug)]
pub enum Entrada<'a> {
    Token(u32),
    Vetor(&'a [f32]),
}

/// Os tokens que embrulham uma imagem no prompt: `boi + imagem × N + eoi`.
#[derive(Clone, Copy, Debug)]
pub struct TokensImagem {
    pub inicio: u32,
    pub imagem: u32,
    pub fim: u32,
    /// o lugar de cada soft token de um quadro de vídeo (mesma torre, outro token)
    pub video: u32,
}

/// A torre de visão de um modelo: imagem → vetores que entram no lugar dos tokens de imagem.
pub trait Visao: Send + Sync {
    fn tokens(&self) -> TokensImagem;
    /// Quantos soft tokens a imagem (largura × altura) vira com esse orçamento (70, 140, 280, 560, 1120).
    fn soft_tokens(&self, largura: usize, altura: usize, orcamento: usize) -> Result<usize>;
    /// RGB8 → `[soft, hidden]`.
    fn codificar(&self, calc: &dyn Calculo, rgb: &[u8], largura: usize, altura: usize, orcamento: usize) -> Result<Vec<f32>>;
    /// Patches já prontos → `[soft, hidden]` (o teste compara com os patches do processador oficial).
    fn codificar_patches(&self, calc: &dyn Calculo, pt: &crate::imagem::Patches) -> Result<Vec<f32>>;
}

// ─── o contrato de um modelo ──────────────────────────────────────────────────────────────────────

pub trait ModeloLLM: Send + Sync {
    /// ex.: "lfm3 · 24 camadas · hidden 2048"
    fn descricao(&self) -> String;
    fn hidden(&self) -> usize;
    /// tipo de cada camada, para relatório ("conv", "full_attention"…)
    fn tipos_camadas(&self) -> Vec<String>;
    /// O formato do cache KV pedido na carga ([`com_cache`]).
    fn formato_cache(&self) -> FormatoCache;
    /// Um estado vazio com o cache KV em `cache`. O formato tem de servir ao modelo (`formatos::conferir`).
    fn novo_estado_com(&self, cache: FormatoCache) -> Estado;
    fn novo_estado(&self) -> Estado {
        self.novo_estado_com(self.formato_cache())
    }
    /// Bytes dos pesos na RAM (lineares e embeddings, sem a torre de visão). A cabeça amarrada conta uma vez.
    fn bytes_pesos(&self) -> usize;
    /// Processa `tokens` a partir de `estado.posicao` e devolve os logits do ÚLTIMO token.
    /// `obs` é avisado do embedding e de cada camada (saída no último token + tempos).
    fn forward(&self, calc: &dyn Calculo, tokens: &[u32], estado: &mut Estado, obs: Option<&mut dyn Observador>) -> Vec<f32>;

    /// Como `forward`, mas uma posição pode ser um vetor pronto (mídia). Modelo sem mídia: só tokens.
    fn forward_entradas(&self, calc: &dyn Calculo, entradas: &[Entrada], estado: &mut Estado, obs: Option<&mut dyn Observador>) -> Vec<f32> {
        let tokens: Vec<u32> = entradas
            .iter()
            .map(|e| match e {
                Entrada::Token(t) => *t,
                Entrada::Vetor(_) => panic!("este modelo não aceita mídia"),
            })
            .collect();
        self.forward(calc, &tokens, estado, obs)
    }

    /// Como `forward`, e devolve também o RESUMO: a saída da última camada no último token (antes da norma
    /// final) — o vetor que a cabeça lê para escolher o próximo token. O padrão pede ao observador; quem tem um
    /// caminho mais barato (o Gemma inteiro na placa) sobrescreve.
    fn forward_resumo(&self, calc: &dyn Calculo, tokens: &[u32], estado: &mut Estado) -> (Vec<f32>, Vec<f32>) {
        resumo_por_observador(self, calc, tokens, estado)
    }

    /// A torre de visão (se o modelo enxerga e ela foi carregada).
    /// Decode guloso que não precisa dos logits na RAM (D7): o próximo token, com o argmax feito onde o modelo
    /// roda (a placa desce só o id). `None` = este modelo/estado não tem o caminho (use `forward` + argmax).
    fn proximo_guloso(&self, _calc: &dyn Calculo, _id: u32, _estado: &mut Estado) -> Option<u32> {
        None
    }

    fn visao(&self) -> Option<&dyn Visao> {
        None
    }
}

/// Guarda só a saída da última camada (cada camada sobrescreve a anterior; a última chamada é a da última).
struct UltimaCamada(Vec<f32>);

impl Observador for UltimaCamada {
    fn camada(&mut self, _indice: usize, saida: &[f32], _d: Duration, _p: &[(&'static str, Duration)]) {
        self.0.clear();
        self.0.extend_from_slice(saida);
    }
}

/// `forward` + o resumo pelo observador (o caminho de qualquer arquitetura).
pub fn resumo_por_observador<M: ModeloLLM + ?Sized>(m: &M, calc: &dyn Calculo, tokens: &[u32], estado: &mut Estado) -> (Vec<f32>, Vec<f32>) {
    let mut obs = UltimaCamada(Vec::new());
    let logits = m.forward(calc, tokens, estado, Some(&mut obs));
    (logits, obs.0)
}

/// Última linha de uma matriz `[t, h]`.
pub fn ultima(x: &[f32], h: usize) -> Vec<f32> {
    x[x.len() - h..].to_vec()
}

#[cfg(test)]
mod testes {
    use super::*;

    /// O SRQ precisa arredondar como o `apply_srq` oficial: `torch.round` (empate → par) e clamp em [-128, 127].
    #[test]
    fn srq_igual_ao_oficial() {
        let mut v = vec![0.25, 0.75, -0.25, 1.25, 10.0, -10.0, 0.1];
        srq(&mut v, 0.5); // v/0.5 = 0.5, 1.5, -0.5, 2.5, 20, -20, 0.2
        assert_eq!(v, vec![0.0, 1.0, -0.0, 1.0, 10.0, -10.0, 0.0]);
        let mut grande = vec![1000.0, -1000.0];
        srq(&mut grande, 1.0);
        assert_eq!(grande, vec![127.0, -128.0]);
        let mut intacto = vec![0.123];
        srq(&mut intacto, 0.0); // escala 0 = não calibrado
        assert_eq!(intacto, vec![0.123]);
    }

    /// A tabela por camada lida do disco dá as mesmas linhas que na RAM, e o trecho dela no arquivo é o certo.
    #[test]
    fn a_tabela_no_disco_da_as_mesmas_linhas() {
        let pasta = std::env::temp_dir().join(format!("motor-tabela-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let (dim, linhas) = (32, 5);
        let bytes: Vec<u8> = (0..dim * linhas).flat_map(|i| half::bf16::from_f32(i as f32 * 0.5 - 20.0).to_le_bytes()).collect();
        let nome = format!("model.{}", crate::pesos::TABELA_POR_CAMADA);
        let outro = [7u8; 24];
        let vista = |forma: Vec<usize>, d| safetensors::tensor::TensorView::new(safetensors::Dtype::BF16, forma, d).unwrap();
        let arquivo = safetensors::serialize([("a.weight", vista(vec![12], &outro[..])), (nome.as_str(), vista(vec![linhas, dim], &bytes[..]))], None).unwrap();
        std::fs::write(pasta.join("model.safetensors"), &arquivo).unwrap();

        let t = crate::pesos::tabela_por_camada(&pasta).unwrap();
        assert_eq!(&arquivo[t.inicio as usize..(t.inicio + t.bytes) as usize], &bytes[..]);
        let p = Pesos::abrir(&pasta).unwrap();
        let prefixo = nome.trim_end_matches(".weight");
        let disco = com_tabela_no_disco(true, || Embedding::por_camada(&p, prefixo, dim)).unwrap();
        let ram = Embedding::f32(&p, &nome).unwrap();
        assert!(matches!(disco, Embedding::NoDisco { .. }) && disco.dim() == dim);
        for id in 0..linhas {
            assert_eq!(disco.linha(id), ram.linha(id), "linha {id}");
        }
        assert!(!matches!(Embedding::por_camada(&p, prefixo, dim).unwrap(), Embedding::NoDisco { .. }));
        drop((p, disco));
        let _ = std::fs::remove_dir_all(&pasta);
    }

    /// int4: nibble baixo primeiro, [0,15] → [-8,7]; int2: 2 bits por valor do menos significativo, [0,3] → [-2,1].
    #[test]
    fn desempacota_como_o_oficial() {
        let mut s = vec![0.0; 2];
        desempacotar(4, &[0x1F], 1.0, &mut s); // baixo 0xF=15 → 7 ; alto 0x1 → -7
        assert_eq!(s, vec![7.0, -7.0]);
        let mut s = vec![0.0; 4];
        desempacotar(2, &[0b11_10_01_00], 2.0, &mut s); // 0,1,2,3 → -2,-1,0,1 (× 2)
        assert_eq!(s, vec![-4.0, -2.0, 0.0, 2.0]);
        let mut s = vec![0.0; 2];
        desempacotar(8, &[0xFF, 0x05], 0.5, &mut s);
        assert_eq!(s, vec![-0.5, 2.5]);
    }
}
