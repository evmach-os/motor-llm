//! Os modelos que a pessoa adicionou, do Hugging Face ou apontando arquivos dela (`dados\cadastro.json`). Cada função junta
//! os seus aos do catálogo fixo; quem lê e confere um modelo antes de ele entrar é `leitura.rs`.
//!
//! O que é apontado é DA PESSOA: o motor lê, nunca copia, muda ou apaga. Todo apagar do motor passa por [`apagar_arquivo`] ou
//! [`apagar_pasta`], que recusam um caminho apontado, o que está dentro dele e qualquer pasta que o contenha.

pub mod cabecalho;
pub mod leitura;
mod operacoes;
pub use operacoes::{Ajustes, NovoModelo};
#[cfg(test)]
mod testes;
pub mod whisper;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origem {
    #[default]
    Huggingface,
    /// apontado: os arquivos são da pessoa
    Local,
}

impl Origem {
    pub fn nome(self) -> &'static str {
        match self {
            Origem::Huggingface => "huggingface",
            Origem::Local => "local",
        }
    }
}

/// Um arquivo do modelo.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Parte {
    /// "pesos", "leitor de texto", "VAE"…
    pub papel: String,
    pub nome: String,
    /// só nos apontados: o caminho inteiro
    pub caminho: String,
    pub url: String,
    pub bytes: u64,
    /// vazio = o Hugging Face não publica o deste arquivo
    pub sha256: String,
    /// "q8", "q6", "bf16"…; vazio = o nome não diz
    pub formato: String,
    /// é do modelo do catálogo em que este se apoia
    pub do_catalogo: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Adicionado {
    pub id: String,
    pub nome: String,
    /// a principal, como em `config::FUNCOES`
    pub funcao: String,
    pub origem: Origem,
    pub repositorio: String,
    /// o commit conferido: o download traz exatamente este
    pub versao: String,
    /// só nos apontados: a pasta ou o arquivo
    pub caminho: String,
    pub familia: String,
    /// o modelo do catálogo de onde vêm os ajustes e as outras partes (vazio = nenhum)
    pub base: String,
    /// a primeira é a dos pesos
    pub partes: Vec<Parte>,
    /// os mesmos pesos noutros formatos, para baixar no lugar
    pub variantes: Vec<Parte>,
    pub habilidades: Vec<String>,
    /// o que o motor executa neste modelo: só isto pode ser marcado
    pub possiveis: Vec<String>,
    pub licenca: String,
    pub licenca_url: String,
    /// livre | com_limite | proibido | desconhecido
    pub uso_comercial: String,
    pub contexto: u32,
    /// o do próprio modelo
    pub contexto_max: u32,
    /// o pico estimado
    pub vram: u64,
    pub ram: u64,
    pub adicionado_ms: u64,
    /// o teste de um modelo de texto apontado (nada é escrito na pasta da pessoa)
    pub teste: Option<serde_json::Value>,
}

impl Adicionado {
    pub fn local(&self) -> bool {
        self.origem == Origem::Local
    }

    pub fn uso(&self) -> crate::nivel::Uso {
        crate::nivel::Uso { vram: self.vram, ram: self.ram, medido: false }
    }

    pub fn descricao(&self) -> String {
        match self.origem {
            Origem::Huggingface => format!("Adicionado por você, de {}.", self.repositorio),
            Origem::Local => format!("Adicionado por você. Os arquivos ficam em {}.", self.caminho),
        }
    }

    /// Os caminhos da pessoa.
    fn apontados(&self) -> Vec<PathBuf> {
        if !self.local() {
            return Vec::new();
        }
        let partes = self.partes.iter().map(|p| p.caminho.as_str());
        std::iter::once(self.caminho.as_str()).chain(partes).filter(|c| !c.is_empty()).map(PathBuf::from).collect()
    }

    /// O arquivo que a pessoa apontou sumiu ou mudou?
    pub fn problema(&self) -> Option<String> {
        // o TRELLIS.2 roda pelos links na pasta do motor, que seguem valendo
        if !self.local() || self.familia == "TRELLIS.2" {
            return None;
        }
        if let Some(p) = self.apontados().into_iter().find(|p| !p.exists()) {
            return Some(format!("não achei mais {}: devolva o arquivo ao lugar, ou remova o modelo da lista", p.display()));
        }
        let mudou = |p: &&Parte| Path::new(&p.caminho).metadata().is_ok_and(|m| m.is_file() && m.len() != p.bytes);
        self.partes.iter().find(mudou).map(|p| format!("{} mudou desde que foi adicionado: remova o modelo da lista e adicione de novo", p.caminho))
    }

