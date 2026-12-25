//! Formatos compactos: o Q6 (pesos e cache), o cache KV em f32, bf16, Q8 ou Q6, a conferência das combinações
//! antes de carregar e as contas de memória.
//!
//! **Q6**: blocos de 32 valores de 6 bits com sinal (complemento de dois, -31 a 31) e uma escala f16. O valor `k` do
//! bloco ocupa os bits `6k..6k+6` dos 24 bytes lidos como um número só, do byte menos significativo para o mais.
//! Assim cada 4 valores cabem em 3 bytes (a CPU desempacota com um embaralhamento) e o bloco é 6 palavras de 32 bits
//! alinhadas (o que a placa lê).

use crate::comum::{FormatoCache, Precisao, f16_para_f32};
use crate::ops;
use anyhow::{Result, bail};
use rayon::prelude::*;

/// Valores por bloco, no Q8 e no Q6.
pub const BLOCO: usize = 32;
/// Bytes de um bloco Q6, sem a escala.
pub const BYTES_Q6: usize = 24;

/// **Plano B do Q6**: com `false`, os pesos e o cache em Q6 são recusados antes de carregar e saem das listas de formatos
/// disponíveis. `MOTOR_SEM_Q6=1` no ambiente faz o mesmo sem recompilar.
pub const Q6_LIGADO: bool = true;

/// O Q6 (experimental) pode ser usado neste processo?
pub fn q6_ligado() -> bool {
    Q6_LIGADO && std::env::var_os("MOTOR_SEM_Q6").is_none_or(|v| v.is_empty() || v == "0")
}

// ─── tamanhos ─────────────────────────────────────────────────────────────────────────────────────

impl Precisao {
    /// Bytes que `parametros` pesos (bf16 no arquivo) ocupam na memória. As lineares de largura que não é múltipla de 32
    /// continuam em bf16 e não entram nesta conta: são exceção.
    pub fn bytes(self, parametros: u64) -> u64 {
        match self {
            Precisao::Original => parametros * 2,
            Precisao::Q8 => parametros * 34 / 32,
            Precisao::Q6 => parametros * 26 / 32,
        }
    }

    pub fn de(nome: &str) -> Option<Self> {
        match nome {
            "original" | "bf16" => Some(Precisao::Original),
            "q8" => Some(Precisao::Q8),
            "q6" => Some(Precisao::Q6),
            _ => None,
        }
    }

    pub fn nome(self) -> &'static str {
        match self {
            Precisao::Original => "original",
            Precisao::Q8 => "q8",
            Precisao::Q6 => "q6",
        }
    }
}

impl FormatoCache {
    pub const TODOS: [FormatoCache; 4] = [FormatoCache::F32, FormatoCache::Bf16, FormatoCache::Q8, FormatoCache::Q6];

    /// Bytes de `valores` números (múltiplo de 32 no Q8 e no Q6).
    pub fn bytes(self, valores: u64) -> u64 {
        match self {
            FormatoCache::F32 => valores * 4,
            FormatoCache::Bf16 => valores * 2,
            FormatoCache::Q8 => valores * 34 / 32,
            FormatoCache::Q6 => valores * 26 / 32,
        }
    }

    /// Guarda em blocos de 32 com escala?
    pub fn em_blocos(self) -> bool {
        matches!(self, FormatoCache::Q8 | FormatoCache::Q6)
    }

    pub fn de(nome: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|f| f.nome() == nome)
    }

    pub fn nome(self) -> &'static str {
        match self {
            FormatoCache::F32 => "f32",
            FormatoCache::Bf16 => "bf16",
            FormatoCache::Q8 => "q8",
            FormatoCache::Q6 => "q6",
        }
    }
}

