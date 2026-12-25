//! Baixa um modelo do Hugging Face para a pasta de modelos: com progresso, retomada (o arquivo parcial
//! continua de onde parou, também depois de fechar o app), nova tentativa quando a conexão cai e cancelamento.
//! Os pesos são conferidos pelo SHA-256 que o Hugging Face publica; um arquivo só ganha o nome final depois disso.
//! Só os arquivos que o motor usa: pesos, config, tokenizador, template e licença. O `origem.json` da pasta
//! guarda de onde veio e se terminou.

use crate::Compartilhado;
use crate::catalogo;
use crate::huggingface::{self, SITE};
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// Quantas vezes tenta de novo quando a conexão cai no meio de um arquivo (continuando do parcial).
const TENTATIVAS: u32 = 6;

#[derive(Clone, Debug, Serialize, Default)]
pub struct Progresso {
    pub repositorio: String,
    /// a pasta do modelo em `dados\modelos`
    pub nome: String,
    pub arquivo: String,
    pub baixados: u64,
    pub total: u64,
    /// calculando o SHA-256 do arquivo que chegou
    pub conferindo: bool,
    pub terminado: bool,
    pub cancelado: bool,
    pub erro: String,
}

#[derive(Default)]
pub struct Downloads {
    ativos: Mutex<HashMap<String, Progresso>>,
    /// pedido de cancelamento de cada download em andamento (a thread confere a cada pedaço lido)
    sinais: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl Downloads {
    pub fn lista(&self) -> Vec<Progresso> {
        self.ativos.lock().unwrap().values().cloned().collect()
    }

    /// Algum download em andamento nesta pasta?
    pub fn baixando(&self, nome: &str) -> bool {
        self.sinais.lock().unwrap().contains_key(nome)
    }

    /// Pede para parar. O que já veio fica (o próximo download continua de onde parou).
    pub fn cancelar(&self, nome: &str) -> bool {
        match self.sinais.lock().unwrap().get(nome) {
            Some(s) => {
                s.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// Tira um download terminado (com erro, cancelado ou concluído) da lista da tela.
    pub fn esquecer(&self, nome: &str) {
        if !self.baixando(nome) {
            self.ativos.lock().unwrap().remove(nome);
        }
    }
}

/// O que baixar e para onde.
pub struct Pedido {
    pub repositorio: String,
    /// a pasta do modelo (`dados\modelos\<nome>`)
    pub pasta: PathBuf,
    /// commit conferido na busca, ou `main`
    pub versao: String,
    pub token: Option<String>,
    /// tamanho esperado dos pesos (para a tela, antes da lista de arquivos chegar)
    pub bytes_download: u64,
}

fn interessa(arquivo: &str) -> bool {
    !arquivo.contains('/')
        && (arquivo.ends_with(".safetensors") || arquivo.ends_with(".json") || arquivo.ends_with(".jinja") || arquivo.ends_with(".txt") || arquivo == "LICENSE")
}

/// Um arquivo do repositório. `sha256`: só dos grandes (LFS); dos pequenos, o Hugging Face não o publica.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NoRepositorio {
    pub nome: String,
    pub bytes: u64,
    pub sha256: Option<String>,
}

fn ler_arvore(v: &serde_json::Value) -> Vec<NoRepositorio> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|x| x["type"] == "file")
        .filter_map(|x| {
            let sha256 = x["lfs"]["oid"].as_str().map(|s| s.trim_start_matches("sha256:").to_ascii_lowercase()).filter(|s| s.len() == 64);
            Some(NoRepositorio { nome: x["path"].as_str()?.to_string(), bytes: x["size"].as_u64().unwrap_or(0), sha256 })
        })
        .collect()
}

/// Todos os arquivos do repositório, com os das pastas (até mil), pela API do Hugging Face.
pub(crate) fn arquivos_do_repositorio(repo: &str, versao: &str, token: Option<&str>) -> Result<Vec<NoRepositorio>, String> {
    arvore(repo, versao, "?recursive=true", token)
}

fn arvore(repo: &str, versao: &str, opcoes: &str, token: Option<&str>) -> Result<Vec<NoRepositorio>, String> {
    let (status, corpo) = huggingface::obter(&format!("{SITE}/api/models/{repo}/tree/{versao}{opcoes}"), token)?;
    match status {
        200 => {}
        401 | 403 => return Err(format!("acesso negado a {repo}: modelo restrito precisa do token do Hugging Face (Configurações) e dos termos aceitos no site")),
        404 => return Err(format!("{repo} não existe no Hugging Face (ou a versão {versao} sumiu)")),
        s => return Err(format!("o Hugging Face respondeu {s} ao listar os arquivos de {repo}")),
    }
    let v: serde_json::Value = serde_json::from_str(&corpo).map_err(|e| e.to_string())?;
    Ok(ler_arvore(&v))
}

/// Os arquivos que o motor usa de um modelo de texto.
fn listar(repo: &str, versao: &str, token: Option<&str>) -> Result<Vec<NoRepositorio>, String> {
    let mut lista = arvore(repo, versao, "", token)?;
    lista.retain(|a| interessa(&a.nome));
    if !lista.iter().any(|a| a.nome.ends_with(".safetensors")) {
        return Err(format!("nenhum peso (.safetensors) em {repo}"));
    }
    Ok(lista)
}

/// Começa a baixar em segundo plano. O progresso vai para o registro (`tipo: download`); terminado sem erro,
/// chama `ao_terminar` com o nome da pasta (o teste do modelo).
pub fn iniciar(comp: Arc<Compartilhado>, downloads: Arc<Downloads>, pedido: Pedido, ao_terminar: impl FnOnce(&str) + Send + 'static) -> Result<(), String> {
    let nome = pedido.pasta.file_name().map(|n| n.to_string_lossy().to_string()).ok_or("pasta do modelo inválida")?;
    let sinal = Arc::new(AtomicBool::new(false));
    {
        let mut sinais = downloads.sinais.lock().unwrap();
        if sinais.contains_key(&nome) {
            return Err(format!("{nome} já está baixando"));
        }
        sinais.insert(nome.clone(), sinal.clone());
    }
    downloads.ativos.lock().unwrap().insert(
        nome.clone(),
        Progresso { repositorio: pedido.repositorio.clone(), nome: nome.clone(), total: pedido.bytes_download, ..Default::default() },
    );
    let r = std::thread::Builder::new().name(format!("baixar {nome}")).spawn({
        let downloads = downloads.clone();
        let nome = nome.clone();
        move || {
            let r = baixar_tudo(&comp, &downloads, &pedido, &nome, &sinal);
            catalogo::esquecer_pasta(&pedido.pasta);
            downloads.sinais.lock().unwrap().remove(&nome);
            let ok = {
                let mut a = downloads.ativos.lock().unwrap();
                let p = a.entry(nome.clone()).or_default();
                p.terminado = true;
                p.cancelado = sinal.load(Ordering::Relaxed);
                if let Err(e) = &r {
                    p.erro = if p.cancelado { "cancelado: o que já veio fica, e baixar de novo continua daqui".into() } else { e.clone() };
                }
                comp.registro.publicar(json!({ "tipo": "download", "modelo": nome, "progresso": p }));
                r.is_ok()
            };
            if ok {
                ao_terminar(&nome);
            }
        }
    });
    if let Err(e) = r {
        downloads.sinais.lock().unwrap().remove(&nome);
        return Err(e.to_string());
    }
    Ok(())
}

fn baixar_tudo(comp: &Compartilhado, downloads: &Downloads, pedido: &Pedido, nome: &str, sinal: &AtomicBool) -> Result<(), String> {
    let pasta = &pedido.pasta;
    std::fs::create_dir_all(pasta).map_err(|e| format!("não deu para criar {}: {e}", pasta.display()))?;
    // marca a pasta como download em andamento (o catálogo não a lista como modelo até terminar)
    catalogo::atualizar_origem(pasta, |o| {
        o.insert("repositorio".into(), json!(pedido.repositorio));
        o.insert("versao".into(), json!(pedido.versao));
        o.insert("completo".into(), json!(false));
        o.insert("bytes_download".into(), json!(pedido.bytes_download));
        o.insert("inicio_ms".into(), json!(crate::registro::agora_ms() as u64));
        o.remove("teste");
    })
    .map_err(|e| format!("não deu para escrever em {}: {e}", pasta.display()))?;
    let token = pedido.token.as_deref();
    let mut arquivos = listar(&pedido.repositorio, &pedido.versao, token)?;
    // com índice, só os pesos que ele cita: a Mistral publica os mesmos pesos também no formato próprio
    // (`consolidated.safetensors`, +7 GB no Ministral 3B) — o motor não usa
    const INDICE: &str = "model.safetensors.index.json";
    if arquivos.iter().any(|a| a.nome == INDICE) {
        let alvo = pasta.join(INDICE);
        baixar_arquivo(&format!("{SITE}/{}/resolve/{}/{INDICE}", pedido.repositorio, pedido.versao), token, &alvo, 0, sinal, |_| {})?;
        let indice: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&alvo).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let usados = motor::pesos::arquivos_do_indice(&indice).map_err(|e| e.to_string())?;
        arquivos.retain(|a| !a.nome.ends_with(".safetensors") || usados.contains(&a.nome));
    }
    let total: u64 = arquivos.iter().map(|a| a.bytes).sum();
    // o que já está aqui, inteiro ou pela metade, não é baixado de novo
    let aqui = |a: &NoRepositorio| {
        let alvo = pasta.join(&a.nome);
        [parcial(&novo(&alvo)), novo(&alvo), parcial(&alvo), alvo].iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).max().unwrap_or(0).min(a.bytes)
    };
    let precisa = total.saturating_sub(arquivos.iter().map(aqui).sum()) + (512 << 20);
    if let Some(livre) = crate::tresd::modelos::espaco_livre(pasta)
        && livre < precisa
    {
        let h = crate::sistema::humano;
        return Err(format!("falta espaço no disco: precisa de {} livres e há {}", h(precisa), h(livre)));
    }
    let mut base = 0u64;
    for NoRepositorio { nome: arquivo, bytes: tamanho, sha256 } in &arquivos {
        let alvo = pasta.join(arquivo);
        if *tamanho > 0 && alvo.metadata().map(|m| m.len() == *tamanho).unwrap_or(false) {
            base += tamanho;
            continue;
        }
        let url = format!("{SITE}/{}/resolve/{}/{arquivo}", pedido.repositorio, pedido.versao);
        let chegou = novo(&alvo);
        // um parcial de uma versão anterior do motor continua valendo
        if parcial(&alvo).exists() && !parcial(&chegou).exists() {
            let _ = std::fs::rename(parcial(&alvo), parcial(&chegou));
        }
        let inteiro = *tamanho > 0 && chegou.metadata().is_ok_and(|m| m.len() == *tamanho);
        let andar = |feitos: u64| {
            let mut a = downloads.ativos.lock().unwrap();
            if let Some(p) = a.get_mut(nome) {
                let antes = p.baixados * 100 / p.total.max(1);
                p.arquivo = arquivo.clone();
                p.baixados = base + feitos;
                p.total = total;
                if p.baixados * 100 / total.max(1) != antes {
                    comp.registro.publicar(json!({ "tipo": "download", "modelo": nome, "progresso": p }));
                }
            }
        };
        if !inteiro {
            baixar_arquivo(&url, token, &chegou, *tamanho, sinal, andar).map_err(|e| format!("{arquivo}: {e}"))?;
        }
        if let Some(esperado) = sha256 {
            let conferindo = |sim: bool| {
                if let Some(p) = downloads.ativos.lock().unwrap().get_mut(nome) {
                    p.conferindo = sim;
                    comp.registro.publicar(json!({ "tipo": "download", "modelo": nome, "progresso": p }));
                }
            };
            conferindo(true);
            let achado = crate::voz::pacote::hash_de(&chegou, sinal);
            conferindo(false);
            if achado.map_err(|e| format!("{arquivo}: {e}"))? != *esperado {
                let _ = std::fs::remove_file(&chegou);
                return Err(format!("{arquivo} não confere com o original: baixe de novo"));
            }
        }
        std::fs::rename(&chegou, &alvo).map_err(|e| format!("{arquivo}: disco: {e}"))?;
        base += tamanho;
    }
    catalogo::atualizar_origem(pasta, |o| {
        o.insert("completo".into(), json!(true));
        o.insert("baixado_ms".into(), json!(crate::registro::agora_ms() as u64));
        o.insert("bytes_download".into(), json!(total));
    })
    .map_err(|e| e.to_string())?;
    Ok(())
}

