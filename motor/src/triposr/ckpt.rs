//! Lê um `.ckpt` do PyTorch (um zip com `data.pkl` e um arquivo por tensor) SEM executar o pickle: um interpretador
//! mínimo que só aceita as instruções e os nomes de um dicionário de tensores. Qualquer outra coisa é erro.

use anyhow::{Context, Result, anyhow, bail, ensure};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::rc::Rc;
use std::sync::Mutex;

struct Tensor {
    /// posição do primeiro valor no arquivo
    inicio: u64,
    forma: Vec<usize>,
}

/// O checkpoint aberto: só o índice fica na memória; cada tensor é lido do disco quando pedido.
pub struct Ckpt {
    arquivo: Mutex<File>,
    tensores: HashMap<String, Tensor>,
}

impl Ckpt {
    pub fn abrir(caminho: &Path) -> Result<Self> {
        let mut f = File::open(caminho).with_context(|| format!("não deu para abrir {}", caminho.display()))?;
        let entradas = indice_zip(&mut f)?;
        let (nome, &(inicio, tam)) = entradas.iter().find(|(n, _)| n.ends_with("/data.pkl")).ok_or_else(|| anyhow!("o checkpoint não tem data.pkl"))?;
        ensure!(tam < 64 << 20, "data.pkl grande demais");
        let raiz = nome.trim_end_matches("data.pkl").to_string();
        let mut pkl = vec![0; tam as usize];
        f.seek(SeekFrom::Start(inicio))?;
        f.read_exact(&mut pkl)?;
        let mut tensores = HashMap::new();
        for (nome, t) in ler_pickle(&pkl)? {
            let &(inicio, tam) = entradas.get(&format!("{raiz}data/{}", t.armazem)).ok_or_else(|| anyhow!("{nome}: dados ausentes"))?;
            let fim = t.forma.iter().try_fold(1usize, |a, &b| a.checked_mul(b)).and_then(|n| n.checked_add(t.desloc)).and_then(|n| n.checked_mul(4));
            ensure!(fim.is_some_and(|f| f as u64 <= tam), "{nome}: tamanho não confere");
            tensores.insert(nome, Tensor { inicio: inicio + t.desloc as u64 * 4, forma: t.forma });
        }
        Ok(Self { arquivo: Mutex::new(f), tensores })
    }

    pub fn forma(&self, nome: &str) -> Result<&[usize]> {
        Ok(&self.tensores.get(nome).ok_or_else(|| anyhow!("o checkpoint não tem {nome}"))?.forma)
    }

    /// O tensor inteiro, conferindo a forma.
    pub fn ler(&self, nome: &str, forma: &[usize]) -> Result<Vec<f32>> {
        let t = self.tensores.get(nome).ok_or_else(|| anyhow!("o checkpoint não tem {nome}"))?;
        ensure!(t.forma == forma, "{nome}: forma {:?}, esperada {forma:?}", t.forma);
        let n: usize = forma.iter().product();
        let mut v = vec![0f32; n];
        // SAFETY: `v` tem n·4 bytes e qualquer padrão de bits é um f32 válido.
        let bytes = unsafe { std::slice::from_raw_parts_mut(v.as_mut_ptr().cast::<u8>(), n * 4) };
        let mut f = self.arquivo.lock().unwrap();
        f.seek(SeekFrom::Start(t.inicio))?;
        f.read_exact(bytes)?;
        Ok(v)
    }
}

