//! Leitura dos pesos em safetensors (um arquivo ou vários, pelo `model.safetensors.index.json`).
//!
//! O safetensors é só: 8 bytes com o tamanho do cabeçalho, um JSON {nome: {dtype, shape, offsets}} e
//! os bytes crus. Lemos por mmap: nada é copiado até o tensor ser pedido.
//!
//! Checkpoint do MLX (`crate::mlx`): os nomes do mlx-vlm respondem pelos do transformers e cada matriz
//! quantizada (`.weight` em u32 + `.scales` + `.biases`) é entregue desempacotada em bf16 — com a rotação de
//! Hadamard do Bonsai desfeita —, como se o checkpoint fosse o original. As arquiteturas não sabem a diferença.

use anyhow::{Context, Result, bail};
use half::bf16;
use memmap2::Mmap;
use rayon::prelude::*;
use safetensors::{Dtype, SafeTensors};
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct Pesos {
    arquivos: Vec<Arc<Mmap>>,
    /// nome do tensor → índice em `arquivos`
    onde: HashMap<String, usize>,
    /// MLX: a quantização do `config.json` (`None` = pesos comuns)
    mlx: Option<crate::mlx::ConfigMlx>,
    /// salvo pelo MLX (metadado `format: mlx`): o mlx-lm guarda algumas normas já somadas de 1 (Qwen3.5)
    formato_mlx: bool,
    /// Bonsai: o bloco da Hadamard que a carga desfaz (`hadamard.json`)
    bloco_hadamard: Option<usize>,
}

/// Tensor já em f32, linha a linha (row-major), com a forma original.
pub struct Tensor {
    pub forma: Vec<usize>,
    pub dados: Vec<f32>,
}

/// Tensor cru (para pesos quantizados): bytes como estão no arquivo.
pub struct Cru {
    pub dtype: Dtype,
    pub forma: Vec<usize>,
    pub bytes: Vec<u8>,
}

/// Os arquivos de pesos que o modelo usa: os do `model.safetensors.index.json`, se houver; senão o
/// `model.safetensors`. Outros `.safetensors` da pasta ficam de fora — a Mistral, por exemplo, publica os
/// mesmos pesos também no formato próprio (`consolidated.safetensors`).
pub fn arquivos_de_pesos(pasta: &Path) -> Result<Vec<String>> {
    let indice = pasta.join("model.safetensors.index.json");
    if !indice.exists() {
        return Ok(vec!["model.safetensors".to_string()]);
    }
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&indice)?)?;
    arquivos_do_indice(&v)
}

/// Os arquivos citados no `weight_map` de um `model.safetensors.index.json`.
pub fn arquivos_do_indice(indice: &serde_json::Value) -> Result<Vec<String>> {
    let mut lista: Vec<String> =
        indice["weight_map"].as_object().context("index.json sem weight_map")?.values().filter_map(|f| f.as_str().map(String::from)).collect();
    lista.sort();
    lista.dedup();
    Ok(lista)
}

/// O final do nome da tabela de embedding por camada (Gemma 4): quase metade do arquivo, e cada token só lê uma linha.
pub const TABELA_POR_CAMADA: &str = "embed_tokens_per_layer.weight";

/// Um trecho de um arquivo de pesos.
pub struct Trecho {
    pub arquivo: PathBuf,
    pub inicio: u64,
    pub bytes: u64,
}

/// Onde está a tabela por camada em bf16, se o modelo tem uma: é o que dá para deixar no disco. Lê só o cabeçalho.
pub fn tabela_por_camada(pasta: &Path) -> Option<Trecho> {
    arquivos_de_pesos(pasta).ok()?.iter().find_map(|nome| {
        let arquivo = pasta.join(nome);
        // SAFETY: o arquivo não é modificado enquanto o motor roda.
        let mmap = unsafe { Mmap::map(&File::open(&arquivo).ok()?).ok()? };
        let (cabecalho, meta) = SafeTensors::read_metadata(&mmap).ok()?;
        let (_, t) = meta.tensors().into_iter().find(|(n, t)| n.ends_with(TABELA_POR_CAMADA) && t.dtype == Dtype::BF16)?;
        let (ini, fim) = t.data_offsets;
        Some(Trecho { arquivo, inicio: (8 + cabecalho + ini) as u64, bytes: (fim - ini) as u64 })
    })
}

/// Tira da RAM do processo as páginas de um arquivo mapeado que a carga já leu (elas continuam no cache do Windows, que as
/// solta quando alguém precisa). As que forem usadas de novo voltam sozinhas.
pub fn soltar_paginas(m: &Mmap) {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn VirtualUnlock(endereco: *const std::ffi::c_void, bytes: usize) -> i32;
        }
        // SAFETY: a faixa é o próprio mapeamento, vivo. Em páginas não travadas, a chamada só as tira do working set (e
        // devolve "erro", que é o esperado).
        unsafe { VirtualUnlock(m.as_ptr().cast(), m.len()) };
    }
    #[cfg(not(windows))]
    let _ = m;
}