/// Bytes do cache KV de uma conversa de `posicoes` tokens, pelo `config.json`. Só o KV: os estados recorrentes e de
/// convolução têm tamanho fixo. Na placa o cache cresce dobrando, então pode ocupar até o dobro disto.
pub fn bytes_cache(cfg: &serde_json::Value, formato: FormatoCache, posicoes: u64) -> Result<u64> {
    let valores: u64 = crate::arquiteturas::kv_por_camada(cfg)?.iter().map(|&(nkv, d)| 2 * (nkv * d) as u64).sum();
    Ok(formato.bytes(valores * posicoes))
}

/// A combinação de formatos funciona neste modelo? Só pelo `config.json`: chamada antes de ler os pesos.
pub fn conferir(cfg: &serde_json::Value, pesos: Precisao, cache: FormatoCache) -> Result<()> {
    if !q6_ligado() && (pesos == Precisao::Q6 || cache == FormatoCache::Q6) {
        bail!("o formato Q6 é experimental e está desligado neste motor: use Q8");
    }
    if cache.em_blocos()
        && let Some((_, d)) = crate::arquiteturas::kv_por_camada(cfg)?.into_iter().find(|(_, d)| d % BLOCO != 0)
    {
        bail!("cache em {} precisa de cabeças de atenção de largura múltipla de 32, e este modelo tem {d}: use o cache em f32 ou bf16", cache.nome());
    }
    Ok(())
}

// ─── blocos ───────────────────────────────────────────────────────────────────────────────────────

/// Um bloco de 32 valores → inteiros em [-maximo, maximo]; devolve a escala (bits f16). A escala para no maior f16: um
/// valor absurdo satura em vez de virar infinito.
fn quantizar_bloco(x: &[f32], maximo: f32, saida: &mut [i8; BLOCO]) -> u16 {
    let max = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let bits = half::f16::from_f32((max / maximo).min(half::f16::MAX.to_f32())).to_bits();
    let esc = f16_para_f32(bits);
    let inv = if esc > 0.0 { 1.0 / esc } else { 0.0 };
    for (s, v) in saida.iter_mut().zip(x) {
        *s = (v * inv).round().clamp(-maximo, maximo) as i8;
    }
    bits
}

/// 32 inteiros de 6 bits → 24 bytes.
pub fn empacotar_q6(q: &[i8; BLOCO], saida: &mut [u8]) {
    for (g, b) in q.as_chunks::<4>().0.iter().zip(saida.as_chunks_mut::<3>().0) {
        let v = g.iter().enumerate().fold(0u32, |a, (k, &x)| a | (x as u32 & 0x3F) << (6 * k));
        b.copy_from_slice(&v.to_le_bytes()[..3]);
    }
}

/// 24 bytes → 32 inteiros de 6 bits (o caminho escalar; o AVX2 está em `ops`).
pub fn desempacotar_q6(bloco: &[u8]) -> [i8; BLOCO] {
    let mut q = [0i8; BLOCO];
    for (g, b) in q.as_chunks_mut::<4>().0.iter_mut().zip(bloco.as_chunks::<3>().0) {
        let v = u32::from_le_bytes([b[0], b[1], b[2], 0]);
        for (k, x) in g.iter_mut().enumerate() {
            // sobe o campo para os 6 bits de cima do byte e desce com sinal
            *x = (((v >> (6 * k)) as u8) << 2) as i8 >> 2;
        }
    }
    q
}

/// Quantiza `linhas × colunas` valores (lidos por `valor(linha, coluna)`) em Q6, com a escala max|w|/31 em f16.
/// `colunas` múltiplo de 32.
pub fn quantizar_q6(linhas: usize, colunas: usize, valor: impl Fn(usize, usize) -> f32 + Sync) -> (Vec<u8>, Vec<u16>) {
    assert!(colunas > 0 && colunas.is_multiple_of(BLOCO), "Q6 com largura {colunas}: não é múltipla de 32");
    let blocos = colunas / BLOCO;
    let mut dados = vec![0u8; linhas * blocos * BYTES_Q6];
    let mut escalas = vec![0u16; linhas * blocos];
    dados.par_chunks_mut(blocos * BYTES_Q6).zip(escalas.par_chunks_mut(blocos)).enumerate().for_each(|(r, (dl, el))| {
        let (mut x, mut q) = ([0.0f32; BLOCO], [0i8; BLOCO]);
        for (b, (d, e)) in dl.chunks_mut(BYTES_Q6).zip(el).enumerate() {
            for (k, v) in x.iter_mut().enumerate() {
                *v = valor(r, b * BLOCO + k);
            }
            *e = quantizar_bloco(&x, 31.0, &mut q);
            empacotar_q6(&q, d);
        }
    });
    (dados, escalas)
}