/// nome → (posição dos dados, tamanho). O PyTorch grava sem compressão.
fn indice_zip(f: &mut File) -> Result<HashMap<String, (u64, u64)>> {
    let total = f.seek(SeekFrom::End(0))?;
    let cauda = total.min(66_000);
    let mut b = vec![0; cauda as usize];
    f.seek(SeekFrom::Start(total - cauda))?;
    f.read_exact(&mut b)?;
    let u16_ = |b: &[u8], i: usize| -> Result<u64> { Ok(u64::from(u16::from_le_bytes(b.get(i..i + 2).context("zip cortado")?.try_into()?))) };
    let u32_ = |b: &[u8], i: usize| -> Result<u64> { Ok(u64::from(u32::from_le_bytes(b.get(i..i + 4).context("zip cortado")?.try_into()?))) };
    let e = b.windows(4).rposition(|w| w == b"PK\x05\x06").ok_or_else(|| anyhow!("não é um checkpoint do PyTorch (zip)"))?;
    let (n, tam, ini) = (u16_(&b, e + 10)?, u32_(&b, e + 12)?, u32_(&b, e + 16)?);
    ensure!(ini != 0xffff_ffff && ini + tam <= total, "zip64 não é aceito");
    let mut dir = vec![0; tam as usize];
    f.seek(SeekFrom::Start(ini))?;
    f.read_exact(&mut dir)?;
    let (mut i, mut r) = (0usize, HashMap::new());
    for _ in 0..n {
        ensure!(dir.get(i..i + 4) == Some(b"PK\x01\x02"), "índice do zip estragado");
        let (metodo, comp, cru) = (u16_(&dir, i + 10)?, u32_(&dir, i + 20)?, u32_(&dir, i + 24)?);
        let (ln, lx, lc, local) = (u16_(&dir, i + 28)? as usize, u16_(&dir, i + 30)? as usize, u16_(&dir, i + 32)? as usize, u32_(&dir, i + 42)?);
        ensure!(metodo == 0 && comp == cru, "checkpoint comprimido não é aceito");
        let nome = String::from_utf8_lossy(dir.get(i + 46..i + 46 + ln).context("zip cortado")?).into_owned();
        let mut c = [0u8; 30];
        f.seek(SeekFrom::Start(local))?;
        f.read_exact(&mut c)?;
        ensure!(&c[..4] == b"PK\x03\x04", "entrada do zip estragada");
        let dados = local + 30 + u16_(&c, 26)? + u16_(&c, 28)?;
        ensure!(dados + cru <= total, "zip cortado");
        r.insert(nome, (dados, cru));
        i += 46 + ln + lx + lc;
    }
    Ok(r)
}

#[derive(Clone)]
struct Referencia {
    armazem: String,
    desloc: usize,
    forma: Vec<usize>,
}

#[derive(Clone)]
enum V {
    Marca,
    Int(i64),
    Logico,
    Texto(String),
    Tupla(Vec<V>),
    Dict(Rc<RefCell<Vec<(String, V)>>>),
    Global(String),
    Armazem(String),
    Tensor(Referencia),
}

fn ler_pickle(b: &[u8]) -> Result<Vec<(String, Referencia)>> {
    let mut i = 0usize;
    let mut pilha: Vec<V> = Vec::new();
    let mut memo: HashMap<u32, V> = HashMap::new();
    let falta = || anyhow!("pickle malformado");
    macro_rules! pegar {
        ($n:expr) => {{
            let s = b.get(i..i + $n).ok_or_else(falta)?;
            i += $n;
            s
        }};
    }
    macro_rules! tirar {
        () => {
            pilha.pop().ok_or_else(falta)?
        };
    }
    fn ate_marca(p: &mut Vec<V>) -> Result<Vec<V>> {
        let m = p.iter().rposition(|v| matches!(v, V::Marca)).ok_or_else(|| anyhow!("pickle malformado"))?;
        let r = p.split_off(m + 1);
        p.pop();
        Ok(r)
    }
    loop {
        let op = pegar!(1)[0];
        match op {
            0x80 => {
                pegar!(1);
            }
            b'}' => pilha.push(V::Dict(Rc::default())),
            b')' => pilha.push(V::Tupla(Vec::new())),
            b'(' => pilha.push(V::Marca),
            0x88 | 0x89 => pilha.push(V::Logico),
            b'q' => {
                let k = u32::from(pegar!(1)[0]);
                memo.insert(k, pilha.last().ok_or_else(falta)?.clone());
            }
            b'r' => {
                let k = u32::from_le_bytes(pegar!(4).try_into()?);
                memo.insert(k, pilha.last().ok_or_else(falta)?.clone());
            }
            b'h' => {
                let k = u32::from(pegar!(1)[0]);
                pilha.push(memo.get(&k).ok_or_else(falta)?.clone());
            }
            b'j' => {
                let k = u32::from_le_bytes(pegar!(4).try_into()?);
                pilha.push(memo.get(&k).ok_or_else(falta)?.clone());
            }
            b'K' => pilha.push(V::Int(i64::from(pegar!(1)[0]))),
            b'M' => pilha.push(V::Int(i64::from(u16::from_le_bytes(pegar!(2).try_into()?)))),
            b'J' => pilha.push(V::Int(i64::from(i32::from_le_bytes(pegar!(4).try_into()?)))),
            b'X' => {
                let n = u32::from_le_bytes(pegar!(4).try_into()?) as usize;
                pilha.push(V::Texto(std::str::from_utf8(pegar!(n))?.to_string()));
            }
            b'c' => {
                let mut linha = || -> Result<String> {
                    let fim = b[i..].iter().position(|&x| x == b'\n').ok_or_else(falta)?;
                    let s = std::str::from_utf8(&b[i..i + fim])?.to_string();
                    i += fim + 1;
                    Ok(s)
                };
                let g = format!("{} {}", linha()?, linha()?);
                // a lista inteira do que um dicionário de tensores usa; nada disto é executado
                ensure!(
                    matches!(g.as_str(), "collections OrderedDict" | "torch FloatStorage" | "torch._utils _rebuild_tensor_v2"),
                    "o checkpoint pede \"{g}\", que não é um tensor: recusado"
                );
                pilha.push(V::Global(g));
            }
            0x85..=0x87 => {
                let n = usize::from(op - 0x84);
                ensure!(pilha.len() >= n, "pickle malformado");
                let t = pilha.split_off(pilha.len() - n);
                pilha.push(V::Tupla(t));
            }
            b't' => {
                let t = ate_marca(&mut pilha)?;
                pilha.push(V::Tupla(t));
            }
            b'Q' => match tirar!() {
                // ('storage', FloatStorage, chave, 'cpu', n)
                V::Tupla(t) => match t.as_slice() {
                    [V::Texto(s), V::Global(g), V::Texto(chave), ..] if s == "storage" && g == "torch FloatStorage" => pilha.push(V::Armazem(chave.clone())),
                    _ => bail!("armazenamento de tensor desconhecido"),
                },
                _ => bail!("pickle malformado"),
            },
            b'R' => {
                let (args, f) = (tirar!(), tirar!());
                let (V::Tupla(args), V::Global(g)) = (args, f) else { bail!("pickle malformado") };
                pilha.push(if g == "collections OrderedDict" && args.is_empty() { V::Dict(Rc::default()) } else { V::Tensor(tensor(&g, &args)?) });
            }
            b's' => {
                let (v, k) = (tirar!(), tirar!());
                guardar(pilha.last(), vec![k, v])?;
            }
            b'u' => {
                let t = ate_marca(&mut pilha)?;
                guardar(pilha.last(), t)?;
            }
            b'.' => break,
            o => bail!("instrução de pickle não aceita: 0x{o:02x}"),
        }
    }
    let Some(V::Dict(d)) = pilha.pop() else { bail!("o checkpoint não é um dicionário de tensores") };
    let d = d.borrow();
    d.iter()
        .map(|(k, v)| match v {
            V::Tensor(t) => Ok((k.clone(), t.clone())),
            _ => Err(anyhow!("{k} não é um tensor")),
        })
        .collect()
}

