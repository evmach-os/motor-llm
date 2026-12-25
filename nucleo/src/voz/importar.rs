//! Importar gravações de voz: WAV soltos, pastas ou um `.zip`, até virarem uma referência por emoção (docs/VOZ.md).
//!
//! 1. Cada áudio entra numa pasta de trabalho, com a emoção e a pessoa tiradas do nome. O original nunca é mexido.
//! 2. `montar` junta frases da MESMA pessoa e emoção, apara o silêncio e nivela.
//! 3. A pessoa confere o texto, diz a origem e a licença, declara a autorização, e só então a voz é gravada.
//!
//! O conteúdo é de fora: do zip só saem WAV, com nomes nossos, e tudo tem limite.

use super::vozes::{NovaReferencia, Voz, Vozes};
use super::Emocao;
use crate::fala::ler_wav_mono;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Limites do que entra.
#[derive(Clone, Copy)]
pub struct Limites {
    pub arquivos: usize,
    /// descompactado, somando tudo
    pub bytes: u64,
    pub bytes_por_arquivo: u64,
    pub segundos_por_arquivo: f64,
    /// itens de um zip, com pastas e o que não é áudio
    pub itens_do_zip: usize,
}

pub const LIMITES: Limites = Limites { arquivos: 2000, bytes: 1 << 30, bytes_por_arquivo: 64 << 20, segundos_por_arquivo: 600.0, itens_do_zip: 20_000 };

/// O `.zip` inteiro, como chega.
pub const MAX_ENVIO: usize = 512 << 20;

/// Uma montagem: para ao passar de `ALVO`, sem passar de `TETO`.
const ALVO: f64 = 8.0;
const TETO: f64 = 11.0;
const CURTO: f64 = 5.0;
const PAUSA: f64 = 0.25;
/// Quantas vezes a mesma frase entra. Com 4 iguais o modelo local falou mais uma em 18 de 45 falas; misturadas, em nenhuma.
const MAX_IGUAIS: usize = 2;
/// Gravações ouvidas por emoção para escolher as frases.
const CANDIDATAS: usize = 8;
const MAX_RECUSADOS: usize = 50;

// ─── o que o nome diz ────────────────────────────────────────────────────────────────────────────

fn sem_acento(t: &str) -> String {
    let de = "áàâãäéèêëíìîïóòôõöúùûüç";
    let para = "aaaaaeeeeiiiiooooouuuuc";
    // acento em dois caracteres (macOS): a marca some
    t.to_lowercase()
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| de.chars().position(|d| d == c).and_then(|i| para.chars().nth(i)).unwrap_or(c))
        .collect()
}

fn palavras(t: &str) -> Vec<String> {
    sem_acento(&t.to_lowercase()).split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).map(String::from).collect()
}

/// De 0 a 1: as palavras em comum, na ordem.
fn semelhanca(a: &[String], b: &[String]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut linha = vec![0usize; b.len() + 1];
    for x in a {
        let mut diagonal = 0;
        for (j, y) in b.iter().enumerate() {
            let acima = linha[j + 1];
            linha[j + 1] = if x == y { diagonal + 1 } else { acima.max(linha[j]) };
            diagonal = acima;
        }
    }
    2.0 * linha[b.len()] as f32 / (a.len() + b.len()) as f32
}

/// As frases do texto, cada uma com quantas vezes aparece.
fn frases(texto: &str) -> Vec<(Vec<String>, usize)> {
    let mut l: Vec<(Vec<String>, usize)> = Vec::new();
    for f in texto.split(['.', '!', '?', '…']).map(palavras).filter(|f| !f.is_empty()) {
        match l.iter_mut().find(|(x, _)| semelhanca(x, &f) >= 0.8) {
            Some((_, n)) => *n += 1,
            None => l.push((f, 1)),
        }
    }
    l
}

/// Só a mesma frase, mais de duas vezes: o modelo local perde a conta e fala mais uma antes do texto pedido.
pub fn repete_demais(texto: &str) -> bool {
    matches!(frases(texto)[..], [(_, n)] if n > MAX_IGUAIS)
}

/// O texto não parece ser o que se ouve? Um texto maior que o áudio faz o modelo local falar a sobra antes da frase pedida.
/// As repetições não contam: o Whisper se perde nelas.
pub fn texto_difere(texto: &str, ouvido: &str) -> bool {
    let uma_vez = |t: &str| frases(t).into_iter().flat_map(|(f, _)| f).collect::<Vec<_>>();
    let (a, b) = (uma_vez(texto), uma_vez(ouvido));
    if a.is_empty() || b.is_empty() {
        return a.len() != b.len();
    }
    // a sobra no fim é o que vaza; a transcrição pode errar uma palavra ou outra
    let fim_falta = a.len() >= 3 && a[a.len() - 3..].iter().all(|x| !b[b.len().saturating_sub(6)..].contains(x));
    fim_falta || semelhanca(&a, &b) < 0.75
}