/// Blocos Q6 → f32.
pub fn linha_q6(dados: &[u8], escalas: &[u16], saida: &mut [f32]) {
    for ((s, d), &e) in saida.chunks_mut(BLOCO).zip(dados.chunks(BYTES_Q6)).zip(escalas) {
        let e = f16_para_f32(e);
        for (v, q) in s.iter_mut().zip(desempacotar_q6(d)) {
            *v = f32::from(q) * e;
        }
    }
}

// ─── cache KV na RAM ──────────────────────────────────────────────────────────────────────────────

/// As chaves (ou os valores) de uma camada: `[posição][cabeças_kv · d]`, no formato escolhido.
#[derive(Clone, Debug)]
pub enum Cache {
    F32(Vec<f32>),
    Bf16(Vec<u16>),
    Q8 { dados: Vec<i8>, escalas: Vec<u16> },
    Q6 { dados: Vec<u8>, escalas: Vec<u16> },
}

impl Cache {
    pub fn novo(formato: FormatoCache) -> Self {
        match formato {
            FormatoCache::F32 => Self::F32(Vec::new()),
            FormatoCache::Bf16 => Self::Bf16(Vec::new()),
            FormatoCache::Q8 => Self::Q8 { dados: Vec::new(), escalas: Vec::new() },
            FormatoCache::Q6 => Self::Q6 { dados: Vec::new(), escalas: Vec::new() },
        }
    }

    pub fn formato(&self) -> FormatoCache {
        match self {
            Self::F32(_) => FormatoCache::F32,
            Self::Bf16(_) => FormatoCache::Bf16,
            Self::Q8 { .. } => FormatoCache::Q8,
            Self::Q6 { .. } => FormatoCache::Q6,
        }
    }

    /// Quantos valores estão guardados.
    pub fn valores(&self) -> usize {
        match self {
            Self::F32(v) => v.len(),
            Self::Bf16(v) => v.len(),
            Self::Q8 { dados, .. } => dados.len(),
            Self::Q6 { escalas, .. } => escalas.len() * BLOCO,
        }
    }

    pub fn bytes(&self) -> usize {
        self.formato().bytes(self.valores() as u64) as usize
    }

    /// Acrescenta posições inteiras. No Q8 e no Q6 a largura da cabeça é múltipla de 32 (ver [`conferir`]): cada bloco
    /// é de uma cabeça só, e cortar numa posição nunca parte um bloco.
    pub fn acrescentar(&mut self, x: &[f32]) {
        assert!(!self.formato().em_blocos() || x.len().is_multiple_of(BLOCO), "cache em blocos com {} valores", x.len());
        match self {
            Self::F32(v) => v.extend_from_slice(x),
            Self::Bf16(v) => v.extend(x.iter().map(|&f| half::bf16::from_f32(f).to_bits())),
            Self::Q8 { dados, escalas } => {
                let mut q = [0i8; BLOCO];
                for b in x.chunks(BLOCO) {
                    escalas.push(quantizar_bloco(b, 127.0, &mut q));
                    dados.extend_from_slice(&q);
                }
            }
            Self::Q6 { dados, escalas } => {
                let (mut q, mut d) = ([0i8; BLOCO], [0u8; BYTES_Q6]);
                for b in x.chunks(BLOCO) {
                    escalas.push(quantizar_bloco(b, 31.0, &mut q));
                    empacotar_q6(&q, &mut d);
                    dados.extend_from_slice(&d);
                }
            }
        }
    }