    /// Onde fica um arquivo dele, a partir da pasta de modelos da função: numa pasta própria, ou no lugar que a pessoa apontou.
    pub fn lugar(&self, p: &Parte) -> String {
        if self.local() { p.caminho.clone() } else { format!("{}/{}", self.id, p.nome) }
    }

    /// A licença em uma linha, para a tela.
    pub fn resumo_da_licenca(&self) -> &'static str {
        match self.uso_comercial.as_str() {
            "livre" => "livre, inclusive para uso comercial",
            "com_limite" => "uso comercial com limites: leia a licença",
            "proibido" => "sem uso comercial",
            _ => "uso comercial a conferir",
        }
    }

    pub fn nome_da_licenca(&self) -> &str {
        if self.licenca.is_empty() { "não informada" } else { &self.licenca }
    }

    /// Só o que o motor executa, sempre com a principal.
    pub fn trocar_habilidades(&mut self, novas: &[String]) -> Result<(), String> {
        if let Some(h) = novas.iter().find(|h| !self.possiveis.contains(h)) {
            return Err(format!("o motor não executa \"{h}\" neste modelo (dá para marcar: {})", self.possiveis.join(", ")));
        }
        let principal = self.possiveis.first().cloned().unwrap_or_default();
        self.habilidades = self.possiveis.iter().filter(|h| **h == principal || novas.contains(h)).cloned().collect();
        Ok(())
    }
}

// ─── todos os cadastros abertos ──────────────────────────────────────────────────────────────────

/// Por arquivo de cadastro: o processo costuma ter um só, mas os testes abrem vários.
static ABERTOS: RwLock<BTreeMap<PathBuf, Vec<Adicionado>>> = RwLock::new(BTreeMap::new());

fn todos() -> Vec<Adicionado> {
    ABERTOS.read().unwrap().values().flatten().cloned().collect()
}

pub fn achar(funcao: &str, id: &str) -> Option<Adicionado> {
    ABERTOS.read().unwrap().values().flatten().find(|a| a.funcao == funcao && a.id == id).cloned()
}

/// Os modelos adicionados de uma função que não estão no catálogo fixo dela. A memória deles fica até o motor fechar: são poucos,
/// e o resto do código guarda referências para sempre, como as do catálogo.
pub struct Extras<T: 'static>(RwLock<Vec<&'static T>>);

impl<T> Extras<T> {
    pub const fn novo() -> Self {
        Self(RwLock::new(Vec::new()))
    }

    pub fn lista(&self) -> Vec<&'static T> {
        self.0.read().unwrap().clone()
    }

    pub fn trocar(&self, novos: Vec<T>) {
        *self.0.write().unwrap() = novos.into_iter().map(|m| &*Box::leak(Box::new(m))).collect();
    }
}

/// Há um apontado nestas funções, fora este? (o programa que os roda ainda é preciso)
pub fn ha_apontado(funcoes: &[&str], fora: &str) -> bool {
    ABERTOS.read().unwrap().values().flatten().any(|a| a.local() && a.id != fora && funcoes.contains(&a.funcao.as_str()))
}

pub fn preso(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}

fn aplicar() {
    let t = todos();
    let da = |f: &str| t.iter().filter(|a| a.funcao == f).cloned().collect::<Vec<_>>();
    crate::fala::trocar_adicionados(&da("transcricao"));
    crate::imagens::modelos::trocar_adicionados(&da("imagem"));
    crate::tresd::modelos::trocar_adicionados(&da("3d"));
    crate::som::modelos::trocar_adicionados(&[da("musica"), da("efeito")].concat());
}

// ─── os modelos de texto apontados ───────────────────────────────────────────────────────────────

/// A pasta de um modelo de texto: a da pessoa, se foi apontada, ou a dele em `pasta_modelos`.
pub fn pasta_de_texto(pasta_modelos: &Path, nome: &str) -> PathBuf {
    achar("texto", nome).filter(Adicionado::local).map_or_else(|| pasta_modelos.join(nome), |a| PathBuf::from(a.caminho))
}

pub fn textos_apontados() -> Vec<Adicionado> {
    todos().into_iter().filter(|a| a.funcao == "texto" && a.local()).collect()
}

/// O cadastro de um modelo de texto, pela pasta dele.
pub fn texto_na_pasta(pasta: &Path) -> Option<Adicionado> {
    let nome = pasta.file_name()?.to_string_lossy().to_string();
    ABERTOS
        .read()
        .unwrap()
        .values()
        .flatten()
        .filter(|a| a.funcao == "texto")
        .find(|a| if a.local() { Path::new(&a.caminho) == pasta } else { a.id == nome })
        .cloned()
}