enum Falha {
    /// a conexão caiu, o servidor engasgou: tenta de novo continuando do parcial
    Rede(String),
    /// não adianta tentar de novo (acesso negado, arquivo sumiu, disco)
    Definitiva(String),
    Cancelado,
}

/// O token da pessoa, para todas as funções: só entra quando o Hugging Face recusa o download sem ele.
static TOKEN: Mutex<Option<PathBuf>> = Mutex::new(None);

/// De onde ler o token (a pasta de dados); é lido a cada recusa, então uma troca vale na hora.
pub(crate) fn token_de(dados: &Path) {
    *TOKEN.lock().unwrap() = Some(dados.to_path_buf());
}

fn token_guardado() -> Option<String> {
    let dados = TOKEN.lock().unwrap().clone()?;
    crate::segredo::ler_token(&dados)
}

fn agente_download() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .user_agent("motor-llm (prototipo)")
            .build()
            .into()
    })
}

/// O arquivo inteiro ainda não conferido, e o nome que `baixar_arquivo` dá ao que está chegando.
fn novo(alvo: &Path) -> PathBuf {
    crate::tresd::modelos::novo(alvo)
}

fn parcial(alvo: &Path) -> PathBuf {
    crate::voz::pacote::parcial(alvo)
}

/// Só `tamanho` bytes a partir de `de`, na memória: de um pacote grande de que se usa pouco. Quem chama confere o conteúdo.
pub(crate) fn baixar_faixa(url: &str, de: u64, tamanho: u64, sinal: &AtomicBool, mut progresso: impl FnMut(u64)) -> Result<Vec<u8>, String> {
    let mut uma = || -> Result<Vec<u8>, String> {
        let r = agente_download().get(url).header("Range", &format!("bytes={de}-{}", de + tamanho - 1)).call().map_err(|e| e.to_string())?;
        if r.status().as_u16() != 206 {
            return Err(format!("o servidor respondeu {} em vez de mandar só o pedaço", r.status().as_u16()));
        }
        let (mut leitor, mut b, mut buf) = (r.into_body().into_reader().take(tamanho), Vec::new(), vec![0u8; 1 << 18]);
        loop {
            if sinal.load(Ordering::Relaxed) {
                return Err("cancelado".into());
            }
            match leitor.read(&mut buf).map_err(|e| e.to_string())? {
                0 => return Ok(b),
                n => b.extend_from_slice(&buf[..n]),
            }
            progresso(b.len() as u64);
        }
    };
    let mut tentativa = 1;
    loop {
        match uma() {
            Err(_) if tentativa < 3 && !sinal.load(Ordering::Relaxed) => {
                tentativa += 1;
                std::thread::sleep(Duration::from_secs(2));
            }
            r => return r,
        }
    }
}