    /// De `antes` posições para as primeiras `n`.
    pub fn truncar(&mut self, antes: usize, n: usize) {
        if antes == 0 || n >= antes {
            return;
        }
        let ate = |total: usize| total / antes * n;
        match self {
            Self::F32(v) => v.truncate(ate(v.len())),
            Self::Bf16(v) => v.truncate(ate(v.len())),
            Self::Q8 { dados, escalas } => {
                dados.truncate(ate(dados.len()));
                escalas.truncate(ate(escalas.len()));
            }
            Self::Q6 { dados, escalas } => {
                dados.truncate(ate(dados.len()));
                escalas.truncate(ate(escalas.len()));
            }
        }
    }

    /// Produto escalar de `q` com os valores guardados a partir de `ini`.
    #[inline]
    pub fn dot(&self, ini: usize, q: &[f32]) -> f32 {
        let fim = ini + q.len();
        match self {
            Self::F32(v) => ops::dot(q, &v[ini..fim]),
            Self::Bf16(v) => ops::dot_bf16(&v[ini..fim], q),
            Self::Q8 { dados, escalas } => ops::dot_q8(&dados[ini..fim], &escalas[ini / BLOCO..fim / BLOCO], q),
            Self::Q6 { dados, escalas } => ops::dot_q6(&dados[ini / BLOCO * BYTES_Q6..fim / BLOCO * BYTES_Q6], &escalas[ini / BLOCO..fim / BLOCO], q),
        }
    }

    /// `saida += a · valores[ini..]`.
    #[inline]
    pub fn somar(&self, ini: usize, a: f32, saida: &mut [f32]) {
        let fim = ini + saida.len();
        match self {
            Self::F32(v) => saida.iter_mut().zip(&v[ini..fim]).for_each(|(o, x)| *o += a * x),
            Self::Bf16(v) => ops::somar_bf16(saida, a, &v[ini..fim]),
            Self::Q8 { dados, escalas } => ops::somar_q8(saida, a, &dados[ini..fim], &escalas[ini / BLOCO..fim / BLOCO]),
            Self::Q6 { dados, escalas } => ops::somar_q6(saida, a, &dados[ini / BLOCO * BYTES_Q6..fim / BLOCO * BYTES_Q6], &escalas[ini / BLOCO..fim / BLOCO]),
        }
    }