impl Pesos {
    pub fn abrir(pasta: &Path) -> Result<Self> {
        let nomes_arquivos = arquivos_de_pesos(pasta)?;

        let mut arquivos = Vec::new();
        let mut onde = HashMap::new();
        let mut formato_mlx = false;
        for (i, nome) in nomes_arquivos.iter().enumerate() {
            let caminho = pasta.join(nome);
            let f = File::open(&caminho).with_context(|| format!("abrindo {}", caminho.display()))?;
            // SAFETY: o arquivo não é modificado enquanto o motor roda.
            let mmap = unsafe { Mmap::map(&f)? };
            let (_, meta) = SafeTensors::read_metadata(&mmap)?;
            formato_mlx |= meta.metadata().as_ref().is_some_and(|m| m.get("format").is_some_and(|f| f == "mlx"));
            for nome_tensor in SafeTensors::deserialize(&mmap)?.names() {
                onde.insert(nome_tensor.to_string(), i);
            }
            arquivos.push(Arc::new(mmap));
        }
        let cfg: serde_json::Value = std::fs::read_to_string(pasta.join("config.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let mlx = crate::mlx::ConfigMlx::ler(&cfg)?;
        let bloco_hadamard = match cfg["hadamard_config"].as_str() {
            None => None,
            Some(arq) => {
                let h: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(pasta.join(arq)).with_context(|| format!("lendo {arq}"))?)?;
                if h["prism.hadamard.transform"] != "normalized-sylvester-walsh-hadamard" || h["prism.hadamard.sign_mode"] != "explicit" {
                    bail!("{arq}: transformação de Hadamard que o motor não conhece");
                }
                Some(h["prism.hadamard.block_size"].as_u64().context("hadamard sem block_size")? as usize)
            }
        };
        Ok(Self { arquivos, onde, mlx, formato_mlx, bloco_hadamard })
    }

    /// O checkpoint foi salvo pelo MLX.
    pub fn formato_mlx(&self) -> bool {
        self.formato_mlx
    }

    /// O nome como está no arquivo: o pedido, ou o equivalente do mlx-vlm.
    fn real(&self, nome: &str) -> Option<String> {
        if self.onde.contains_key(nome) {
            return Some(nome.to_string());
        }
        crate::mlx::nome_mlx(nome).filter(|n| self.onde.contains_key(n))
    }

    pub fn existe(&self, nome: &str) -> bool {
        self.real(nome).is_some()
    }

    fn view<R>(&self, nome: &str, f: impl FnOnce(safetensors::tensor::TensorView<'_>) -> Result<R>) -> Result<R> {
        let real = self.real(nome).with_context(|| format!("tensor {nome} não existe"))?;
        let st = SafeTensors::deserialize(&self.arquivos[self.onde[&real]])?;
        f(st.tensor(&real)?)
    }

    /// MLX: a matriz quantizada de `nome` (um `.weight` em u32 com `.scales` ao lado) → (módulo, bits/grupo).
    fn quantizado(&self, nome: &str) -> Option<(String, crate::mlx::Quant)> {
        let cfg = self.mlx.as_ref()?;
        let modulo = nome.strip_suffix(".weight")?;
        let real = self.real(nome)?;
        let modulo_real = real.strip_suffix(".weight")?.to_string();
        if !self.existe(&format!("{modulo}.scales")) || self.view(nome, |t| Ok(t.dtype())).ok()? != Dtype::U32 {
            return None;
        }
        Some((modulo.to_string(), cfg.de(&modulo_real)?))
    }

    /// MLX: desempacota (e desfaz a Hadamard, no Bonsai) → forma e valores, arredondados para bf16.
    fn desquantizado(&self, nome: &str, modulo: &str, q: crate::mlx::Quant) -> Result<(Vec<usize>, Vec<f32>)> {
        let (forma, palavras) = self.view(nome, |t| {
            Ok((t.shape().to_vec(), t.data().as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect::<Vec<u32>>()))
        })?;
        let linhas = forma[0];
        let escalas = self.vetor(&format!("{modulo}.scales"))?;
        let bias = self.vetor(&format!("{modulo}.biases"))?;
        let mut w = crate::mlx::desquantizar(&palavras, &escalas, &bias, linhas, q).with_context(|| nome.to_string())?;
        let sinais = format!("{modulo}.signs");
        if let Some(bloco) = self.bloco_hadamard
            && self.existe(&sinais)
        {
            crate::mlx::desfazer_rotacao(&mut w, &self.vetor(&sinais)?, bloco).with_context(|| nome.to_string())?;
        }
        w.par_iter_mut().for_each(|v| *v = bf16::from_f32(*v).to_f32());
        let entrada = w.len() / linhas;
        Ok((vec![linhas, entrada], w))
    }

    /// Tensor de ponto flutuante (bf16/f16/f32) convertido para f32.
    pub fn tensor(&self, nome: &str) -> Result<Tensor> {
        if let Some((modulo, q)) = self.quantizado(nome) {
            let (forma, dados) = self.desquantizado(nome, &modulo, q)?;
            return Ok(Tensor { forma, dados });
        }
        self.view(nome, |t| {
            let b = t.data();
            let dados: Vec<f32> = match t.dtype() {
                Dtype::BF16 => b.par_chunks_exact(2).map(|x| bf16::from_le_bytes([x[0], x[1]]).to_f32()).collect(),
                Dtype::F16 => b.par_chunks_exact(2).map(|x| half::f16::from_le_bytes([x[0], x[1]]).to_f32()).collect(),
                Dtype::F32 => b.par_chunks_exact(4).map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]])).collect(),
                outro => bail!("{nome}: dtype {outro:?} não é ponto flutuante"),
            };
            Ok(Tensor { forma: t.shape().to_vec(), dados })
        })
    }

    pub fn vetor(&self, nome: &str) -> Result<Vec<f32>> {
        self.tensor(nome).map(|t| t.dados)
    }

    /// Escalar f32 (forma `[]` ou `[1]`).
    pub fn escalar(&self, nome: &str) -> Result<f32> {
        let v = self.vetor(nome)?;
        if v.len() != 1 {
            bail!("{nome}: esperava escalar, veio {} valores", v.len());
        }
        Ok(v[0])
    }

    /// Forma do tensor, sem ler os dados (a desempacotada, no MLX quantizado).
    pub fn forma(&self, nome: &str) -> Result<Vec<usize>> {
        if let Some((_, q)) = self.quantizado(nome) {
            return self.view(nome, |t| Ok(vec![t.shape()[0], t.shape()[1] * (32 / q.bits as usize)]));
        }
        self.view(nome, |t| Ok(t.shape().to_vec()))
    }

    /// O dtype (o MLX quantizado é entregue em bf16).
    pub fn dtype(&self, nome: &str) -> Result<Dtype> {
        if self.quantizado(nome).is_some() {
            return Ok(Dtype::BF16);
        }
        self.view(nome, |t| Ok(t.dtype()))
    }

    /// Tensor bf16 como está no arquivo (u16 = os bits do bf16), sem converter — metade da memória do f32.
    pub fn bf16(&self, nome: &str) -> Result<(Vec<usize>, Vec<u16>)> {
        if let Some((modulo, q)) = self.quantizado(nome) {
            let (forma, w) = self.desquantizado(nome, &modulo, q)?;
            return Ok((forma, w.par_iter().map(|v| bf16::from_f32(*v).to_bits()).collect()));
        }
        self.view(nome, |t| {
            if t.dtype() != Dtype::BF16 {
                bail!("{nome}: esperava BF16, é {:?}", t.dtype());
            }
            let dados: Vec<u16> = t.data().par_chunks_exact(2).map(|x| u16::from_le_bytes([x[0], x[1]])).collect();
            Ok((t.shape().to_vec(), dados))
        })
    }

    /// Os bytes bf16 do tensor direto do mmap, sem cópia, para quem converte na hora (o Q8 lê daqui).
    /// Copiar antes dobraria o pico: na tabela PLE do Gemma 4 E2B seriam 4,7 GB a mais, e numa máquina com
    /// 8 GB livres a carga abortava em "montando o modelo". `None` no MLX quantizado (não há bf16 no arquivo).
    pub fn com_bf16_mapeado<R>(&self, nome: &str, f: impl FnOnce(&[usize], &[u8]) -> Result<R>) -> Result<Option<R>> {
        if self.quantizado(nome).is_some() {
            return Ok(None);
        }
        self.view(nome, |t| {
            if t.dtype() != Dtype::BF16 {
                bail!("{nome}: esperava BF16, é {:?}", t.dtype());
            }
            f(t.shape(), t.data()).map(Some)
        })
    }

    /// O arquivo mapeado e onde o tensor bf16 começa nele, para ler do disco sob demanda. `None` = não está em bf16 cru.
    pub fn bf16_no_disco(&self, nome: &str) -> Result<Option<(Arc<Mmap>, usize)>> {
        if self.quantizado(nome).is_some() {
            return Ok(None);
        }
        let real = self.real(nome).with_context(|| format!("tensor {nome} não existe"))?;
        let mmap = &self.arquivos[self.onde[&real]];
        let base = mmap.as_ptr() as usize;
        self.view(nome, |t| Ok((t.dtype() == Dtype::BF16).then(|| (mmap.clone(), t.data().as_ptr() as usize - base))))
    }

    pub fn cru(&self, nome: &str) -> Result<Cru> {
        self.view(nome, |t| Ok(Cru { dtype: t.dtype(), forma: t.shape().to_vec(), bytes: t.data().to_vec() }))
    }
}
