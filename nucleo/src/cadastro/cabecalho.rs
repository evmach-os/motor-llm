//! O começo de um arquivo de pesos: o bastante para saber que modelo é, sem baixar nem abrir o resto. Lê GGUF, safetensors, o
//! `ggml` do whisper.cpp e reconhece um checkpoint do PyTorch. Os dados vêm de fora: nada aqui confia nos tamanhos que o arquivo diz.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tipo {
    Gguf,
    Safetensors,
    /// whisper.cpp
    Ggml,
    /// checkpoint do PyTorch (um zip)
    Pytorch,
    #[default]
    Desconhecido,
}

#[derive(Clone, Debug, Default)]
pub struct Cabecalho {
    pub tipo: Tipo,
    /// os textos e os números do GGUF (as listas ficam de fora)
    pub dados: BTreeMap<String, String>,
    /// nome e tamanhos de cada tensor (a ordem dos tamanhos varia com o formato)
    pub tensores: Vec<(String, Vec<u64>)>,
    /// os números do começo de um modelo do whisper.cpp
    pub whisper: Vec<i32>,
    /// leu até o último tensor
    pub inteiro: bool,
}

/// Quanto ler, em tentativas: quase todo cabeçalho cabe na primeira.
pub const TENTATIVAS: [u64; 3] = [256 << 10, 4 << 20, 32 << 20];

const MAX_TENSORES: u64 = 200_000;
const MAX_DADOS: u64 = 10_000;

struct Leitor<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Leitor<'a> {
    fn pegar(&mut self, n: usize) -> Option<&'a [u8]> {
        let fim = self.i.checked_add(n)?;
        let r = self.b.get(self.i..fim)?;
        self.i = fim;
        Some(r)
    }
    fn u32(&mut self) -> Option<u32> {
        self.pegar(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&mut self) -> Option<u64> {
        self.pegar(8).and_then(|b| b.try_into().ok()).map(u64::from_le_bytes)
    }
    fn texto(&mut self) -> Option<String> {
        let n = usize::try_from(self.u64()?).ok()?;
        self.pegar(n).map(|b| String::from_utf8_lossy(b).into_owned())
    }

    /// Um valor do GGUF. `Some(None)` = lista, que é só pulada.
    fn valor(&mut self, tipo: u32, fundo: u32) -> Option<Option<String>> {
        let n = |t: u32| match t {
            0 | 1 | 7 => Some(1usize),
            2 | 3 => Some(2),
            4..=6 => Some(4),
            10..=12 => Some(8),
            _ => None,
        };
        match tipo {
            8 => self.texto().map(Some),
            9 if fundo < 4 => {
                let (t, quantos) = (self.u32()?, self.u64()?);
                match n(t) {
                    Some(b) => {
                        self.pegar(usize::try_from(quantos).ok()?.checked_mul(b)?)?;
                    }
                    None => {
                        for _ in 0..quantos {
                            self.valor(t, fundo + 1)?;
                        }
                    }
                }
                Some(None)
            }
            t => {
                let b = self.pegar(n(t)?)?;
                let mut x = [0u8; 8];
                x[..b.len()].copy_from_slice(b);
                Some(Some(match t {
                    6 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]).to_string(),
                    12 => f64::from_le_bytes(x).to_string(),
                    _ => u64::from_le_bytes(x).to_string(),
                }))
            }
        }
    }
}

fn gguf(b: &[u8]) -> Cabecalho {
    let mut c = Cabecalho { tipo: Tipo::Gguf, ..Default::default() };
    let mut l = Leitor { b, i: 4 };
    let mut ler = || -> Option<()> {
        let _versao = l.u32()?;
        let (tensores, dados) = (l.u64()?, l.u64()?);
        if tensores > MAX_TENSORES || dados > MAX_DADOS {
            return None;
        }
        for _ in 0..dados {
            let nome = l.texto()?;
            let tipo = l.u32()?;
            if let Some(v) = l.valor(tipo, 0)? {
                c.dados.insert(nome, v);
            }
        }
        for _ in 0..tensores {
            let nome = l.texto()?;
            let n = l.u32()?;
            if n > 8 {
                return None;
            }
            let tamanhos = (0..n).map(|_| l.u64()).collect::<Option<Vec<_>>>()?;
            l.pegar(12)?; // tipo e lugar
            c.tensores.push((nome, tamanhos));
        }
        c.inteiro = true;
        Some(())
    };
    let _ = ler();
    c
}

fn safetensors(b: &[u8], tamanho: u64) -> Cabecalho {
    let mut c = Cabecalho { tipo: Tipo::Safetensors, ..Default::default() };
    let fim = usize::try_from(tamanho).unwrap_or(usize::MAX).saturating_add(8);
    let Some(texto) = b.get(8..fim) else { return c };
    let Ok(serde_json::Value::Object(m)) = serde_json::from_slice(texto) else { return c };
    for (nome, v) in m {
        if nome == "__metadata__" {
            for (k, v) in v.as_object().into_iter().flatten() {
                c.dados.insert(k.clone(), v.as_str().unwrap_or_default().to_string());
            }
        } else {
            c.tensores.push((nome, v["shape"].as_array().into_iter().flatten().filter_map(|n| n.as_u64()).collect()));
        }
    }
    c.inteiro = true;
    c
}

/// `b`: o começo do arquivo.
pub fn ler(b: &[u8]) -> Cabecalho {
    if b.starts_with(b"GGUF") {
        return gguf(b);
    }
    if b.starts_with(b"lmgg") {
        let whisper: Vec<i32> = b[4..].as_chunks::<4>().0.iter().take(11).map(|x| i32::from_le_bytes(*x)).collect();
        return Cabecalho { tipo: Tipo::Ggml, inteiro: whisper.len() == 11, whisper, ..Default::default() };
    }
    if b.starts_with(b"PK\x03\x04") {
        return Cabecalho { tipo: Tipo::Pytorch, inteiro: true, ..Default::default() };
    }
    match b.get(..8).and_then(|x| x.try_into().ok()).map(u64::from_le_bytes) {
        Some(n) if (2..(256 << 20)).contains(&n) && b.get(8) == Some(&b'{') => safetensors(b, n),
        _ => Cabecalho::default(),
    }
}

impl Cabecalho {
    /// Dá para dizer o que é? Senão, vale ler mais.
    pub fn basta(&self) -> bool {
        self.inteiro || self.tipo == Tipo::Desconhecido || self.dados.contains_key("audiocpp.model_spec.json")
    }

    /// O tensor com este nome, com ou sem o prefixo dos checkpoints inteiros.
    pub fn tensor(&self, nome: &str) -> Option<&[u64]> {
        let igual = |t: &str| t == nome || t.strip_prefix("model.diffusion_model.") == Some(nome);
        self.tensores.iter().find(|(t, _)| igual(t)).map(|(_, d)| d.as_slice())
    }

    pub fn algum(&self, f: impl Fn(&str) -> bool) -> bool {
        self.tensores.iter().any(|(t, _)| f(t))
    }

    pub fn dado(&self, nome: &str) -> &str {
        self.dados.get(nome).map(String::as_str).unwrap_or_default()
    }
}