// ─── apagar sem tocar no que é da pessoa ─────────────────────────────────────────────────────────

/// O caminho de verdade: sem `..`, com as junctions resolvidas e sem o prefixo `\\?\`. O que não existe é resolvido a partir da
/// pasta mais próxima que existe.
pub fn real(p: &Path) -> PathBuf {
    let inteiro = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut resto = Vec::new();
    let mut base = inteiro.as_path();
    loop {
        if let Ok(c) = std::fs::canonicalize(base) {
            let c = resto.iter().rev().fold(c, |c, r: &std::ffi::OsString| c.join(r));
            return sem_prefixo(&c);
        }
        match (base.file_name(), base.parent()) {
            (Some(n), Some(pai)) => {
                resto.push(n.to_os_string());
                base = pai;
            }
            _ => return sem_prefixo(&inteiro),
        }
    }
}

fn sem_prefixo(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\UNC\") {
        Some(r) => PathBuf::from(format!(r"\\{r}")),
        None => s.strip_prefix(r"\\?\").map_or_else(|| p.to_path_buf(), PathBuf::from),
    }
}

/// Para comparar: no Windows, maiúsculas não contam.
fn chave(p: &Path) -> PathBuf {
    let r = real(p);
    if cfg!(windows) { PathBuf::from(r.to_string_lossy().to_lowercase()) } else { r }
}

/// `Err` se apagar `alvo` levaria junto algo que a pessoa apontou.
pub fn proteger(alvo: &Path) -> Result<(), String> {
    let a = chave(alvo);
    for p in todos().iter().flat_map(Adicionado::apontados) {
        let c = chave(&p);
        if c.starts_with(&a) || a.starts_with(&c) {
            return Err(format!(
                "não apaguei {}: um modelo que você adicionou usa {}. Remova esse modelo da lista antes",
                alvo.display(),
                p.display()
            ));
        }
    }
    Ok(())
}

fn apagado(r: std::io::Result<()>, p: &Path) -> Result<(), String> {
    match r {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("não deu para apagar {} ({e}); feche o que estiver usando", p.display()))
        }
        _ => Ok(()),
    }
}

/// Apagar o que já não existe não é erro.
pub fn apagar_arquivo(p: &Path) -> Result<(), String> {
    if p.symlink_metadata().is_err() {
        return Ok(());
    }
    proteger(p)?;
    apagado(std::fs::remove_file(p), p)
}

/// A pasta inteira. Se ela é um link (junction), sai só o link: o que está do outro lado fica.
pub fn apagar_pasta(p: &Path) -> Result<(), String> {
    let Ok(m) = p.symlink_metadata() else { return Ok(()) };
    if m.file_type().is_symlink() {
        return apagado(std::fs::remove_dir(p), p);
    }
    proteger(p)?;
    // o `remove_dir_all` não entra em links: os de dentro saem sem levar o que apontam
    apagado(std::fs::remove_dir_all(p), p)
}

/// Apaga uma pasta que ficou vazia; com algo dentro, ela fica.
pub fn apagar_se_vazia(p: &Path) {
    let _ = std::fs::remove_dir(p);
}

// ─── o caminho na linha de comando ───────────────────────────────────────────────────────────────

/// Os programas filhos (sd-cli, audio.cpp) não abrem nomes com letras fora da página de código do Windows: aí serve o nome
/// curto do Windows, quando o disco o tem.
pub fn caminho_para_programa(p: &Path) -> Result<String, String> {
    let s = p.to_string_lossy().to_string();
    if s.is_ascii() {
        return Ok(s);
    }
    curto(p)
        .filter(|c| c.is_ascii())
        .ok_or_else(|| format!("o programa que roda este modelo não abre caminhos com acento: mova ou renomeie {}", p.display()))
}

#[cfg(windows)]
fn curto(p: &Path) -> Option<String> {
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;
    let mut b = vec![0u16; 1024];
    // SAFETY: caminho terminado em zero e saída local, com o tamanho dela.
    let n = unsafe { GetShortPathNameW(&windows::core::HSTRING::from(p), Some(&mut b)) } as usize;
    (n > 0 && n < b.len()).then(|| String::from_utf16_lossy(&b[..n]))
}

#[cfg(not(windows))]
fn curto(_: &Path) -> Option<String> {
    None
}

/// O argumento de um arquivo de modelo: relativo à pasta da tarefa, ou o caminho inteiro de um apontado.
pub fn argumento(relativo: &str, nome: &str) -> String {
    if Path::new(nome).is_absolute() {
        // conferido ao adicionar
        caminho_para_programa(Path::new(nome)).unwrap_or_else(|_| nome.to_string())
    } else {
        format!("{relativo}{nome}")
    }
}