    /// Tudo em f32 (testes).
    pub fn para_f32(&self) -> Vec<f32> {
        let mut r = vec![0.0f32; self.valores()];
        self.somar(0, 1.0, &mut r);
        r
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::comum::{Estado, EstadoCamada, atencao, atencao_cache};

    fn dados(n: usize, semente: usize) -> Vec<f32> {
        (0..n).map(|i| (((i * 7919 + semente * 104_729) % 2003) as f32 / 1001.0 - 1.0) * (1.0 + (i % 5) as f32)).collect()
    }

    #[test]
    fn q6_ida_e_volta_de_todos_os_valores() {
        // cada valor de 6 bits em cada posição do bloco
        for desloc in 0..64i32 {
            let q: [i8; BLOCO] = std::array::from_fn(|k| ((k as i32 * 5 + desloc) % 64 - 32) as i8);
            let mut b = [0u8; BYTES_Q6];
            empacotar_q6(&q, &mut b);
            assert_eq!(desempacotar_q6(&b), q);
        }
        // a ordem dos bits: é o que o AVX2 e a placa supõem
        let mut q = [0i8; BLOCO];
        (q[0], q[1], q[31]) = (1, -1, -32);
        let mut b = [0u8; BYTES_Q6];
        empacotar_q6(&q, &mut b);
        assert_eq!((b[0], b[1], b[23]), (0b1100_0001, 0b0000_1111, 0b1000_0000));
    }

    #[test]
    fn q6_erra_no_maximo_meio_passo() {
        let (linhas, colunas) = (3, 96);
        let w = dados(linhas * colunas, 1);
        let (d, e) = quantizar_q6(linhas, colunas, |r, c| w[r * colunas + c]);
        assert_eq!((d.len(), e.len()), (linhas * colunas * 6 / 8, linhas * colunas / 32));
        assert_eq!((d.len() + e.len() * 2) as u64, Precisao::Q6.bytes((linhas * colunas) as u64));
        let mut volta = vec![0.0; w.len()];
        linha_q6(&d, &e, &mut volta);
        for (i, (a, b)) in w.iter().zip(&volta).enumerate() {
            assert!((a - b).abs() <= 0.51 * f16_para_f32(e[i / 32]), "valor {i}: {a} virou {b}");
        }
    }

    #[test]
    fn blocos_zerados_e_enormes_nao_viram_infinito() {
        for f in FormatoCache::TODOS {
            let mut c = Cache::novo(f);
            c.acrescentar(&[0.0; 32]);
            c.acrescentar(&[1e30; 32]);
            let v = c.para_f32();
            assert!(v[..32].iter().all(|x| *x == 0.0) && v.iter().all(|x| x.is_finite()), "{f:?}");
        }
    }

    #[test]
    fn atencao_com_cache_f32_e_a_mesma_e_a_quantizada_e_a_dos_valores_guardados() {
        let (nq, nkv, d, pos, t) = (4, 2, 64, 37, 3);
        let (k, v, q) = (dados(pos * nkv * d, 2), dados(pos * nkv * d, 3), dados(t * nq * d, 4));
        for janela in [None, Some(8)] {
            for f in FormatoCache::TODOS {
                let (mut kc, mut vc) = (Cache::novo(f), Cache::novo(f));
                kc.acrescentar(&k);
                vc.acrescentar(&v);
                let r = atencao_cache(&q, t, pos - t, (nq, nkv, d), &kc, &vc, janela, 0.05);
                let certo = atencao(&q, t, pos - t, (nq, nkv, d), &kc.para_f32(), &vc.para_f32(), janela, 0.05);
                if f == FormatoCache::F32 {
                    assert_eq!(kc.para_f32(), k);
                    assert_eq!(r, certo, "o f32 não muda nem um bit");
                }
                for (a, b) in r.iter().zip(&certo) {
                    assert!((a - b).abs() < 1e-4, "{f:?}: {a} × {b}");
                }
            }
        }
    }

    #[test]
    fn cortar_clonar_e_contar_bytes() {
        let por_pos = 2 * 64;
        let x = dados(10 * por_pos, 5);
        for f in FormatoCache::TODOS {
            let (mut inteiro, mut parte) = (Cache::novo(f), Cache::novo(f));
            inteiro.acrescentar(&x);
            parte.acrescentar(&x[..4 * por_pos]);
            let mut e = Estado { posicao: 10, camadas: vec![EstadoCamada::Kv { k: inteiro.clone(), v: inteiro.clone() }, EstadoCamada::Compartilhado], gpu: None };
            assert_eq!(e.bytes() as u64, 2 * f.bytes(x.len() as u64));
            let copia = e.clonar().unwrap();
            assert!(e.truncar(4) && e.posicao == 4 && copia.posicao == 10);
            let EstadoCamada::Kv { k, .. } = &mut e.camadas[0] else { unreachable!() };
            assert_eq!(k.para_f32(), parte.para_f32(), "{f:?}: cortado = nunca escrito");
            // reaproveitar o prefixo: o resto escrito de novo dá o cache inteiro
            k.acrescentar(&x[4 * por_pos..]);
            assert_eq!(k.para_f32(), inteiro.para_f32());
            let EstadoCamada::Kv { k, .. } = &copia.camadas[0] else { unreachable!() };
            assert_eq!(k.para_f32(), inteiro.para_f32(), "a cópia não mudou com o corte");
        }
    }
}