fn emocao_da_palavra(p: &str) -> Option<Emocao> {
    Some(match p {
        "neutra" | "neutro" | "neutral" | "normal" | "calma" | "calmo" => Emocao::Neutra,
        "alegre" | "alegria" | "feliz" | "felicidade" | "happy" | "happiness" | "joy" => Emocao::Alegre,
        "sussurro" | "sussurrando" | "sussurrado" | "whisper" => Emocao::Sussurro,
        "raiva" | "bravo" | "brava" | "irritado" | "irritada" | "angry" | "anger" => Emocao::Raiva,
        "medo" | "assustado" | "assustada" | "fear" | "afraid" => Emocao::Medo,
        "triste" | "tristeza" | "sad" | "sadness" => Emocao::Triste,
        "surpresa" | "surpreso" | "surprise" | "surprised" => Emocao::Surpresa,
        _ => return None,
    })
}

/// emoUERJ: `m|w`, 2 dígitos da pessoa, `h|a|s|n`, 2 dígitos da frase.
fn emouerj(nome: &str) -> Option<(String, Emocao)> {
    let b = nome.as_bytes();
    let digitos = |i: usize| b[i].is_ascii_digit() && b[i + 1].is_ascii_digit();
    if b.len() != 6 || !matches!(b[0], b'm' | b'w') || !digitos(1) || !digitos(4) {
        return None;
    }
    let e = match b[3] {
        b'h' => Emocao::Alegre,
        b'a' => Emocao::Raiva,
        b's' => Emocao::Triste,
        b'n' => Emocao::Neutra,
        _ => return None,
    };
    Some((nome[..3].to_string(), e))
}

/// A pessoa (vazio = não dá para saber) e a emoção, pelo nome do arquivo ou da pasta mais próxima. Duas emoções no mesmo
/// nome não dizem nada.
pub fn pelo_nome(caminho: &str) -> (String, Option<Emocao>) {
    let caminho = caminho.replace('\\', "/");
    let mut partes: Vec<&str> = caminho.split('/').filter(|p| !p.is_empty()).collect();
    let arquivo = partes.pop().unwrap_or_default();
    let nome = sem_acento(arquivo.rsplit_once('.').map_or(arquivo, |(n, _)| n));
    if let Some((pessoa, e)) = emouerj(&nome) {
        return (pessoa, Some(e));
    }
    let da_parte = |p: &str| {
        let p = sem_acento(p);
        let achadas: BTreeSet<Emocao> = p.split(|c: char| !c.is_alphabetic()).filter_map(emocao_da_palavra).collect();
        (achadas.len() == 1).then(|| achadas.into_iter().next()).flatten()
    };
    let emocao = std::iter::once(nome.as_str()).chain(partes.iter().rev().copied()).find_map(da_parte);
    // a pasta mais próxima que não é uma emoção: a da pessoa, nos pacotes com uma pasta por pessoa
    let pessoa = partes.iter().rev().find(|p| da_parte(p).is_none()).map(|p| p.trim().to_string()).unwrap_or_default();
    (pessoa, emocao)
}

// ─── o som ───────────────────────────────────────────────────────────────────────────────────────

/// Um WAV em mono. Aceita também PCM de 24 e 32 bits, comuns em gravadores.
fn ler(wav: &[u8]) -> Result<(u32, Vec<f32>), String> {
    match em_16_bits(wav) {
        Some(w) => ler_wav_mono(&w),
        None => ler_wav_mono(wav),
    }
}

/// `Some` só para PCM inteiro de 24 ou 32 bits.
fn em_16_bits(b: &[u8]) -> Option<Vec<u8>> {
    let u16_em = |i: usize| Some(u16::from_le_bytes(b.get(i..i.checked_add(2)?)?.try_into().ok()?));
    let u32_em = |i: usize| Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?));
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut i, mut formato) = (12usize, None);
    loop {
        let (id, n, corpo) = (b.get(i..i + 4)?, u32_em(i + 4)? as usize, i + 8);
        if id == b"fmt " {
            let tipo = match u16_em(corpo)? {
                0xFFFE => u16_em(corpo + 24)?, // o tipo de verdade, no começo do GUID
                t => t,
            };
            let bits = u16_em(corpo + 14)?;
            if tipo != 1 || !matches!(bits, 24 | 32) {
                return None;
            }
            let (canais, taxa) = (u16_em(corpo + 2)?, u32_em(corpo + 4)?);
            if !(1..=8).contains(&canais) || !(8_000..=192_000).contains(&taxa) {
                return None;
            }
            formato = Some((canais, taxa, bits as usize / 8));
        } else if id == b"data" {
            let (canais, taxa, largura) = formato?;
            let dados = &b[corpo..corpo.saturating_add(n).min(b.len())];
            let pcm: Vec<u8> = dados.chunks_exact(largura).flat_map(|a| [a[largura - 2], a[largura - 1]]).collect();
            let mut w = super::wav(taxa, &pcm);
            w[22..24].copy_from_slice(&canais.to_le_bytes());
            w[28..32].copy_from_slice(&(taxa * 2 * u32::from(canais)).to_le_bytes());
            w[32..34].copy_from_slice(&(canais * 2).to_le_bytes());
            return Some(w);
        }
        i = corpo.checked_add(n)?.checked_add(n & 1)?;
    }
}