/// Um nome que serve de id, de pasta e de argumento.
pub fn como_id(nome: &str) -> String {
    let limpo: String = nome.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '-' }).collect();
    let mut s = limpo;
    while s.contains("--") || s.contains("..") {
        s = s.replace("--", "-").replace("..", ".");
    }
    let s: String = s.trim_matches(['-', '.', '_']).chars().take(80).collect();
    if s.is_empty() { "modelo".into() } else { s }
}

// ─── o arquivo ───────────────────────────────────────────────────────────────────────────────────

pub struct Cadastro {
    arquivo: PathBuf,
    itens: Mutex<Vec<Adicionado>>,
}

impl Cadastro {
    /// O aviso: o arquivo não abriu (fica guardado ao lado, e a lista começa vazia).
    pub fn abrir(dados: &Path) -> (Self, Option<String>) {
        let arquivo = dados.join("cadastro.json");
        let (itens, aviso) = match std::fs::read(&arquivo) {
            Err(_) => (Vec::new(), None),
            Ok(b) => match serde_json::from_slice::<Vec<Adicionado>>(&b) {
                Ok(v) => (v, None),
                Err(e) => {
                    let copia = arquivo.with_extension("json.ruim");
                    let _ = std::fs::copy(&arquivo, &copia);
                    (Vec::new(), Some(format!("a lista dos modelos que você adicionou não abriu ({e}); a cópia está em {}", copia.display())))
                }
            },
        };
        let c = Self { arquivo, itens: Mutex::new(itens) };
        c.publicar(&c.itens.lock().unwrap());
        (c, aviso)
    }

    fn publicar(&self, itens: &[Adicionado]) {
        ABERTOS.write().unwrap().insert(self.arquivo.clone(), itens.to_vec());
        aplicar();
    }

    pub fn lista(&self) -> Vec<Adicionado> {
        self.itens.lock().unwrap().clone()
    }

    pub fn achar(&self, funcao: &str, id: &str) -> Option<Adicionado> {
        self.itens.lock().unwrap().iter().find(|a| a.funcao == funcao && a.id == id).cloned()
    }

    /// Muda a lista, grava e só então vale.
    fn mudar(&self, f: impl FnOnce(&mut Vec<Adicionado>) -> Result<(), String>) -> Result<(), String> {
        let mut g = self.itens.lock().unwrap();
        let mut novos = g.clone();
        f(&mut novos)?;
        let tmp = self.arquivo.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&novos).unwrap_or_default())
            .and_then(|()| std::fs::rename(&tmp, &self.arquivo))
            .map_err(|e| format!("não deu para guardar a lista de modelos: {e}"))?;
        self.publicar(&novos);
        *g = novos;
        Ok(())
    }

    pub fn incluir(&self, a: Adicionado) -> Result<(), String> {
        self.mudar(|l| {
            if l.iter().any(|x| x.funcao == a.funcao && x.id == a.id) {
                return Err(format!("já há um modelo chamado {}", a.id));
            }
            if let Some(x) = l.iter().find(|x| mesmo(x, &a)) {
                return Err(format!("este modelo já está na lista, como \"{}\"", x.nome));
            }
            l.push(a);
            Ok(())
        })
    }

    pub fn trocar(&self, a: Adicionado) -> Result<(), String> {
        self.mudar(|l| {
            let x = l.iter_mut().find(|x| x.funcao == a.funcao && x.id == a.id).ok_or("este modelo não está mais na lista")?;
            *x = a;
            Ok(())
        })
    }

    /// Tira da lista. Nenhum arquivo é tocado aqui.
    pub fn excluir(&self, funcao: &str, id: &str) -> Result<(), String> {
        self.mudar(|l| {
            l.retain(|x| !(x.funcao == funcao && x.id == id));
            Ok(())
        })
    }
}

/// O mesmo modelo, adicionado de novo?
fn mesmo(a: &Adicionado, b: &Adicionado) -> bool {
    if a.funcao != b.funcao || a.origem != b.origem {
        return false;
    }
    if a.local() {
        return chave(Path::new(&a.caminho)) == chave(Path::new(&b.caminho));
    }
    let pesos = |x: &Adicionado| x.partes.first().map(|p| p.nome.clone()).unwrap_or_default();
    a.repositorio.eq_ignore_ascii_case(&b.repositorio) && (a.funcao == "texto" || pesos(a) == pesos(b))
}