/// Baixa um arquivo continuando o `.parcial`, se houver; se a conexão cai, tenta de novo (de onde parou).
pub(crate) fn baixar_arquivo(url: &str, token: Option<&str>, alvo: &Path, tamanho: u64, sinal: &AtomicBool, mut progresso: impl FnMut(u64)) -> Result<(), String> {
    let parcial = alvo.with_extension(format!("{}.parcial", alvo.extension().and_then(|e| e.to_str()).unwrap_or("")));
    let mut tentativa = 0;
    loop {
        match uma_vez(url, token, alvo, &parcial, tamanho, sinal, &mut progresso) {
            Ok(()) => return Ok(()),
            Err(Falha::Cancelado) => return Err("cancelado".into()),
            Err(Falha::Definitiva(e)) => return Err(e),
            Err(Falha::Rede(e)) => {
                tentativa += 1;
                if tentativa >= TENTATIVAS {
                    return Err(format!("{e} (depois de {TENTATIVAS} tentativas; baixar de novo continua de onde parou)"));
                }
                // espera crescente (2, 4, 8… s), acordando para ver se cancelaram
                for _ in 0..(2u64 << tentativa.min(4)) * 4 {
                    if sinal.load(Ordering::Relaxed) {
                        return Err("cancelado".into());
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
        }
    }
}

fn uma_vez(url: &str, token: Option<&str>, alvo: &Path, parcial: &Path, tamanho: u64, sinal: &AtomicBool, progresso: &mut impl FnMut(u64)) -> Result<(), Falha> {
    let disco = |e: std::io::Error| Falha::Definitiva(format!("disco: {e}"));
    let ja = parcial.metadata().map(|m| m.len()).unwrap_or(0);
    if tamanho > 0 && ja == tamanho {
        return std::fs::rename(parcial, alvo).map_err(disco);
    }
    // o token nunca sai para outro endereço
    let do_site = url.starts_with(&format!("{SITE}/"));
    let pedir = |token: Option<&str>| {
        let mut req = agente_download().get(url);
        if let Some(t) = token.filter(|t| do_site && !t.is_empty()) {
            req = req.header("Authorization", &format!("Bearer {t}"));
        }
        if ja > 0 {
            req = req.header("Range", &format!("bytes={ja}-"));
        }
        req.call().map_err(|e| Falha::Rede(e.to_string()))
    };
    let mut resp = pedir(token)?;
    if do_site
        && token.is_none()
        && matches!(resp.status().as_u16(), 401 | 403)
        && let Some(t) = token_guardado()
    {
        resp = pedir(Some(&t))?;
    }
    let continua = match resp.status().as_u16() {
        206 => true,
        200 => false,
        416 => {
            // o parcial passou do tamanho (arquivo trocado no servidor): recomeça
            std::fs::remove_file(parcial).map_err(disco)?;
            return Err(Falha::Rede("parcial maior que o arquivo".into()));
        }
        401 | 403 => return Err(Falha::Definitiva("acesso negado (modelo restrito: token e termos aceitos no site)".into())),
        404 => return Err(Falha::Definitiva("o arquivo não existe mais no Hugging Face".into())),
        s => return Err(Falha::Rede(format!("o Hugging Face respondeu {s}"))),
    };
    let mut saida = std::fs::OpenOptions::new().create(true).write(true).append(continua).truncate(!continua).open(parcial).map_err(disco)?;
    let mut feitos = if continua { ja } else { 0 };
    let mut leitor = resp.into_body().into_reader();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if sinal.load(Ordering::Relaxed) {
            return Err(Falha::Cancelado);
        }
        let n = leitor.read(&mut buf).map_err(|e| Falha::Rede(e.to_string()))?;
        if n == 0 {
            break;
        }
        saida.write_all(&buf[..n]).map_err(disco)?;
        feitos += n as u64;
        progresso(feitos);
    }
    drop(saida);
    if tamanho > 0 && feitos != tamanho {
        return Err(Falha::Rede(format!("veio {feitos} de {tamanho} bytes")));
    }
    std::fs::rename(parcial, alvo).map_err(disco)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_a_arvore_com_o_sha_dos_grandes() {
        let sha = "AB".repeat(32);
        let v = json!([
            { "type": "file", "path": "model.safetensors", "size": 10, "lfs": { "oid": sha, "size": 10 } },
            { "type": "file", "path": "config.json", "size": 3 },
            { "type": "file", "path": "onnx/model.onnx", "size": 9 },
            { "type": "directory", "path": "figs" },
        ]);
        let mut l = ler_arvore(&v);
        assert_eq!(l.len(), 3);
        l.retain(|a| interessa(&a.nome));
        assert_eq!(l.len(), 2);
        assert_eq!(l[0], NoRepositorio { nome: "model.safetensors".into(), bytes: 10, sha256: Some("ab".repeat(32)) });
        assert_eq!((l[1].nome.as_str(), &l[1].sha256), ("config.json", &None));
    }

    #[test]
    fn os_nomes_do_que_ainda_esta_chegando() {
        let a = Path::new("m").join("model.safetensors");
        // igual ao que `baixar_arquivo` monta: a retomada depende disso
        let chegou = novo(&a);
        assert_eq!(parcial(&chegou), chegou.with_extension(format!("{}.parcial", chegou.extension().unwrap().to_str().unwrap())));
        assert_eq!(parcial(&a), a.with_extension("safetensors.parcial"));
    }
}