fn em_wav(taxa: u32, x: &[f32]) -> Vec<u8> {
    let pcm: Vec<u8> = x.iter().flat_map(|a| ((a.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
    super::wav(taxa, &pcm)
}

fn db(v: f32) -> f32 {
    20.0 * v.max(1e-6).log10()
}

/// O volume (dBFS) de cada 20 ms.
fn quadros(taxa: u32, x: &[f32]) -> Vec<f32> {
    x.chunks((taxa / 50).max(1) as usize).map(|q| db((q.iter().map(|v| v * v).sum::<f32>() / q.len() as f32).sqrt())).collect()
}

/// O volume abaixo do qual está a parte `p` (0 a 1) dos quadros.
fn percentil(q: &[f32], p: f32) -> f32 {
    let mut o = q.to_vec();
    o.sort_by(f32::total_cmp);
    o.get(((o.len().saturating_sub(1)) as f32 * p) as usize).copied().unwrap_or(-120.0)
}

/// Sem o silêncio das pontas (deixa 0,1 s de cada lado).
fn aparar(taxa: u32, x: &[f32]) -> &[f32] {
    let q = quadros(taxa, x);
    // com ruído de fundo, o silêncio é o próprio ruído
    let (fala, fundo) = (percentil(&q, 0.95), percentil(&q, 0.05));
    let limiar = (fala - 35.0).max((fundo + 6.0).min(fala - 20.0)).max(-55.0);
    let Some(ini) = q.iter().position(|v| *v > limiar) else { return &[] };
    let fim = q.iter().rposition(|v| *v > limiar).unwrap_or(ini) + 1;
    let n = (taxa / 50).max(1) as usize;
    &x[ini.saturating_sub(5) * n..((fim + 5) * n).min(x.len())]
}

/// A fala a -20 dBFS, sem estourar, com as pontas suavizadas.
fn nivelar(taxa: u32, x: &[f32]) -> Vec<f32> {
    let q = quadros(taxa, x);
    let fala: Vec<f32> = { let l = percentil(&q, 0.95) - 25.0; q.into_iter().filter(|v| *v > l).collect() };
    let media = 10.0 * (fala.iter().map(|v| 10f32.powf(v / 10.0)).sum::<f32>() / fala.len().max(1) as f32).max(1e-12).log10();
    let pico = x.iter().fold(0f32, |m, v| m.max(v.abs())).max(1e-6);
    let ganho = 10f32.powf((-20.0 - media) / 20.0).min(0.9 / pico);
    let borda = (taxa / 200).max(1) as usize;
    let n = x.len();
    x.iter().enumerate().map(|(i, v)| v * ganho * (i.min(n - 1 - i) as f32 / borda as f32).min(1.0)).collect()
}

/// Uma frase maior que o teto termina na maior pausa entre o alvo e o teto.
fn cortar(taxa: u32, x: &[f32]) -> &[f32] {
    let n = |s: f64| (s * f64::from(taxa)) as usize;
    if x.len() <= n(TETO) {
        return x;
    }
    let q = quadros(taxa, &x[n(ALVO)..n(TETO)]);
    // a pausa: 0,2 s seguidos com o menor volume
    let onde = q.windows(10).enumerate().min_by(|a, b| a.1.iter().sum::<f32>().total_cmp(&b.1.iter().sum::<f32>())).map_or(0, |(i, _)| i + 5);
    &x[..n(ALVO) + onde * (taxa / 50) as usize]
}

/// Problemas que pioram a imitação. Não dá para saber daqui se há mais de uma pessoa falando.
fn avisos(taxa: u32, x: &[f32]) -> Vec<String> {
    let mut a = Vec::new();
    // três amostras seguidas no máximo: a onda foi cortada
    let estouros = x.windows(3).filter(|w| w.iter().all(|v| v.abs() >= 0.985)).count();
    if estouros > 2 {
        a.push("estourado: grave mais longe ou com o volume menor".into());
    }
    let q = quadros(taxa, x);
    if percentil(&q, 0.9) < -45.0 {
        a.push("muito baixo".into());
    }
    if percentil(&q, 0.9) - percentil(&q, 0.05) < 20.0 {
        a.push("ruído de fundo, eco ou música".into());
    }
    if taxa < 16_000 {
        a.push("som de telefone: grave em 44,1 ou 48 kHz".into());
    }
    a
}

/// Muda a taxa por sinc com janela (gravações da mesma pessoa em taxas diferentes).
fn na_taxa(x: Vec<f32>, de: u32, para: u32) -> Vec<f32> {
    if de == para { x } else { crate::fala::reamostrar(&x, de, para) }
}

/// Uma gravação pronta para entrar na montagem.
struct Parte<'a> {
    g: &'a Gravacao,
    taxa: u32,
    som: Vec<f32>,
    inteira: bool,
    texto: String,
    palavras: Vec<String>,
    ouvido: String,
}

/// A ordem em que as gravações entram: uma de cada frase, depois a segunda de cada. Frases diferentes também trazem
/// entonações diferentes (uma pergunta, por exemplo).
fn misturar(partes: &[Parte]) -> Vec<usize> {
    let mut grupos: Vec<Vec<usize>> = Vec::new();
    for (i, p) in partes.iter().enumerate() {
        // sem texto não dá para saber o que é dito: só entra se nenhuma tiver
        if p.palavras.is_empty() && partes.iter().any(|p| !p.palavras.is_empty()) {
            continue;
        }
        match grupos.iter_mut().find(|g| g.iter().any(|j| semelhanca(&p.palavras, &partes[*j].palavras) >= 0.5)) {
            Some(g) => g.push(i),
            None => grupos.push(vec![i]),
        }
    }
    for g in &mut grupos {
        // a transcrição que mais concorda com as outras da mesma frase primeiro: a que errou destoa
        let acordo = |i: usize| (g.iter().map(|j| semelhanca(&partes[i].palavras, &partes[*j].palavras)).sum::<f32>() * 100.0) as i32;
        let mut o: Vec<_> = g.iter().map(|i| (partes[*i].g.avisos.len(), -acordo(*i), *i)).collect();
        o.sort_unstable();
        *g = o.into_iter().map(|(_, _, i)| i).collect();
    }
    (0..MAX_IGUAIS).flat_map(|v| grupos.iter().filter_map(move |g| g.get(v).copied())).collect()
}

// ─── a importação ────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Serialize)]
pub struct Gravacao {
    pub id: usize,
    pub nome: String,
    pub pessoa: String,
    /// `None` = a pessoa que importa escolhe
    pub emocao: Option<Emocao>,
    pub segundos: f64,
    pub avisos: Vec<String>,
    /// o que é dito, quando já se sabe (o roteiro lido na tela)
    pub texto: String,
    /// o que o Whisper já ouviu nela: montar de novo não repete a espera
    #[serde(skip)]
    pub ouvido: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Recusado {
    pub nome: String,
    pub motivo: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Montagem {
    pub emocao: Emocao,
    pub segundos: f64,
    /// as gravações usadas
    pub de: Vec<usize>,
    /// para conferir e corrigir: um texto diferente do que é dito piora a voz
    pub texto: String,
    /// o que o Whisper ouviu, quando é diferente do texto que veio com a gravação
    pub ouvido: String,
    pub avisos: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Importacao {
    pub gravacoes: Vec<Gravacao>,
    pub recusados: Vec<Recusado>,
    /// os que não couberam em `recusados`
    pub mais_recusados: usize,
    pub montagens: Vec<Montagem>,
    #[serde(skip)]
    bytes: u64,
    #[serde(skip)]
    proximo: usize,
    /// a pasta das vozes de onde veio, e os arquivos dela (para não oferecer de novo)
    pub pasta: String,
    #[serde(skip)]
    da_pasta: Vec<String>,
}

/// O que a pessoa escolheu na tela.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Escolha {
    pub pessoa: String,
    /// gravação → emoção; vazio = não usar. As que faltam ficam com a do nome
    pub emocoes: BTreeMap<usize, String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Salvar {
    /// a voz que recebe; vazio = cria uma com `nome`
    pub voz: String,
    pub nome: String,
    pub idioma: String,
    /// da voz nova
    pub genero: Option<super::vozes::Genero>,
    pub faixa: Option<super::vozes::Faixa>,
    /// emoção → o que é dito, conferido; as que faltam não são salvas
    pub textos: BTreeMap<String, String>,
    pub origem: String,
    pub licenca: String,
    pub autorizada: bool,
    /// sintética ou inventada, ou de alguém real; ausente = a pessoa não disse
    pub sintetica: Option<bool>,
}

/// Uma pasta em `dados\vozes` com áudios que a pessoa colou e ainda não importou.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Pendente {
    pub pasta: String,
    /// a voz dona da pasta, se é a de uma
    pub voz: String,
    pub arquivos: usize,
}

/// Uma importação por vez.
pub struct Importador {
    /// `dados\vozes`
    vozes: PathBuf,
    trabalho: PathBuf,
    limites: Limites,
    estado: Mutex<Importacao>,
}

fn extensao(nome: &str) -> String {
    nome.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

fn e_audio(nome: &str) -> bool {
    matches!(extensao(nome).as_str(), "wav" | "flac" | "mp3" | "ogg" | "opus" | "m4a" | "aac" | "wma")
}

/// Lixo que os sistemas põem nos pacotes.
fn escondido(nome: &str) -> bool {
    nome.split(['/', '\\']).any(|p| p.starts_with('.') || p == "__MACOSX")
}

/// Um caminho de dentro do zip que não sai de onde está.
fn caminho_seguro(nome: &str) -> bool {
    let n = nome.replace('\\', "/");
    !n.starts_with('/') && !n.contains(':') && !n.contains('\0') && n.split('/').all(|p| p != "..")
}

impl Importador {
    pub fn abrir(dados: &Path) -> Self {
        Self::com_limites(dados, LIMITES)
    }

    pub fn com_limites(dados: &Path, limites: Limites) -> Self {
        let i = Self { vozes: dados.join("vozes"), trabalho: dados.join("importar-voz"), limites, estado: Mutex::default() };
        // o que sobrou de uma importação interrompida
        let _ = std::fs::remove_dir_all(&i.trabalho);
        i
    }

    pub fn estado(&self) -> Importacao {
        self.estado.lock().unwrap().clone()
    }

    pub fn limpar(&self) {
        let mut e = self.estado.lock().unwrap();
        *e = Importacao::default();
        let _ = std::fs::remove_dir_all(&self.trabalho);
    }

    fn gravacao(&self, id: usize) -> PathBuf {
        self.trabalho.join(format!("{id}.wav"))
    }

    fn montagem(&self, e: Emocao) -> PathBuf {
        self.trabalho.join(format!("{}.wav", e.nome()))
    }

    pub fn audio_da_gravacao(&self, id: usize) -> Option<PathBuf> {
        self.estado.lock().unwrap().gravacoes.iter().any(|g| g.id == id).then(|| self.gravacao(id))
    }

    pub fn audio_da_montagem(&self, emocao: &str) -> Option<PathBuf> {
        let e = Emocao::ler(emocao).ok()?;
        self.estado.lock().unwrap().montagens.iter().any(|m| m.emocao == e).then(|| self.montagem(e))
    }

    /// Um arquivo escolhido na tela: WAV ou zip. `texto`: o que é dito, se já se sabe.
    pub fn receber(&self, nome: &str, dados: &[u8], texto: &str) -> Result<Importacao, String> {
        let mut e = self.estado.lock().unwrap();
        if extensao(nome) == "zip" || dados.starts_with(b"PK\x03\x04") {
            self.abrir_zip(&mut e, dados)?;
        } else {
            self.juntar(&mut e, nome, dados, texto);
        }
        Ok(e.clone())
    }

    /// Os áudios colados numa pasta de `dados\vozes`, ou nas subpastas dela. Só lê.
    pub fn da_pasta(&self, pasta: &str) -> Result<Importacao, String> {
        let raiz = std::fs::read_dir(&self.vozes)
            .into_iter()
            .flatten()
            .flatten()
            .find(|x| x.file_name().to_string_lossy() == pasta && x.file_type().is_ok_and(|t| t.is_dir()))
            .ok_or("esta pasta não existe")?
            .path();
        let soltos = self.soltos(&raiz);
        let mut e = self.estado.lock().unwrap();
        *e = Importacao { pasta: pasta.into(), ..Default::default() };
        let _ = std::fs::remove_dir_all(&self.trabalho);
        for (nome, bytes) in soltos {
            let caminho = raiz.join(&nome);
            if extensao(&nome) == "wav" && bytes > self.limites.bytes_por_arquivo {
                recusar(&mut e, &nome, "grande demais");
            } else if extensao(&nome) == "zip" {
                let r = if bytes > MAX_ENVIO as u64 { Err("grande demais".to_string()) } else { std::fs::read(&caminho).map_err(|x| x.to_string()) };
                if let Err(m) = r.and_then(|b| self.abrir_zip(&mut e, &b)) {
                    recusar(&mut e, &nome, &m);
                }
            } else {
                match std::fs::read(&caminho) {
                    // a pasta de fora é o nome da voz, não o de uma pessoa do pacote
                    Ok(b) => self.juntar(&mut e, &nome, &b, ""),
                    Err(x) => recusar(&mut e, &nome, &x.to_string()),
                }
            }
            e.da_pasta.push(marca(pasta, &nome, bytes));
        }
        Ok(e.clone())
    }

    /// Guarda uma gravação, ou diz por que não.
    fn juntar(&self, e: &mut Importacao, nome: &str, dados: &[u8], texto: &str) {
        let r = (|| {
            if e.gravacoes.len() >= self.limites.arquivos {
                return Err(format!("passou de {} gravações", self.limites.arquivos));
            }
            if dados.len() as u64 > self.limites.bytes_por_arquivo {
                return Err("grande demais".into());
            }
            if e.bytes + dados.len() as u64 > self.limites.bytes {
                return Err("o total passou do limite".into());
            }
            if extensao(nome) != "wav" {
                return Err("só WAV entra por pasta ou zip: converta este arquivo, ou solte-o sozinho na tela".into());
            }
            let (taxa, x) = ler(dados).map_err(|_| "WAV inválido: use PCM de 16, 24 ou 32 bits, de 8 a 192 kHz".to_string())?;
            let segundos = x.len() as f64 / f64::from(taxa);
            if segundos > self.limites.segundos_por_arquivo {
                return Err(format!("longo demais (até {:.0} min)", self.limites.segundos_por_arquivo / 60.0));
            }
            let x = aparar(taxa, &x);
            if x.len() < taxa as usize / 2 {
                return Err("sem fala, ou curto demais".into());
            }
            std::fs::create_dir_all(&self.trabalho).and_then(|()| std::fs::write(self.gravacao(e.proximo), em_wav(taxa, x))).map_err(|x| format!("não deu para guardar: {x}"))?;
            Ok((x.len() as f64 / f64::from(taxa), avisos(taxa, x)))
        })();
        match r {
            Ok((segundos, avisos)) => {
                let (pessoa, emocao) = pelo_nome(nome);
                e.gravacoes.push(Gravacao { id: e.proximo, nome: nome.replace('\\', "/"), pessoa, emocao, segundos, avisos, texto: texto.trim().into(), ouvido: None });
                e.proximo += 1;
                e.bytes += dados.len() as u64;
                e.montagens.clear();
            }
            Err(m) => recusar(e, nome, &m),
        }
    }

    fn abrir_zip(&self, e: &mut Importacao, dados: &[u8]) -> Result<(), String> {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(dados)).map_err(|x| format!("o zip está estragado: {x}"))?;
        if z.len() > self.limites.itens_do_zip {
            return Err(format!("o zip tem itens demais (até {})", self.limites.itens_do_zip));
        }
        for i in 0..z.len() {
            let mut a = match z.by_index(i) {
                Ok(a) => a,
                Err(x) => {
                    recusar(e, &format!("item {}", i + 1), &x.to_string());
                    continue;
                }
            };
            let Ok(nome) = a.name().map(|n| n.into_owned()) else {
                recusar(e, &format!("item {}", i + 1), "nome ilegível");
                continue;
            };
            // o nome só serve para a tela: o arquivo é gravado com um nosso. Mesmo assim, um zip assim é suspeito
            if !caminho_seguro(&nome) {
                recusar(e, &nome, "caminho que sai do zip");
                continue;
            }
            if a.is_dir() || escondido(&nome) || !e_audio(&nome) {
                continue;
            }
            if a.is_symlink() || !a.is_file() {
                recusar(e, &nome, "é um link, não um arquivo");
                continue;
            }
            if e.gravacoes.len() >= self.limites.arquivos {
                return Err(format!("o zip tem gravações demais: entraram as primeiras {}", self.limites.arquivos));
            }
            if extensao(&nome) != "wav" {
                self.juntar(e, &nome, &[], "");
                continue;
            }
            // o tamanho declarado pode mentir: quem manda é o que sai
            let sobra = self.limites.bytes.saturating_sub(e.bytes);
            let max = self.limites.bytes_por_arquivo.min(sobra);
            let mut b = Vec::new();
            match a.by_ref().take(max + 1).read_to_end(&mut b) {
                Err(x) => recusar(e, &nome, &x.to_string()),
                Ok(_) if b.len() as u64 > max && max == sobra => return Err(format!("o zip descompactado passa de {}", crate::sistema::humano(self.limites.bytes))),
                Ok(_) => self.juntar(e, &nome, &b, ""),
            }
        }
        Ok(())
    }

    /// Uma montagem por emoção, com gravações de uma pessoa só. `transcrever` recebe um WAV; `None` = sem o Whisper.
    pub fn montar(&self, escolha: &Escolha, transcrever: &dyn Fn(Vec<u8>) -> Option<String>) -> Result<Importacao, String> {
        let gravacoes = self.estado.lock().unwrap().gravacoes.clone();
        let mut por_emocao: BTreeMap<Emocao, Vec<&Gravacao>> = BTreeMap::new();
        let mut pessoas = BTreeSet::new();
        for g in &gravacoes {
            let emocao = match escolha.emocoes.get(&g.id).map(String::as_str) {
                Some("") => continue,
                Some(e) => Some(Emocao::ler(e)?),
                None => g.emocao,
            };
            pessoas.insert(g.pessoa.as_str());
            if let Some(e) = emocao.filter(|_| g.pessoa == escolha.pessoa) {
                por_emocao.entry(e).or_default().push(g);
            }
        }
        if por_emocao.is_empty() {
            return Err(if pessoas.len() > 1 { "escolha de quem é a voz" } else { "diga a emoção de pelo menos uma gravação" }.into());
        }
        let mut montagens = Vec::new();
        let mut ouvidas: BTreeMap<usize, String> = BTreeMap::new();
        for (emocao, mut l) in por_emocao {
            // as sem problema primeiro; no empate, a ordem em que vieram
            l.sort_by_key(|g| (g.avisos.len(), g.id));
            // cada gravação é ouvida sozinha: com várias juntas, o Whisper se perde nas frases repetidas
            let mut partes = Vec::new();
            // espalhadas pela lista: os pacotes costumam vir agrupados por frase
            let n = l.len();
            for g in l.into_iter().enumerate().filter(|(i, _)| n <= CANDIDATAS || i * CANDIDATAS / n != (i + 1) * CANDIDATAS / n).map(|(_, g)| g) {
                let (taxa, x) = ler(&std::fs::read(self.gravacao(g.id)).map_err(|x| format!("não deu para ler {}: {x}", g.nome))?)?;
                let som = cortar(taxa, &x);
                let inteira = som.len() == x.len();
                let ouvido = match &g.ouvido {
                    Some(o) => o.clone(),
                    None => transcrever(em_wav(taxa, som)).unwrap_or_default().trim().to_string(),
                };
                if !ouvido.is_empty() {
                    ouvidas.insert(g.id, ouvido.clone());
                }
                let mut texto = if inteira && !g.texto.is_empty() { g.texto.clone() } else { ouvido.clone() };
                if texto.ends_with(|c: char| c.is_alphanumeric()) {
                    texto.push('.');
                }
                partes.push(Parte { g, taxa, som: som.to_vec(), inteira, palavras: palavras(&texto), texto, ouvido });
            }
            let ordem = misturar(&partes);
            let (mut taxa, mut som, mut de) = (0, Vec::new(), Vec::<&Parte>::new());
            for p in ordem.iter().map(|i| &partes[*i]) {
                if som.is_empty() {
                    taxa = p.taxa;
                }
                let n = |s: f64| (s * f64::from(taxa)) as usize;
                let x = na_taxa(p.som.clone(), p.taxa, taxa);
                if som.is_empty() {
                    som = nivelar(taxa, &x);
                } else if som.len() + n(PAUSA) + x.len() <= n(TETO) {
                    som.extend(std::iter::repeat_n(0.0, n(PAUSA)));
                    som.extend(nivelar(taxa, &x));
                } else {
                    continue;
                }
                de.push(p);
                if som.len() >= n(ALVO) {
                    break;
                }
            }
            let segundos = som.len() as f64 / f64::from(taxa.max(1));
            let mut av: Vec<String> = de.iter().flat_map(|p| p.g.avisos.clone()).collect::<BTreeSet<_>>().into_iter().collect();
            if segundos < CURTO {
                av.insert(0, format!("curto: {segundos:.1} s, e o melhor é de 8 a 12 s").replace('.', ","));
            }
            if ordem.len() < partes.len() && ordem.len() == de.len() && segundos < ALVO {
                av.insert(0, "as gravações repetem a mesma frase, e só duas entraram: grave frases diferentes".into());
            }
            if de.iter().any(|p| !p.inteira) {
                av.insert(0, format!("passou de {TETO:.0} s e foi cortada em {segundos:.1} s: o texto precisa terminar onde o áudio termina").replace('.', ","));
            }
            std::fs::write(self.montagem(emocao), em_wav(taxa, &som)).map_err(|x| format!("não deu para guardar: {x}"))?;
            // um texto pela metade é pior que nenhum: a pessoa escreve
            let juntar = |f: &dyn for<'x> Fn(&'x Parte) -> &'x str| if de.iter().any(|p| f(p).is_empty()) { String::new() } else { de.iter().map(|p| f(p)).collect::<Vec<_>>().join(" ") };
            let (texto, mut ouvido) = (juntar(&|p| &p.texto), juntar(&|p| &p.ouvido));
            if de.iter().any(|p| !p.ouvido.is_empty() && texto_difere(&p.texto, &p.ouvido)) {
                av.insert(0, "o texto não parece ser o que se ouve".into());
            } else {
                ouvido.clear();
            }
            montagens.push(Montagem { emocao, segundos, de: de.iter().map(|p| p.g.id).collect(), texto, ouvido, avisos: av });
        }
        let mut e = self.estado.lock().unwrap();
        if e.gravacoes.len() != gravacoes.len() {
            return Err("as gravações mudaram: monte de novo".into());
        }
        for g in &mut e.gravacoes {
            if let Some(o) = ouvidas.remove(&g.id) {
                g.ouvido = Some(o);
            }
        }
        e.montagens = montagens;
        Ok(e.clone())
    }

    /// Grava as montagens conferidas na voz (ou numa nova) e termina a importação. Se alguma falhar, nenhuma fica.
    pub fn salvar(&self, vozes: &Vozes, s: &Salvar) -> Result<Voz, String> {
        if !s.autorizada {
            return Err("confirme que a voz é sua ou que você tem a autorização da pessoa".into());
        }
        let montagens = self.estado.lock().unwrap().montagens.clone();
        let mut prontas = Vec::new();
        for (emocao, texto) in &s.textos {
            let e = Emocao::ler(emocao)?;
            if !montagens.iter().any(|m| m.emocao == e) {
                return Err(format!("não há gravação montada de {emocao}"));
            }
            if texto.trim().is_empty() {
                return Err(format!("escreva o que é dito na gravação de {emocao}"));
            }
            let wav = std::fs::read(self.montagem(e)).map_err(|x| format!("não deu para ler a gravação de {emocao}: {x}"))?;
            prontas.push((wav, NovaReferencia { emocao: e.nome().into(), transcricao: texto.clone(), origem: s.origem.clone(), licenca: s.licenca.clone(), autorizada: true, sintetica: s.sintetica }));
        }
        if prontas.is_empty() {
            return Err("nenhuma gravação escolhida".into());
        }
        let nova = s.voz.is_empty();
        let id = if nova {
            let idioma = if s.idioma.is_empty() { "pt-BR".into() } else { s.idioma.clone() };
            vozes.gravar(super::vozes::Rascunho { nome: s.nome.clone(), idioma, genero: s.genero, faixa: s.faixa, ..Default::default() })?.id
        } else {
            s.voz.clone()
        };
        let mut feitas: Vec<String> = Vec::new();
        for (wav, n) in &prontas {
            match vozes.guardar_referencia(&id, wav, n) {
                Ok(v) => feitas.extend(v.referencias[&Emocao::ler(&n.emocao)?].last().map(|r| r.id.clone())),
                Err(x) => {
                    if nova {
                        let _ = vozes.apagar(&id);
                    } else {
                        feitas.iter().for_each(|r| { let _ = vozes.apagar_referencia(&id, r); });
                    }
                    return Err(x);
                }
            }
        }
        self.lembrar_importados();
        self.limpar();
        vozes.achar(&id).ok_or_else(|| "a voz sumiu".into())
    }

    // ─── a pasta das vozes ───────────────────────────────────────────────────────────────────────

    pub fn pasta(&self) -> Result<PathBuf, String> {
        std::fs::create_dir_all(&self.vozes).map_err(|e| format!("não deu para criar a pasta: {e}"))?;
        Ok(self.vozes.clone())
    }

    /// As pastas com áudio colado e ainda não importado.
    pub fn pendentes(&self, vozes: &Vozes) -> Vec<Pendente> {
        let feitos = self.importados();
        let mut l: Vec<Pendente> = std::fs::read_dir(&self.vozes)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|x| x.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|x| {
                let pasta = x.file_name().into_string().ok()?;
                let arquivos = self.soltos(&x.path()).into_iter().filter(|(n, b)| !feitos.contains(&marca(&pasta, n, *b))).count();
                (arquivos > 0).then(|| Pendente { voz: vozes.achar(&pasta).map(|v| v.id).unwrap_or_default(), pasta, arquivos })
            })
            .collect();
        l.sort_by(|a, b| a.pasta.cmp(&b.pasta));
        l
    }

    /// Os áudios de uma pasta que não são referências já guardadas: caminho dentro dela e tamanho. Não segue links.
    fn soltos(&self, raiz: &Path) -> Vec<(String, u64)> {
        let nossos: BTreeSet<String> = std::fs::read(raiz.join("voz.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Voz>(&b).ok())
            .map(|v| v.referencias.iter().flat_map(|(e, l)| l.iter().map(|r| super::vozes::nome_do_arquivo(*e, &r.id))).collect())
            .unwrap_or_default();
        let (mut achados, mut fila) = (Vec::new(), vec![(raiz.to_path_buf(), String::new(), 0)]);
        while let Some((pasta, prefixo, fundo)) = fila.pop() {
            for x in std::fs::read_dir(&pasta).into_iter().flatten().flatten() {
                let (Ok(tipo), Ok(nome)) = (x.file_type(), x.file_name().into_string()) else { continue };
                let dentro = format!("{prefixo}{nome}");
                if escondido(&nome) || achados.len() >= self.limites.arquivos {
                    continue;
                }
                if tipo.is_dir() && fundo < 4 {
                    fila.push((x.path(), format!("{dentro}/"), fundo + 1));
                } else if tipo.is_file() && (e_audio(&nome) || extensao(&nome) == "zip") && !nossos.contains(&dentro) {
                    achados.push((dentro, x.metadata().map(|m| m.len()).unwrap_or(0)));
                }
            }
        }
        achados.sort();
        achados
    }

    fn arquivo_de_importados(&self) -> PathBuf {
        self.vozes.join("importados.json")
    }

    fn importados(&self) -> BTreeSet<String> {
        std::fs::read(self.arquivo_de_importados()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Os originais ficam onde estão; só não são oferecidos de novo.
    fn lembrar_importados(&self) {
        let novos = self.estado.lock().unwrap().da_pasta.clone();
        if !novos.is_empty() {
            let mut l = self.importados();
            l.extend(novos);
            let _ = std::fs::write(self.arquivo_de_importados(), serde_json::to_vec_pretty(&l).unwrap_or_default());
        }
    }
}

/// O mesmo nome com outro tamanho é outra gravação.
fn marca(pasta: &str, nome: &str, bytes: u64) -> String {
    format!("{pasta}/{nome}#{bytes}")
}

fn recusar(e: &mut Importacao, nome: &str, motivo: &str) {
    if e.recusados.len() < MAX_RECUSADOS {
        e.recusados.push(Recusado { nome: nome.chars().take(200).collect(), motivo: motivo.into() });
    } else {
        e.mais_recusados += 1;
    }
}

#[cfg(test)]
#[path = "importar_testes.rs"]
mod testes;