fn guardar(alvo: Option<&V>, pares: Vec<V>) -> Result<()> {
    let Some(V::Dict(d)) = alvo else { bail!("pickle malformado") };
    let mut it = pares.into_iter();
    while let (Some(k), Some(v)) = (it.next(), it.next()) {
        let V::Texto(k) = k else { bail!("chave que não é texto") };
        ensure!(!matches!(v, V::Dict(_)), "dicionário dentro de dicionário não é aceito");
        d.borrow_mut().push((k, v));
    }
    Ok(())
}

/// `_rebuild_tensor_v2(armazém, deslocamento, forma, passos, …)`, só contíguo.
fn tensor(g: &str, args: &[V]) -> Result<Referencia> {
    let ints = |v: &V| -> Result<Vec<usize>> {
        let V::Tupla(t) = v else { bail!("forma de tensor inválida") };
        t.iter().map(|x| if let V::Int(n) = x { Ok(usize::try_from(*n)?) } else { Err(anyhow!("forma de tensor inválida")) }).collect()
    };
    match args {
        [V::Armazem(a), V::Int(d), forma, passos, ..] if g == "torch._utils _rebuild_tensor_v2" => {
            let (forma, passos) = (ints(forma)?, ints(passos)?);
            ensure!(forma.len() == passos.len(), "forma de tensor inválida");
            let mut p = 1usize;
            for (n, s) in forma.iter().zip(&passos).rev() {
                ensure!(*n == 1 || *s == p, "tensor não contíguo");
                p = p.checked_mul(*n).context("tensor grande demais")?;
            }
            Ok(Referencia { armazem: a.clone(), desloc: usize::try_from(*d)?, forma })
        }
        _ => bail!("tensor em formato desconhecido"),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn recusa_o_que_nao_e_tensor() {
        // cos\nsystem\n(X..echo..tR.
        let mau = b"\x80\x02cos\nsystem\n(X\x04\x00\x00\x00echotR.";
        assert!(ler_pickle(mau).err().unwrap().to_string().contains("os system"));
        for cortado in [&b"\x80\x02"[..], b"}(X\xff\xff\xff\xff", b"u.", b"R.", b"h\x07.", b""] {
            assert!(ler_pickle(cortado).is_err());
        }
        assert!(ler_pickle(b"\x80\x02}.").unwrap().is_empty());
    }
}
