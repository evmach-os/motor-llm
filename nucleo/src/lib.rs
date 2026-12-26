//! O MESTRE do motor-llm: sabe quais modelos existem, onde estão (disco, RAM, VRAM) e onde rodam (CPU, GPU),
//! mantém as sessões com o KV vivo, a fila de cada modelo e os cancelamentos — e serve tudo isso pelo gRPC
//! externo (`servidor`) e pela API do painel (`painel`).
//!
//! ```text
//! Nucleo ── instâncias (modelo@dispositivo, uma thread cada, fila com prioridade)
//!        ── sessões (system + histórico + KV)        ── registro (painel, JSONL)
//!        ── cancelamentos (pedido → bandeira)        ── estados (empurrados a todos os canais)
//! ```

pub mod ajustes;
pub mod ao_vivo;
pub mod autoteste;
pub mod baixar;
pub mod baixaveis;
pub mod cadastro;
pub mod catalogo;
pub mod config;
pub mod conjunto;
pub mod conteudo;
pub mod contexto;
pub mod conversa;
pub mod desempenho;
pub mod fala;
pub mod ferramentas;
pub mod fila;
pub mod fila_downloads;
pub mod geracao;
pub mod gestao;
pub mod huggingface;
pub mod instancia;
pub mod aprendizado;
pub mod escolher;
pub mod comparacao;
pub mod comparacao_imagens;
pub mod compativel;
pub mod internas;
pub mod midia;
pub mod miniaturas;
pub mod movimento;
pub mod multimodal;
pub mod nivel;
pub mod online;
pub mod painel;
pub mod pastas;
pub mod recomendados;
pub mod registro;
pub mod reserva;
pub mod restricao;
pub mod saida;
pub mod servidor;
pub mod segredo;
pub mod sessao;
pub mod sistema;
pub mod som;
pub mod tela;
pub mod testar;
pub mod transporte;
pub mod imagens;
pub mod tresd;
mod trabalho;
pub mod video;
pub mod voz;
pub mod vscode;

use crate::config::{Config, Dados, NivelDetalhe, Residencia};
use crate::geracao::{Depuracao, PedidoGeracao};
use crate::instancia::{Info, Instancia, RefSessao, Tarefa};
use crate::registro::Registro;
use crate::saida::{Falha, Saida};
use crate::sessao::{Mensagem, ParteSessao, Sessao};
use protocolo::externo as ex;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;

/// A versão vem da tag do Git, passada na compilação (docs/VERSOES.md).
pub const VERSAO_MOTOR: &str = match option_env!("MOTOR_VERSAO") {
    Some(v) => v,
    None => "0.0.0-dev",
};

/// Chamar no começo do `main`, antes de qualquer thread: a numeração das placas do CUDA passa a ser a do
/// barramento PCI — a mesma do NVML, do `nvidia-smi` e da tela (sem isso, o CUDA põe a mais rápida em 0).
pub fn preparar_processo() {
    // o teste de um Whisper adicionado roda neste mesmo programa: esse filho só faz o teste e sai daqui
    cadastro::whisper::se_for_o_filho();
    if std::env::var_os("CUDA_DEVICE_ORDER").is_none() {
        // SAFETY: chamado no começo do `main`, antes de criar threads.
        unsafe { std::env::set_var("CUDA_DEVICE_ORDER", "PCI_BUS_ID") };
    }
}

/// Uma conexão de cliente pelo gRPC (a tela Conexões mostra).
#[derive(Clone, Debug, serde::Serialize)]
pub struct Conexao {
    pub id: String,
    pub cliente: String,
    pub transporte: String,
    pub desde_ms: u64,
    pub pedidos: u64,
}

/// A bandeira de cancelamento de um pedido, a sessão e a conexão que o pediram.
type Cancelamento = (Arc<AtomicBool>, String, String);

/// Avisa quando uma mudança de residência termina.
pub type AvisoCarga = tokio::sync::oneshot::Receiver<Result<(), Falha>>;

/// O que as instâncias e os serviços dividem.
pub struct Compartilhado {
    pub dados: Dados,
    pub registro: Arc<Registro>,
    cfg: RwLock<Config>,
    estados: broadcast::Sender<ex::EstadoModelo>,
    sessoes: Mutex<HashMap<String, RefSessao>>,
    /// sessão → chave da instância (modelo@dispositivo), lida SEM travar a sessão: uma sessão ocupada (abrindo,
    /// gerando) ainda sabe a que modelo pertence. A instância de uma sessão nunca muda.
    instancia_das_sessoes: Mutex<HashMap<String, String>>,
    /// a configuração das sessões ao vivo, lida sem esperar a sessão (que pode estar gerando)
    ao_vivo: Mutex<HashMap<String, ex::AoVivo>>,
    /// pedido → (bandeira, sessão, conexão)
    cancelamentos: Mutex<HashMap<String, Cancelamento>>,
    ocupados: AtomicI64,
    pub conexoes: Mutex<HashMap<String, Conexao>>,
    seq: AtomicU64,
    /// o nível "Escolher": a camada aprendida por (modelo, tarefa), em `dados\aprendizado`
    pub aprendizado: Arc<aprendizado::Aprendizado>,
    /// sessão → system, lido sem esperar a sessão (que pode estar gerando): é a ficha que o Escolher usa
    sistema_das_sessoes: Mutex<HashMap<String, String>>,
    /// os modelos online: consentimento, chaves, URLs e modelos adicionados (`dados\online.json`)
    pub online: Arc<online::Online>,
    /// uma medida por pedido, local ou online (`dados\desempenho`)
    pub desempenho: Arc<desempenho::Desempenho>,
    /// as imagens dos últimos pedidos, para a Depuração
    pub miniaturas: Arc<miniaturas::Miniaturas>,
    /// as imagens geradas neste computador (`dados\imagens`)
    pub imagens: Arc<imagens::Imagens>,
    /// a música e os efeitos gerados neste computador (`dados\som`)
    pub som: Arc<som::Som>,
    /// os vídeos gerados e editados neste computador (`dados\video`)
    pub video: Arc<video::Video>,
    /// as animações tiradas de vídeos neste computador (`dados\movimento`)
    pub movimento: Arc<movimento::Movimento>,
    /// os modelos 3D: tarefas por API ou no processo local (`dados\3d`)
    pub tresd: Arc<tresd::Tresd>,
    /// fala → texto: os modelos Whisper, só na CPU (`dados\fala`)
    pub fala: Arc<fala::Fala>,
    /// texto → voz: os motores locais encaixados, os provedores e as vozes salvas (`dados\vozes`)
    pub voz: Arc<voz::Voz>,
    /// o padrão de texto por nível e o modelo que ele deu (só o `Nucleo` conhece as instâncias: é ele que atualiza)
    niveis: nivel::Escolhas,
}

impl Compartilhado {
    pub fn config(&self) -> Config {
        self.cfg.read().unwrap().clone()
    }

    /// O modelo padrão que VALE agora: o configurado (ou o do nível configurado); se ele é online e o consentimento não
    /// está aceito, ou se nenhum modelo do nível serve, a reserva local (`reserva_local`, senão o de fábrica).
    pub fn modelo_padrao(&self) -> String {
        padrao_efetivo(&self.config(), self.online.aceito(), &self.niveis)
    }

    pub fn proximo_id(&self, prefixo: &str) -> String {
        format!("{prefixo}{}", self.seq.fetch_add(1, Ordering::Relaxed) + 1)
    }

    pub(crate) fn ocupados_mais(&self, d: i64) {
        self.ocupados.fetch_add(d, Ordering::Relaxed);
    }

    pub(crate) fn ocupados(&self) -> i64 {
        self.ocupados.load(Ordering::Relaxed)
    }

    /// O painel vê tudo (depuração); os clientes externos usam o detalhe configurado (padrão: nenhum).
    pub(crate) fn detalhe_da_origem(&self, origem: &str) -> NivelDetalhe {
        if origem == "painel" { NivelDetalhe::Depuracao } else { self.config().detalhe_externo }
    }

    pub(crate) fn encerrar_pedido(&self, id: &str) {
        self.cancelamentos.lock().unwrap().remove(id);
    }

    /// A sessão tem trabalho na fila ou em andamento (geração ou quadro sendo processado)?
    pub(crate) fn sessao_ocupada(&self, sessao: &str) -> bool {
        self.cancelamentos.lock().unwrap().values().any(|(_, s, _)| s == sessao)
    }

    /// A configuração ao vivo de uma sessão (`None` = sessão comum).
    pub(crate) fn ao_vivo_de(&self, sessao: &str) -> Option<ex::AoVivo> {
        self.ao_vivo.lock().unwrap().get(sessao).cloned()
    }

    pub(crate) fn sessoes_da_instancia(&self, chave: &str) -> Vec<RefSessao> {
        let donas = self.instancia_das_sessoes.lock().unwrap().clone();
        self.sessoes.lock().unwrap().iter().filter(|(id, _)| donas.get(*id).is_some_and(|c| c == chave)).map(|(_, s)| s.clone()).collect()
    }

    /// A chave da instância (modelo@dispositivo) da sessão, sem travar a sessão.
    pub(crate) fn instancia_da_sessao(&self, id: &str) -> Option<String> {
        self.instancia_das_sessoes.lock().unwrap().get(id).cloned()
    }

    /// O modelo mudou de lugar: o KV de todas as sessões dele deixa de valer.
    pub(crate) fn descartar_kv_da_instancia(&self, chave: &str) {
        for s in self.sessoes.lock().unwrap().values() {
            if let Ok(mut g) = s.try_lock()
                && g.instancia == chave
            {
                g.descartar_kv();
            }
        }
    }

    /// Um pedido recusado antes de entrar na fila (sem o aceite online, sessão ou modelo que não existe): aparece na
    /// Depuração e no histórico, sem o conteúdo — nada chegou a ser processado.
    pub(crate) fn registrar_recusa(&self, pedido_id: &str, origem: &str, sessao: &str, modelo: &str, f: &Falha) {
        let t = registro::agora_ms() as u64;
        let id = if pedido_id.is_empty() { self.proximo_id("p-") } else { pedido_id.to_string() };
        let motivo = if f.motivo.is_empty() { "recusado" } else { f.motivo.as_str() };
        self.registro.publicar(json!({ "tipo": "pedido", "t": t, "pedido_id": id, "origem": origem, "sessao": sessao, "modelo": modelo, "mensagens": [], "recusado": true }));
        self.registro.publicar(json!({ "tipo": "erro", "pedido_id": id, "sessao": sessao, "mensagem": f.mensagem, "motivo": motivo }));
        self.desempenho.guardar(desempenho::Medida {
            inicio_unix_ms: t,
            pedido_id: id,
            sessao: sessao.into(),
            origem: origem.into(),
            modelo: modelo.into(),
            provedor: online::separar(modelo).map(|a| a.provedor.id.to_string()).unwrap_or_default(),
            resultado: online::chamadas::resultado_do_motivo(motivo).into(),
            motivo: motivo.into(),
            erro: f.mensagem.clone(),
            ..Default::default()
        });
    }

    pub(crate) fn publicar_estado(&self, inst: &Instancia, info: &Info) {
        let m = modelo_ex(self, inst, info);
        self.registro.publicar(json!({ "tipo": "estado_modelo", "chave": inst.chave, "modelo": m }));
        let _ = self.estados.send(ex::EstadoModelo { modelo: Some(m) });
    }
}

/// O padrão que vale: o configurado, ou a reserva local quando ele é online sem consentimento, ou um nível sem modelo.
fn padrao_efetivo(cfg: &Config, online_aceito: bool, niveis: &nivel::Escolhas) -> String {
    let principal = Some(&cfg.modelo_padrao).filter(|m| online_aceito || !online::parece_online(m)).and_then(|m| niveis.ultima(m));
    let reserva = || Some(cfg.reserva_local.trim()).filter(|r| !r.is_empty() && !online::parece_online(r)).and_then(|r| niveis.ultima(r));
    principal.or_else(reserva).unwrap_or_else(|| config::MODELO_PADRAO.to_string())
}

/// Carregado, ou a caminho: a memória dele já saiu (ou está saindo) da livre.
fn na_memoria(i: &Info) -> bool {
    matches!(i.situacao, ex::Situacao::Carregando | ex::Situacao::NaRam | ex::Situacao::NaVram)
}

/// O pico e se cabe: de um modelo de texto local, no dispositivo dado. `info`: a instância, se existe. `guardado`: o que
/// ainda vai ser carregado por outra função.
fn uso_texto(cfg: &Config, d: &catalogo::NoDisco, dispositivo: &str, info: Option<&Info>, guardado: &nivel::Uso) -> (nivel::Uso, nivel::Cabe) {
    let carregado = info.filter(|i| na_memoria(i));
    let conta = nivel::Conta::agora(dispositivo, &nivel::Uso::default(), guardado);
    let c = config::ConfigModelo { dispositivo: dispositivo.into(), ..cfg.modelo(&d.nome) };
    let no_disco = carregado.map_or_else(|| escolher_tabela(d, &c, &conta), |i| i.tabela_no_disco);
    let uso = recomendados::uso(d, &c, no_disco);
    (uso, conta.cabe(&uso, carregado.is_some()))
}

/// A tabela por camada fica no disco? No automático, só quando o modelo não cabe na sobra com ela na RAM.
pub(crate) fn escolher_tabela(d: &catalogo::NoDisco, c: &config::ConfigModelo, conta: &nivel::Conta) -> bool {
    match c.tabela {
        _ if d.arquitetura != "gemma4" => false,
        config::Tabela::Ram => false,
        config::Tabela::Disco => true,
        config::Tabela::Auto => conta.cabe(&recomendados::uso(d, c, false), false) != nivel::Cabe::Agora,
    }
}

/// O mesmo, com a memória de agora e o que a transcrição e a voz ainda vão carregar.
pub(crate) fn tabela_no_disco(comp: &Compartilhado, d: &catalogo::NoDisco, dispositivo: &str) -> bool {
    let c = config::ConfigModelo { dispositivo: dispositivo.into(), ..comp.config().modelo(&d.nome) };
    escolher_tabela(d, &c, &nivel::Conta::agora(dispositivo, &nivel::Uso::default(), &comp.guardado_para_os_outros()))
}

/// Um modelo online no formato do contrato (com ou sem instância criada).
pub(crate) fn modelo_online_ex(comp: &Compartilhado, nome: &str, info: Option<&Info>) -> ex::Modelo {
    let alvo = online::separar(nome).ok();
    let caps = alvo.as_ref().map(|a| comp.online.capacidades(a));
    let preco = alvo.as_ref().map(|a| comp.online.preco(a)).filter(|p| p.0 > 0.0 && p.1 > 0.0);
    let sem_chave = alvo.as_ref().is_some_and(|a| comp.online.chave(a.provedor.id).is_none());
    let (situacao, erro) = match info {
        _ if sem_chave => (ex::Situacao::Erro, "sem chave configurada (Modelos › Online › Provedores)".to_string()),
        Some(i) => (i.situacao, i.erro.clone()),
        None => (ex::Situacao::Online, String::new()),
    };
    ex::Modelo {
        nome: nome.to_string(),
        repositorio: alvo.as_ref().map(|a| a.modelo.clone()).unwrap_or_default(),
        arquitetura: alvo.as_ref().map(|a| a.provedor.nome.to_string()).unwrap_or_default(),
        situacao: situacao as i32,
        dispositivo: online::DISPOSITIVO.into(),
        progresso: info.map(|i| i.progresso).unwrap_or(0.0),
        capacidades: caps.map(|c| ex::Capacidades { escolher: false, aprendizado: false, ..capacidades_ex(&c) }),
        padrao: comp.modelo_padrao() == nome,
        erro,
        online: true,
        usd_milhao_entrada: preco.map(|p| p.0),
        usd_milhao_saida: preco.map(|p| p.1),
        contexto_max: alvo.as_ref().map_or(0, |a| comp.online.contexto(a)),
        provedor: alvo.map(|a| a.provedor.id.to_string()).unwrap_or_default(),
        ..Default::default()
    }
}

/// Uma instância no formato do contrato.
pub(crate) fn modelo_ex(comp: &Compartilhado, inst: &Instancia, info: &Info) -> ex::Modelo {
    if inst.online {
        return modelo_online_ex(comp, &inst.modelo, Some(info));
    }
    let cfg = comp.config();
    let disco = catalogo::ler_pasta(&inst.pasta);
    ex::Modelo {
        nome: inst.modelo.clone(),
        repositorio: disco.as_ref().map(|d| d.repositorio.clone()).unwrap_or_default(),
        arquitetura: disco.as_ref().map(|d| d.arquitetura.clone()).unwrap_or_default(),
        situacao: info.situacao as i32,
        dispositivo: inst.dispositivo.clone(),
        progresso: info.progresso,
        capacidades: disco.as_ref().map(|d| capacidades_ex(&d.capacidades)),
        bytes_ram: info.bytes_ram,
        bytes_vram: info.bytes_vram,
        padrao: comp.modelo_padrao() == inst.modelo,
        erro: info.erro.clone(),
        contexto_max: disco.as_ref().map(|d| d.contexto_max).unwrap_or(0),
        bytes_disco: disco.as_ref().map(|d| d.bytes_disco).unwrap_or(0),
        precisao: cfg.modelo(&inst.modelo).precisao.nome().into(),
        online: false,
        provedor: String::new(),
        uso: disco.as_ref().map(|d| {
            let (uso, cabe) = uso_texto(&cfg, d, &inst.dispositivo, Some(info), &nivel::Uso::default());
            uso.no_contrato(cabe)
        }),
        // só os online têm preço
        usd_milhao_entrada: None,
        usd_milhao_saida: None,
    }
}

fn capacidades_ex(c: &catalogo::Capacidades) -> ex::Capacidades {
    ex::Capacidades {
        texto: c.texto,
        imagem: c.imagem,
        audio: c.audio,
        video: c.video,
        pensamento: c.pensamento,
        ferramentas: c.ferramentas,
        json: c.json && restricao::JSON_DISPONIVEL,
        // o Escolher lê texto e devolve probabilidades: vale para qualquer modelo de texto
        escolher: c.texto,
        aprendizado: c.texto,
    }
}

pub struct Nucleo {
    pub comp: Arc<Compartilhado>,
    instancias: Mutex<Vec<Arc<Instancia>>>,
    /// avisos do início (config inválida, modelo padrão ausente…), para a tela mostrar
    pub avisos: Mutex<Vec<String>>,
    /// os acessos abertos ({"tcp": …, "pipe": …}), para a tela Conexões
    pub acessos: Mutex<Value>,
    pub downloads: Arc<baixar::Downloads>,
    /// as licenças aceitas, de todas as funções (`dados\aceites.json`)
    pub aceites: baixaveis::Aceites,
    /// os modelos que a pessoa adicionou (`dados\cadastro.json`)
    pub cadastro: cadastro::Cadastro,
    /// um download por vez, com pausar e continuar (`dados\downloads.json`)
    pub fila_downloads: fila_downloads::FilaDownloads,
    /// por que um que esperava não começou
    recusados: Mutex<HashMap<String, Falha>>,
    /// testes de modelo em andamento (nome → etapa: carregando | gerando)
    pub testes: Mutex<HashMap<String, String>>,
    /// os testes dos que não são de texto (`dados\testes`)
    pub feitos: testar::Feitos,
    /// o clock da memória da placa foi travado por este processo (solta ao encerrar)
    pub clock_travado: AtomicBool,
    /// a tela "Comparar modelos": uma rodada de cada vez
    pub comparador: Arc<comparacao::Comparador>,
    trocando_config: Mutex<()>,
    /// as conversas dos clientes que reenviam tudo (`conversa.rs`)
    conversas: Mutex<Vec<conversa::Aberta>>,
    /// a janela de contexto que cada modelo local aguenta, medida com a memória livre
    janelas: Mutex<HashMap<String, u32>>,
}

impl Nucleo {
    /// Lê a configuração, prepara as threads da CPU e pré-carrega os modelos marcados.
    ///
    /// Quem chama deve ter ligado `preparar_processo()` no começo do `main` (antes de qualquer thread).
    pub fn iniciar(dados: Dados) -> anyhow::Result<Arc<Self>> {
        let (cfg, aviso) = dados.ler_config();
        let threads = if cfg.threads_cpu > 0 { cfg.threads_cpu } else { sistema::nucleos_fisicos() };
        // uma vez por processo; se já foi configurado (testes), segue com o que está
        let _ = rayon::ThreadPoolBuilder::new().num_threads(threads).thread_name(|i| format!("contas {i}")).build_global();
        let (estados, _) = broadcast::channel(1024);
        let aprendizado = Arc::new(aprendizado::Aprendizado::novo(dados.raiz.join("aprendizado")));
        let dados_raiz = dados.raiz.clone();
        baixar::token_de(&dados_raiz);
        // antes das funções: os adicionados entram nas listas delas
        let (cadastro, aviso_cadastro) = cadastro::Cadastro::abrir(&dados_raiz);
        let registro = Arc::new(Registro::novo(dados.registros()));
        let online = Arc::new(online::Online::abrir(&dados_raiz));
        let desempenho = Arc::new(desempenho::Desempenho::novo(dados_raiz.join("desempenho")));
        let tresd = tresd::Tresd::abrir(&dados_raiz, online.clone(), registro.clone(), desempenho.clone());
        let imagens = imagens::Imagens::abrir(&dados_raiz, Some(tresd.clone()), registro.clone(), desempenho.clone());
        let comp = Arc::new(Compartilhado {
            niveis: nivel::Escolhas::default(),
            fala: fala::Fala::abrir(&dados_raiz, registro.clone()),
            som: som::Som::abrir(&dados_raiz, registro.clone(), desempenho.clone()),
            movimento: movimento::Movimento::abrir(&dados_raiz, registro.clone(), desempenho.clone()),
            video: video::Video::abrir(&dados_raiz, imagens.clone(), registro.clone(), desempenho.clone()),
            imagens,
            tresd,
            voz: voz::Voz::abrir(&dados_raiz, online.clone(), registro.clone(), desempenho.clone()),
            registro,
            dados,
            cfg: RwLock::new(cfg.clone()),
            estados,
            sessoes: Mutex::new(HashMap::new()),
            instancia_das_sessoes: Mutex::new(HashMap::new()),
            ao_vivo: Mutex::new(HashMap::new()),
            cancelamentos: Mutex::new(HashMap::new()),
            ocupados: AtomicI64::new(0),
            conexoes: Mutex::new(HashMap::new()),
            seq: AtomicU64::new(0),
            aprendizado,
            sistema_das_sessoes: Mutex::new(HashMap::new()),
            online,
            desempenho,
            miniaturas: Arc::default(),
        });
        let aceites = baixaveis::Aceites::abrir(&comp.dados.raiz, &comp.imagens.aceites_antigos());
        let comparador = Arc::new(comparacao::Comparador::novo(comp.dados.raiz.clone()));
        let nucleo = Arc::new(Self {
            comp,
            instancias: Mutex::new(Vec::new()),
            avisos: Mutex::new(aviso.into_iter().chain(aviso_cadastro).collect()),
            acessos: Mutex::new(json!({})),
            downloads: Arc::default(),
            aceites,
            cadastro,
            fila_downloads: fila_downloads::FilaDownloads::abrir(&dados_raiz),
            recusados: Mutex::default(),
            testes: Mutex::new(HashMap::new()),
            feitos: testar::Feitos::abrir(&dados_raiz),
            clock_travado: AtomicBool::new(false),
            comparador,
            trocando_config: Mutex::new(()),
            conversas: Mutex::default(),
            janelas: Mutex::default(),
        });
        nivel::reservar(cfg.memoria.em_bytes());
        nivel::placa_cheia(cfg.usar_ram, cfg.folga_conversa_mb);
        nucleo.comp.voz.locais().into_iter().for_each(|m| nucleo.comp.voz.encaixar(m));
        nucleo.atualizar_vozes_adicionadas();
        nucleo.aplicar_sistema(None, &cfg);
        nucleo.atualizar_niveis();
        nucleo.comp.registro.publicar(json!({ "tipo": "motor", "acao": "iniciado", "versao": VERSAO_MOTOR, "threads_cpu": threads }));

        // pré-carga
        let mut textos = Vec::new();
        for (nome, m) in &cfg.modelos {
            if !m.pre_carregar {
                continue;
            }
            match nucleo.carregar(nome, None, Some(m.residencia)) {
                Ok((_, aviso)) => textos.push(aviso),
                Err(f) => nucleo.avisos.lock().unwrap().push(format!("{nome}: {}", f.mensagem)),
            }
        }

        nucleo.pre_carregar_outros(textos);

        // os downloads que o fechamento interrompeu continuam
        nucleo.tocar_a_fila();

        // sessões esquecidas expiram
        let fraco = Arc::downgrade(&nucleo);
        std::thread::Builder::new()
            .name("expira sessões".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(30));
                    let Some(n) = fraco.upgrade() else { break };
                    n.expirar_sessoes();
                    n.comp.aprendizado.expirar();
                }
            })
            .ok();
        Ok(nucleo)
    }

    pub fn config(&self) -> Config {
        self.comp.config()
    }

    /// Os modelos de texto baixados, para a escolha por nível.
    fn candidatos_de_texto(&self) -> Vec<nivel::Candidato> {
        let cfg = self.config();
        let guardado = self.comp.guardado_para_os_outros();
        catalogo::listar(&self.pasta_modelos())
            .into_iter()
            .filter(|d| d.baixado && d.capacidades.texto)
            .map(|d| {
                let mut disp = cfg.modelo(&d.nome).dispositivo;
                if !sistema::dispositivo_valido(&disp) {
                    disp = "cpu".into();
                }
                let info = self.achar(&d.nome, &disp).map(|i| i.info());
                let carregado = info.as_ref().is_some_and(na_memoria);
                let (uso, cabe) = uso_texto(&cfg, &d, &disp, info.as_ref(), &guardado);
                let pronto = !info.is_some_and(|i| i.situacao == ex::Situacao::Erro);
                nivel::Candidato { preferencia: recomendados::preferencia(&d.nome), nome: d.nome, uso, cabe, pronto, carregado }
            })
            .collect()
    }

    /// Confere de novo que modelo o padrão de texto por nível quer dizer (a memória livre muda). Sem nível, não faz nada.
    pub fn atualizar_niveis(&self) {
        let cfg = self.config();
        for n in [&cfg.modelo_padrao, &cfg.reserva_local] {
            if nivel::por_nivel(n) {
                self.comp.niveis.resolver(n, || self.candidatos_de_texto());
            }
        }
    }

    /// Troca a configuração (validada) e grava. Modelos que mudaram de dispositivo ou residência se ajustam.
    pub fn alterar_config(&self, nova: Config) -> Result<(), String> {
        nova.validar()?;
        // a regra do consentimento vale aqui também: sem o aceite, um modelo online não vira padrão
        if online::parece_online(&nova.modelo_padrao) && nova.modelo_padrao != self.config().modelo_padrao {
            self.comp.online.exigir_consentimento().map_err(|f| f.mensagem)?;
            online::separar(&nova.modelo_padrao).map_err(|f| f.mensagem)?;
        }
        let antiga = self.config();
        // um formato que este modelo não aceita é recusado agora, e não na próxima carga
        for (nome, m) in &nova.modelos {
            let a = antiga.modelo(nome);
            if (a.precisao, a.cache) != (m.precisao, m.cache) {
                let pasta = cadastro::pasta_de_texto(&self.pasta_modelos(), nome);
                if pasta.join("config.json").exists() {
                    motor::conferir_formatos(&pasta, m.precisao.motor(), m.cache.motor()).map_err(|e| format!("{nome}: {e:#}"))?;
                }
            }
        }
        for f in ["voz", "3d"] {
            let (Some(a), Some(n)) = (antiga.padrao(f), nova.padrao(f)) else { continue };
            let online = |m: &str| if f == "voz" { online::parece_online(m) } else { !m.is_empty() && m != tresd::LOCAL };
            if [(&a.modelo, &n.modelo), (&a.reserva, &n.reserva)].into_iter().any(|(a, n)| a != n && online(n)) {
                self.comp.online.exigir_consentimento().map_err(|f| f.mensagem)?;
            }
        }
        self.comp.dados.gravar_config(&nova).map_err(|e| format!("não deu para gravar a configuração: {e:#}"))?;
        *self.comp.cfg.write().unwrap() = nova.clone();
        nivel::reservar(nova.memoria.em_bytes());
        nivel::placa_cheia(nova.usar_ram, nova.folga_conversa_mb);
        self.atualizar_niveis();
        self.aplicar_ajustes();
        for (nome, m) in &nova.modelos {
            let antes = antiga.modelos.get(nome);
            if antes.is_some_and(|a| a.dispositivo != m.dispositivo) {
                // a instância do dispositivo antigo sai da memória
                if let Some(i) = self.achar(nome, &antes.unwrap().dispositivo) {
                    i.enfileirar(Tarefa::Residencia { alvo: Residencia::Disco, aviso: None }, i32::MAX, Arc::default());
                }
            }
            let carregado = self.achar(nome, &m.dispositivo).is_some_and(|i| i.info().situacao != ex::Situacao::NoDisco);
            if (carregado || m.pre_carregar) && antes.map(|a| a.residencia != m.residencia || a.dispositivo != m.dispositivo).unwrap_or(m.pre_carregar) {
                let _ = self.carregar(nome, None, Some(m.residencia));
            }
            self.recarregar_se_parado(nome, m);
        }
        self.aplicar_sistema(Some(&antiga), &nova);
        self.comp.registro.publicar(json!({ "tipo": "config", "config": nova }));
        Ok(())
    }

    /// Os formatos dos pesos e do cache só mudam relendo o modelo. Parado, relê já; em uso, a troca espera a próxima carga
    /// (a tela avisa: ver `formato_na_proxima_carga`).
    fn recarregar_se_parado(&self, nome: &str, m: &config::ConfigModelo) {
        if !self.formato_na_proxima_carga(nome, m) {
            return;
        }
        let Some(i) = self.achar(nome, &m.dispositivo).filter(|i| i.parada()) else { return };
        let info = i.info();
        if !matches!(info.situacao, ex::Situacao::NaRam | ex::Situacao::NaVram) {
            return;
        }
        // seguidas e na frente de tudo: um pedido que chegue no meio espera a nova carga
        i.enfileirar(Tarefa::Residencia { alvo: Residencia::Disco, aviso: None }, i32::MAX, Arc::default());
        i.enfileirar(Tarefa::Residencia { alvo: info.residencia, aviso: None }, i32::MAX, Arc::default());
    }

    /// O modelo está na memória com formatos diferentes dos da configuração?
    pub fn formato_na_proxima_carga(&self, nome: &str, m: &config::ConfigModelo) -> bool {
        self.achar(nome, &m.dispositivo).is_some_and(|i| {
            let info = i.info();
            na_memoria(&info) && info.formatos.is_some_and(|f| f != (m.precisao, m.cache))
        })
    }

    /// Troca o principal e a reserva de UMA função (texto, transcricao, voz, 3d, imagem, musica, efeito, movimento, video).
    pub fn trocar_padrao(&self, funcao: &str, p: config::Padrao) -> Result<(), String> {
        let _um_por_vez = self.trocando_config.lock().unwrap();
        let mut c = self.config();
        c.trocar_padrao(funcao, p)?;
        self.alterar_config(c)
    }

    /// O padrão de cada função e o que vale agora.
    pub fn padroes(&self) -> Vec<ex::PadraoFuncao> {
        self.atualizar_niveis();
        let cfg = self.config();
        config::FUNCOES
            .iter()
            .map(|f| {
                let p = cfg.padrao(f).unwrap_or_default();
                let (online, em_uso) = match *f {
                    "texto" => (online::parece_online(&p.modelo), self.comp.modelo_padrao()),
                    "transcricao" => (false, self.comp.fala.em_uso(&p).unwrap_or_default().to_string()),
                    "voz" => (online::parece_online(&p.modelo), self.comp.voz.em_uso(&p).unwrap_or_default()),
                    "imagem" => (false, self.comp.imagens.em_uso(None, &p).unwrap_or_default()),
                    "musica" => (false, self.comp.som.em_uso(som::Tipo::Musica, &p).unwrap_or_default()),
                    "efeito" => (false, self.comp.som.em_uso(som::Tipo::Efeito, &p).unwrap_or_default()),
                    "movimento" => (false, self.comp.movimento.em_uso(&p).unwrap_or_default()),
                    "video" => (false, self.comp.video.em_uso(None, &p).unwrap_or_default()),
                    _ => (!p.modelo.is_empty() && p.modelo != tresd::LOCAL, self.comp.tresd.em_uso(&p).unwrap_or_default()),
                };
                ex::PadraoFuncao { funcao: f.to_string(), modelo: p.modelo, reserva: p.reserva, online, em_uso }
            })
            .collect()
    }

    /// Uma imagem nova. Sem modelo no pedido, vale o padrão da função que faz este modo (ou a reserva dele); sem padrão, o
    /// primeiro baixado que faz.
    pub fn criar_imagem(&self, mut q: imagens::PedidoImagem, entradas: &[Vec<u8>], origem: &str) -> Result<imagens::TarefaImagem, Falha> {
        if q.modelo.is_empty() && q.modo != imagens::Modo::Recorte {
            q.modelo = self.comp.imagens.em_uso(Some(q.modo), &self.config().padroes.imagem).unwrap_or_default();
        }
        self.comp.imagens.criar(q, entradas, origem)
    }

    /// Um som novo, com o padrão da função quando o pedido não diz o modelo.
    pub fn criar_som(&self, mut q: som::PedidoSom, origem: &str) -> Result<som::TarefaSom, Falha> {
        if q.modelo.is_empty() {
            let p = self.config().padroes;
            let p = if q.tipo == som::Tipo::Musica { p.musica } else { p.efeito };
            q.modelo = self.comp.som.em_uso(q.tipo, &p).unwrap_or_default();
        }
        self.comp.som.criar(q, origem)
    }

    /// Uma animação nova a partir de um vídeo, com o padrão da função quando o pedido não diz o modelo.
    pub fn criar_movimento(&self, mut q: movimento::PedidoMovimento, video: Option<Vec<u8>>, origem: &str) -> Result<movimento::TarefaMovimento, Falha> {
        if q.modelo.is_empty() {
            q.modelo = self.comp.movimento.em_uso(&self.config().padroes.movimento).unwrap_or_default();
        }
        self.comp.movimento.criar(q, video, origem)
    }

    /// Um vídeo novo, com o padrão da função quando o pedido não diz o modelo e ele faz este modo.
    pub fn criar_video(&self, mut q: video::PedidoVideo, imagens: &[Vec<u8>], video: &[u8], origem: &str) -> Result<video::TarefaVideo, Falha> {
        if q.modelo.is_empty() {
            q.modelo = self.comp.video.em_uso(Some(q.modo), &self.config().padroes.video).unwrap_or_default();
        }
        self.comp.video.criar(q, imagens, video, origem)
    }

    /// O que a configuração muda fora do motor: o clock da memória da placa e a abertura com o Windows.
    fn aplicar_sistema(&self, antiga: Option<&Config>, nova: &Config) {
        let aviso = |m: String| self.avisos.lock().unwrap().push(m);
        if antiga.map(|a| a.travar_clock_placa) != Some(nova.travar_clock_placa) && !sistema::placas().is_empty() {
            let ligar = nova.travar_clock_placa;
            if ligar || self.clock_travado.load(Ordering::Relaxed) {
                match sistema::travar_clock_placa(ligar) {
                    Ok(()) => self.clock_travado.store(ligar, Ordering::Relaxed),
                    Err(e) => aviso(format!("clock da placa: {e}")),
                }
            }
        }
        if let Some(a) = antiga
            && a.iniciar_com_windows != nova.iniciar_com_windows
            && let Err(e) = sistema::iniciar_com_windows(nova.iniciar_com_windows)
        {
            aviso(format!("iniciar com o Windows: {e}"));
        }
    }

    /// Antes de sair: solta o clock da placa, se este processo o travou.
    pub fn encerrar(&self) {
        if self.clock_travado.swap(false, Ordering::Relaxed) {
            let _ = sistema::travar_clock_placa(false);
        }
        self.comp.voz.fechar();
        self.comp.registro.publicar(json!({ "tipo": "motor", "acao": "encerrado" }));
    }

    pub fn pasta_modelos(&self) -> std::path::PathBuf {
        self.comp.dados.pasta_modelos(&self.config())
    }

    fn achar(&self, modelo: &str, dispositivo: &str) -> Option<Arc<Instancia>> {
        self.instancias.lock().unwrap().iter().find(|i| i.modelo == modelo && i.dispositivo == dispositivo).cloned()
    }

    /// A instância do modelo no dispositivo (o configurado, se `None`). Cria se o modelo está no disco.
    pub fn instancia(&self, modelo: &str, dispositivo: Option<&str>) -> Result<Arc<Instancia>, Falha> {
        let cfg = self.config();
        if modelo.trim().is_empty() {
            self.atualizar_niveis();
        }
        let padrao = self.comp.modelo_padrao();
        let modelo = if modelo.trim().is_empty() { padrao.as_str() } else { modelo.trim() };
        if online::parece_online(modelo) {
            // a regra central: sem consentimento, nem a instância nasce (e uma que já existe não atende)
            self.comp.online.exigir_consentimento()?;
            let id = online::separar(modelo)?.id();
            if let Some(i) = self.achar(&id, online::DISPOSITIVO) {
                return Ok(i);
            }
            let inst = Instancia::nova_online(self.comp.clone(), &id);
            self.instancias.lock().unwrap().push(inst.clone());
            return Ok(inst);
        }
        let mut disp = dispositivo.map(String::from).unwrap_or_else(|| cfg.modelo(modelo).dispositivo);
        if !sistema::dispositivo_valido(&disp) {
            disp = "cpu".into();
        }
        if let Some(i) = self.achar(modelo, &disp) {
            return Ok(i);
        }
        let pasta = cadastro::pasta_de_texto(&self.pasta_modelos(), modelo);
        if catalogo::ler_pasta(&pasta).is_none() {
            let conhecido = catalogo::CONHECIDOS.iter().any(|c| catalogo::nome_do_repositorio(c.repositorio) == modelo);
            return Err(Falha::nova(
                ex::CodigoErro::ModeloInexistente,
                if conhecido {
                    format!("o modelo {modelo} ainda não foi baixado (tela Modelos do motor)")
                } else {
                    format!("o motor não conhece o modelo \"{modelo}\"")
                },
            ));
        }
        let inst = Instancia::nova(self.comp.clone(), modelo, &disp, pasta);
        self.instancias.lock().unwrap().push(inst.clone());
        Ok(inst)
    }

    /// Leva o modelo para a residência (a configurada, se `None`). O aviso chega quando terminar.
    pub fn carregar(
        &self,
        modelo: &str,
        dispositivo: Option<&str>,
        residencia: Option<Residencia>,
    ) -> Result<(Arc<Instancia>, AvisoCarga), Falha> {
        let inst = self.instancia(modelo, dispositivo)?;
        let alvo = if inst.online { Residencia::Ram } else { residencia.unwrap_or_else(|| self.config().modelo(&inst.modelo).residencia) };
        let alvo = if alvo == Residencia::Vram && inst.dispositivo == "cpu" { Residencia::Ram } else { alvo };
        let (tx, rx) = tokio::sync::oneshot::channel();
        inst.enfileirar(Tarefa::Residencia { alvo, aviso: Some(tx) }, i32::MAX, Arc::default());
        Ok((inst, rx))
    }

    pub fn descarregar(&self, modelo: &str) -> Result<(), Falha> {
        let lista: Vec<Arc<Instancia>> = self.instancias.lock().unwrap().iter().filter(|i| i.modelo == modelo).cloned().collect();
        if lista.is_empty() {
            return Err(Falha::nova(ex::CodigoErro::ModeloInexistente, format!("o modelo {modelo} não está carregado")));
        }
        for i in lista {
            i.enfileirar(Tarefa::Residencia { alvo: Residencia::Disco, aviso: None }, i32::MAX, Arc::default());
        }
        Ok(())
    }

    /// Todos os modelos: as instâncias criadas + os do catálogo (no disco ou só conhecidos).
    pub fn listar_modelos(&self) -> Vec<ex::Modelo> {
        self.atualizar_niveis();
        let cfg = self.config();
        let padrao = self.comp.modelo_padrao();
        let mut lista: Vec<ex::Modelo> = Vec::new();
        let insts = self.instancias.lock().unwrap().clone();
        for d in catalogo::listar(&self.pasta_modelos()) {
            let minhas: Vec<&Arc<Instancia>> = insts.iter().filter(|i| i.modelo == d.nome).collect();
            if minhas.is_empty() {
                lista.push(ex::Modelo {
                    nome: d.nome.clone(),
                    repositorio: d.repositorio.clone(),
                    arquitetura: d.arquitetura.clone(),
                    situacao: if d.baixado { ex::Situacao::NoDisco } else { ex::Situacao::Ausente } as i32,
                    dispositivo: cfg.modelo(&d.nome).dispositivo,
                    capacidades: Some(capacidades_ex(&d.capacidades)),
                    padrao: padrao == d.nome,
                    contexto_max: d.contexto_max,
                    bytes_disco: if d.baixado { d.bytes_disco } else { d.bytes_aprox },
                    precisao: cfg.modelo(&d.nome).precisao.nome().into(),
                    uso: Some({
                        let (uso, cabe) = uso_texto(&cfg, &d, &cfg.modelo(&d.nome).dispositivo, None, &nivel::Uso::default());
                        uso.no_contrato(cabe)
                    }),
                    ..Default::default()
                });
            } else {
                for i in minhas {
                    lista.push(modelo_ex(&self.comp, i, &i.info()));
                }
            }
        }
        // os online só aparecem com o consentimento aceito: os adicionados e o padrão
        if self.comp.online.aceito() {
            let mut nomes = self.comp.online.modelos();
            if online::parece_online(&cfg.modelo_padrao) && !nomes.contains(&cfg.modelo_padrao) {
                nomes.push(cfg.modelo_padrao.clone());
            }
            for n in nomes {
                match insts.iter().find(|i| i.online && i.modelo == n) {
                    Some(i) => lista.push(modelo_ex(&self.comp, i, &i.info())),
                    None => lista.push(modelo_online_ex(&self.comp, &n, None)),
                }
            }
        }
        lista
    }

    pub fn assinar_estados(&self) -> broadcast::Receiver<ex::EstadoModelo> {
        self.comp.estados.subscribe()
    }

    pub fn estado_motor(&self) -> ex::EstadoMotor {
        let mem = sistema::memoria();
        let na_fila = self.instancias.lock().unwrap().iter().map(|i| i.na_fila() + usize::from(i.ocupada.load(Ordering::Relaxed))).sum::<usize>();
        ex::EstadoMotor {
            versao_motor: VERSAO_MOTOR.into(),
            versao_protocolo: ex::VERSAO_PROTOCOLO,
            modelos: self.listar_modelos(),
            clientes: self.comp.conexoes.lock().unwrap().len() as u32,
            sessoes: self.comp.sessoes.lock().unwrap().len() as u32,
            na_fila: na_fila as u32,
            ram_total: mem.total,
            ram_livre: mem.livre,
            placas: sistema::placas()
                .into_iter()
                .map(|p| ex::Placa { indice: p.indice, nome: p.nome, vram_total: p.vram_total, vram_livre: p.vram_livre, arquitetura: p.arquitetura })
                .collect(),
        }
    }

    // ─── conteúdo ────────────────────────────────────────────────────────────────────────────────

    /// As partes do contrato → mensagens da sessão (papel `tool`: uma mensagem por resultado).
    pub fn converter(&self, papel: &str, partes: &[ex::Parte], caps: &catalogo::Capacidades) -> Result<Vec<Mensagem>, Falha> {
        let papel = if papel.is_empty() { "user" } else { papel };
        if !matches!(papel, "user" | "assistant" | "tool" | "system") {
            return Err(Falha::nova(ex::CodigoErro::PedidoInvalido, format!("papel desconhecido: \"{papel}\" (user, assistant ou tool)")));
        }
        let mut msg = Mensagem { partes: Vec::new(), ..Mensagem::texto(papel, "") };
        let mut ferramentas = Vec::new();
        for p in partes {
            match &p.tipo {
                Some(ex::parte::Tipo::Texto(t)) => msg.partes.push(ParteSessao::Texto(t.clone())),
                Some(ex::parte::Tipo::Imagem(i)) => {
                    if !caps.imagem {
                        return Err(Falha::nova(ex::CodigoErro::SemSuporteAMidia, "este modelo não aceita imagem"));
                    }
                    msg.partes.push(ParteSessao::Imagem(multimodal::preparar(i)?));
                }
                Some(ex::parte::Tipo::Quadro(q)) => {
                    if !caps.video {
                        return Err(Falha::nova(ex::CodigoErro::SemSuporteAMidia, "este modelo não aceita quadros de vídeo"));
                    }
                    let img = q.imagem.as_ref().ok_or_else(|| Falha::nova(ex::CodigoErro::MidiaInvalida, "quadro sem imagem"))?;
                    msg.partes.push(ParteSessao::Quadro { midia: multimodal::preparar(img)?, t_ms: q.t_ms });
                }
                Some(ex::parte::Tipo::Audio(_)) => {
                    return Err(Falha::nova(ex::CodigoErro::SemSuporteAMidia, "o motor ainda não processa áudio (previsto para a próxima versão)"));
                }
                Some(ex::parte::Tipo::ChamadaFerramenta(c)) => {
                    if papel != "assistant" {
                        return Err(Falha::nova(ex::CodigoErro::PedidoInvalido, "chamada de ferramenta no histórico só vale no papel assistant"));
                    }
                    msg.chamadas.push(conferir_chamada(c)?);
                }
                Some(ex::parte::Tipo::ResultadoFerramenta(r)) => {
                    let mut m = Mensagem::texto("tool", r.conteudo.clone());
                    m.chamada_id = r.chamada_id.clone();
                    m.nome_ferramenta = r.nome.clone();
                    ferramentas.push(m);
                }
                None => {}
            }
        }
        if !ferramentas.is_empty() {
            if !msg.partes.is_empty() || !msg.chamadas.is_empty() {
                return Err(Falha::nova(ex::CodigoErro::PedidoInvalido, "resultado de ferramenta não se mistura com outras partes"));
            }
            return Ok(ferramentas);
        }
        if msg.partes.is_empty() && msg.chamadas.is_empty() {
            return Ok(Vec::new());
        }
        Ok(vec![msg])
    }

    fn capacidades_de(&self, inst: &Instancia) -> catalogo::Capacidades {
        if inst.online {
            return online::separar(&inst.modelo).map(|a| self.comp.online.capacidades(&a)).unwrap_or_default();
        }
        catalogo::ler_pasta(&inst.pasta).map(|d| d.capacidades).unwrap_or_default()
    }

    // ─── sessões ─────────────────────────────────────────────────────────────────────────────────

    /// Algo que a tela precisa dizer do modelo e não é erro (respondendo pela RAM porque a placa encheu).
    pub(crate) fn aviso_do_modelo(&self, modelo: &str, dispositivo: &str) -> String {
        self.instancias.lock().unwrap().iter().find(|i| i.modelo == modelo && i.dispositivo == dispositivo).map(|i| i.aviso()).unwrap_or_default()
    }

    pub fn sessao(&self, id: &str) -> Option<RefSessao> {
        self.comp.sessoes.lock().unwrap().get(id).cloned()
    }

    /// Abre (ou reabre) a sessão. O system é processado na fila do modelo; `SessaoAberta` sai quando terminar.
    /// Nome de ferramenta interna desconhecido é erro já na entrada (o cliente nota o erro de digitação).
    fn conferir_internas(&self, f: Option<&ex::FerramentasInternas>) -> Result<(), Falha> {
        internas::escolher(&self.config().ferramentas_internas, f, None).map(|_| ()).map_err(|e| Falha::nova(ex::CodigoErro::PedidoInvalido, e))
    }

    pub fn abrir_sessao(&self, req: ex::AbrirSessao, dono: &str, saida: Saida) -> Result<String, Falha> {
        let (id, sessao, modelo) = (req.pedido_id.clone(), req.sessao_id.clone(), req.modelo.clone());
        self.abrir_na_fila(req, dono, saida).inspect_err(|f| {
            // sem o aceite, a conversa para aqui: sem isto, a Depuração não mostraria por quê
            if f.codigo == ex::CodigoErro::ConsentimentoOnline {
                let cliente = self.comp.conexoes.lock().unwrap().get(dono).map(|c| format!("grpc:{}", c.cliente));
                self.comp.registrar_recusa(&id, &cliente.unwrap_or_else(|| "painel".into()), &sessao, &modelo, f);
            }
        })
    }

    fn abrir_na_fila(&self, req: ex::AbrirSessao, dono: &str, saida: Saida) -> Result<String, Falha> {
        self.conferir_internas(req.ferramentas_internas.as_ref())?;
        let inst = self.instancia(&req.modelo, None)?;
        if let Some(av) = &req.ao_vivo {
            if !self.capacidades_de(&inst).video {
                return Err(Falha::nova(ex::CodigoErro::SemSuporteAMidia, "este modelo não aceita quadros (sessão ao vivo)"));
            }
            validar_ao_vivo(av)?;
        }
        let id = if req.sessao_id.trim().is_empty() { self.comp.proximo_id("s-") } else { req.sessao_id.trim().to_string() };
        let pedido_id = if req.pedido_id.is_empty() { self.comp.proximo_id("p-") } else { req.pedido_id.clone() };
        let existente = self.sessao(&id);
        let reaproveitada = req.reaproveitar && existente.as_ref().is_some_and(|s| s.try_lock().map(|g| g.instancia == inst.chave).unwrap_or(true));
        let sessao = if reaproveitada {
            let s = existente.expect("existe");
            if let Ok(mut g) = s.try_lock() {
                if !req.system.is_empty() {
                    g.system = req.system.clone();
                    self.comp.sistema_das_sessoes.lock().unwrap().insert(id.clone(), req.system.clone());
                }
                if req.parametros.is_some() {
                    g.parametros = req.parametros.clone().unwrap_or_default();
                }
                if !req.ferramentas.is_empty() {
                    g.ferramentas = req.ferramentas.clone();
                }
                if req.ao_vivo.is_some() {
                    g.ao_vivo = req.ao_vivo.clone();
                    g.marca_ao_vivo += 1;
                }
                if req.ferramentas_internas.is_some() {
                    g.ferramentas_internas = req.ferramentas_internas.clone();
                }
                g.dono = dono.to_string();
            }
            s
        } else {
            let mut s = Sessao::nova(id.clone(), inst.chave.clone(), inst.modelo.clone(), req.system.clone());
            s.parametros = req.parametros.clone().unwrap_or_default();
            s.ferramentas = req.ferramentas.clone();
            s.ferramentas_internas = req.ferramentas_internas.clone();
            s.ao_vivo = req.ao_vivo.clone();
            s.dono = dono.to_string();
            let s = Arc::new(Mutex::new(s));
            self.comp.sessoes.lock().unwrap().insert(id.clone(), s.clone());
            self.comp.instancia_das_sessoes.lock().unwrap().insert(id.clone(), inst.chave.clone());
            self.comp.sistema_das_sessoes.lock().unwrap().insert(id.clone(), req.system.clone());
            s
        };
        match &req.ao_vivo {
            Some(av) => {
                self.comp.ao_vivo.lock().unwrap().insert(id.clone(), av.clone());
            }
            None if !reaproveitada => {
                self.comp.ao_vivo.lock().unwrap().remove(&id);
            }
            None => {}
        }
        if let Some(av) = &req.ao_vivo
            && av.gerar_a_cada_ms > 0
        {
            let marca = sessao.try_lock().map(|g| g.marca_ao_vivo).unwrap_or(0);
            ao_vivo::iniciar(self.comp.clone(), &inst, &sessao, id.clone(), marca, av, saida.clone());
        }
        self.comp.registro.publicar(json!({ "tipo": "sessao", "acao": "aberta", "sessao": id, "modelo": inst.chave, "dono": dono, "reaproveitada": reaproveitada, "ao_vivo": req.ao_vivo.is_some() }));
        inst.enfileirar(
            Tarefa::Processar { sessao, pedido_id, saida, mensagens: Vec::new(), abrir: true, reaproveitada, processar: true, chegada: Instant::now() },
            0,
            Arc::default(),
        );
        Ok(id)
    }

    pub fn adicionar(&self, mut req: ex::Adicionar, saida: Saida) -> Result<(), Falha> {
        let s = self.sessao(&req.sessao_id).ok_or_else(|| Falha::nova(ex::CodigoErro::SessaoInexistente, format!("a sessão \"{}\" não existe (expirou?)", req.sessao_id)))?;
        let inst = self.instancia_da_sessao(&req.sessao_id)?;
        let pedido_id = if req.pedido_id.is_empty() { self.comp.proximo_id("p-") } else { req.pedido_id.clone() };
        let tem_quadro = req.partes.iter().any(|p| matches!(p.tipo, Some(ex::parte::Tipo::Quadro(_))));
        // ao vivo: a configuração da sessão vale para os quadros (orçamento, descarte, processar na chegada)
        let ao_vivo = if tem_quadro { self.comp.ao_vivo_de(&req.sessao_id) } else { None };
        if let Some(av) = &ao_vivo {
            let ocupada = s.try_lock().is_err() || self.comp.sessao_ocupada(&req.sessao_id);
            if av.descartar_se_ocupado && ocupada {
                saida.adicionado(ex::Adicionado { pedido_id, sessao_id: req.sessao_id.clone(), descartado: true, ..Default::default() });
                return Ok(());
            }
            let orcamento = if av.tokens_por_quadro == 0 { 70 } else { av.tokens_por_quadro };
            for p in &mut req.partes {
                if let Some(ex::parte::Tipo::Quadro(q)) = &mut p.tipo
                    && let Some(img) = &mut q.imagem
                    && img.orcamento_tokens == 0
                {
                    img.orcamento_tokens = orcamento;
                }
            }
        }
        let mensagens = self.converter(&req.papel, &req.partes, &self.capacidades_de(&inst))?;
        let processar = req.processar_agora || ao_vivo.is_some();
        let cancelado = self.registrar_pedido(&pedido_id, &req.sessao_id, "");
        inst.enfileirar(
            Tarefa::Processar { sessao: s, pedido_id, saida, mensagens, abrir: false, reaproveitada: false, processar, chegada: Instant::now() },
            0,
            cancelado,
        );
        Ok(())
    }

    /// A instância que guarda o KV da sessão (sem esperar a sessão: ela pode estar gerando).
    /// A instância da sessão — pela chave guardada fora da sessão: vale também com a sessão ocupada (abrindo
    /// ou gerando). Antes, uma sessão ocupada caía na primeira instância da lista (o modelo padrão).
    fn instancia_da_sessao(&self, id: &str) -> Result<Arc<Instancia>, Falha> {
        let inst = self
            .comp
            .instancia_da_sessao(id)
            .and_then(|c| self.instancias.lock().unwrap().iter().find(|i| i.chave == c).cloned())
            .ok_or_else(|| Falha::nova(ex::CodigoErro::ModeloIndisponivel, "o modelo desta sessão saiu da memória"))?;
        // uma sessão aberta com um modelo online para de atender quando o consentimento é revogado
        if inst.online {
            self.comp.online.exigir_consentimento()?;
        }
        Ok(inst)
    }

    /// O nível "Escolher": confere, acha o modelo (o pedido, senão o da sessão, senão o padrão) e põe na fila
    /// urgente da instância. A resposta (ou o erro de depois) vai por `resposta`.
    pub fn escolher(&self, req: ex::Escolher, resposta: escolher::Resposta) -> Result<(), Falha> {
        escolher::conferir(&req)?;
        let sessao = req.sessao_id.trim().to_string();
        let (inst, sistema) = if sessao.is_empty() {
            (self.instancia(&req.modelo, None)?, String::new())
        } else {
            if self.comp.instancia_da_sessao(&sessao).is_none() {
                return Err(Falha::nova(ex::CodigoErro::SessaoInexistente, format!("a sessão {sessao:?} não existe (abra com AbrirSessao)")));
            }
            let sistema = self.comp.sistema_das_sessoes.lock().unwrap().get(&sessao).cloned().unwrap_or_default();
            let inst = if req.modelo.trim().is_empty() { self.instancia_da_sessao(&sessao)? } else { self.instancia(&req.modelo, None)? };
            (inst, sistema)
        };
        inst.enfileirar_escolha(escolher::PedidoEscolha { req, sistema, chegada: Instant::now(), resposta });
        Ok(())
    }

    /// A recompensa de uma Escolha (parcial, final ou "não executada").
    pub fn resultado(&self, r: &ex::Resultado) -> Result<(), String> {
        self.comp.aprendizado.resultado(r)
    }

    // ─── online ──────────────────────────────────────────────────────────────────────────────────

    /// Aceita o envio de dados para fora (o texto da versão `versao_texto`). Vale para sempre, até revogar.
    pub fn aceitar_online(&self, versao_texto: u32, origem: &str) -> Result<(), String> {
        self.comp.online.aceitar(versao_texto, origem)?;
        self.comp.registro.publicar(json!({ "tipo": "online", "acao": "consentimento_aceito", "origem": origem, "versao_texto": versao_texto }));
        self.publicar_online();
        Ok(())
    }

    /// Revoga: os modelos online param na hora (os pedidos em andamento são cortados) e o padrão online volta
    /// para a reserva local.
    pub fn revogar_online(&self, origem: &str) -> Result<(), String> {
        self.comp.online.revogar()?;
        let online: Vec<String> = self.instancias.lock().unwrap().iter().filter(|i| i.online).map(|i| i.chave.clone()).collect();
        let sessoes: Vec<String> = self.comp.instancia_das_sessoes.lock().unwrap().iter().filter(|(_, c)| online.contains(c)).map(|(s, _)| s.clone()).collect();
        for (flag, sessao, _) in self.comp.cancelamentos.lock().unwrap().values() {
            if sessoes.contains(sessao) {
                flag.store(true, Ordering::Relaxed);
            }
        }
        self.comp.registro.publicar(json!({ "tipo": "online", "acao": "consentimento_revogado", "origem": origem, "padrao_efetivo": self.comp.modelo_padrao() }));
        self.publicar_online();
        Ok(())
    }

    /// Os modelos online mudaram de estado (consentimento, chave): a tela e os clientes recebem de novo.
    pub fn publicar_online(&self) {
        for i in self.instancias.lock().unwrap().iter().filter(|i| i.online) {
            self.comp.publicar_estado(i, &i.info());
        }
    }

    /// Remove um modelo online da lista (não pode ser o padrão).
    pub fn remover_online(&self, nome: &str) -> Result<(), String> {
        if self.config().modelo_padrao == nome {
            return Err("é o modelo padrão: escolha outro em Configurações antes de remover".into());
        }
        self.comp.online.remover_modelo(nome)?;
        let ids: Vec<String> = self.comp.instancia_das_sessoes.lock().unwrap().iter().filter(|(_, c)| c.starts_with(&format!("{nome}@"))).map(|(s, _)| s.clone()).collect();
        for id in ids {
            self.fechar_sessao(&id);
        }
        Ok(())
    }

    /// O modelo de uma consulta de tarefa: o pedido, senão o padrão.
    pub fn modelo_ou_padrao(&self, modelo: &str) -> String {
        if modelo.trim().is_empty() {
            self.atualizar_niveis();
            self.comp.modelo_padrao()
        } else { modelo.trim().to_string() }
    }

    pub fn fechar_sessao(&self, id: &str) -> bool {
        let fechada = self.comp.sessoes.lock().unwrap().remove(id).is_some();
        self.comp.instancia_das_sessoes.lock().unwrap().remove(id);
        self.comp.sistema_das_sessoes.lock().unwrap().remove(id);
        self.comp.ao_vivo.lock().unwrap().remove(id);
        if fechada {
            for (flag, sessao, _) in self.comp.cancelamentos.lock().unwrap().values() {
                if sessao == id {
                    flag.store(true, Ordering::Relaxed);
                }
            }
            self.comp.registro.publicar(json!({ "tipo": "sessao", "acao": "fechada", "sessao": id }));
        }
        fechada
    }

    fn expirar_sessoes(&self) {
        let min = self.config().sessao_expira_min;
        if min == 0 {
            return;
        }
        let limite = Duration::from_secs(min * 60);
        let vencidas: Vec<String> = self
            .comp
            .sessoes
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, s)| s.try_lock().map(|g| g.ultimo_uso.elapsed() > limite).unwrap_or(false))
            .map(|(id, _)| id.clone())
            .collect();
        for id in vencidas {
            self.fechar_sessao(&id);
        }
    }

    /// As sessões, para o painel.
    pub fn listar_sessoes(&self) -> Vec<Value> {
        let mut v: Vec<Value> = self
            .comp
            .sessoes
            .lock()
            .unwrap()
            .values()
            .map(|s| match s.try_lock() {
                Ok(g) => json!({
                    "id": g.id, "modelo": g.instancia, "dono": g.dono, "mensagens": g.mensagens.len(),
                    "tokens": g.tokens_no_contexto(), "kv": g.estado.as_ref().map(|e| e.bytes()).unwrap_or(0),
                    "ociosa_s": g.ultimo_uso.elapsed().as_secs(), "ao_vivo": g.ao_vivo.is_some(), "ocupada": false,
                }),
                Err(_) => json!({ "ocupada": true }),
            })
            .collect();
        v.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        v
    }

    // ─── geração ─────────────────────────────────────────────────────────────────────────────────

    fn registrar_pedido(&self, id: &str, sessao: &str, conexao: &str) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        self.comp.cancelamentos.lock().unwrap().insert(id.to_string(), (flag.clone(), sessao.to_string(), conexao.to_string()));
        flag
    }

    /// Gera numa sessão (ou avulso, sem `sessao_id`). Devolve o id do pedido.
    pub fn gerar(&self, req: ex::Gerar, origem: &str, conexao: &str, saida: Saida, depuracao: Depuracao) -> Result<String, Falha> {
        let (id, sessao, mut modelo) = (req.pedido_id.clone(), req.sessao_id.clone(), req.modelo.clone());
        self.gerar_na_fila(req, origem, conexao, saida, depuracao).inspect_err(|f| {
            if let Some(c) = self.comp.instancia_da_sessao(&sessao) {
                modelo = c;
            }
            self.comp.registrar_recusa(&id, origem, &sessao, &modelo, f)
        })
    }

    fn gerar_na_fila(&self, req: ex::Gerar, origem: &str, conexao: &str, saida: Saida, depuracao: Depuracao) -> Result<String, Falha> {
        self.conferir_internas(req.ferramentas_internas.as_ref())?;
        let pedido_id = if req.pedido_id.is_empty() { self.comp.proximo_id("p-") } else { req.pedido_id.clone() };
        let (sessao, inst) = if req.sessao_id.is_empty() {
            let inst = self.instancia(&req.modelo, None)?;
            let mut s = Sessao::nova(String::new(), inst.chave.clone(), inst.modelo.clone(), req.system.clone());
            s.avulsa = true;
            (Arc::new(Mutex::new(s)), inst)
        } else {
            let s = self.sessao(&req.sessao_id).ok_or_else(|| Falha::nova(ex::CodigoErro::SessaoInexistente, format!("a sessão \"{}\" não existe (expirou?)", req.sessao_id)))?;
            let inst = self.instancia_da_sessao(&req.sessao_id)?;
            (s, inst)
        };
        let mensagens = self.converter("user", &req.partes, &self.capacidades_de(&inst))?;
        if req.substituir && !req.sessao_id.is_empty() {
            for (flag, s, _) in self.comp.cancelamentos.lock().unwrap().values() {
                if s == &req.sessao_id {
                    flag.store(true, Ordering::Relaxed);
                }
            }
        }
        let cancelado = self.registrar_pedido(&pedido_id, &req.sessao_id, conexao);
        let pedido = PedidoGeracao {
            id: pedido_id.clone(),
            origem: origem.to_string(),
            parametros: req.parametros.unwrap_or_default(),
            depuracao,
            saida: saida.clone(),
            cancelado: cancelado.clone(),
            chegada: Instant::now(),
            efemero: false,
            ferramentas_internas: req.ferramentas_internas.clone(),
            conversa: None,
        };
        let na_frente = inst.enfileirar(Tarefa::Gerar { sessao, mensagens, pedido }, req.prioridade, cancelado);
        if na_frente > 0 {
            saida.fila(ex::PosicaoFila { pedido_id: pedido_id.clone(), posicao: na_frente as u32 });
        }
        Ok(pedido_id)
    }

    /// Pergunta avulsa com a conversa inteira (rpc `Gerar`).
    pub fn gerar_avulso(&self, req: ex::PedidoGerar, origem: &str, saida: Saida) -> Result<String, Falha> {
        let modelo = req.modelo.clone();
        self.instancia(&req.modelo, None)
            .and_then(|inst| self.gerar_avulso_em(&inst, req, origem, saida))
            .inspect_err(|f| self.comp.registrar_recusa("", origem, "", &modelo, f))
    }

    /// Pergunta avulsa numa instância escolhida (o teste do modelo roda onde ele cabe agora).
    pub(crate) fn gerar_avulso_em(&self, inst: &Arc<Instancia>, req: ex::PedidoGerar, origem: &str, saida: Saida) -> Result<String, Falha> {
        self.conferir_internas(req.ferramentas_internas.as_ref())?;
        let caps = self.capacidades_de(inst);
        let mut mensagens = Vec::new();
        for m in &req.mensagens {
            mensagens.extend(self.converter(&m.papel, &m.partes, &caps)?);
        }
        ligar_resultados(&mut mensagens);
        if mensagens.is_empty() {
            return Err(Falha::nova(ex::CodigoErro::PedidoInvalido, "a pergunta está vazia"));
        }
        let pedido_id = self.comp.proximo_id("p-");
        let mut s = Sessao::nova(String::new(), inst.chave.clone(), inst.modelo.clone(), req.system.clone());
        s.avulsa = true;
        s.ferramentas = req.ferramentas.clone();
        let cancelado = self.registrar_pedido(&pedido_id, "", "");
        let pedido = PedidoGeracao {
            id: pedido_id.clone(),
            origem: origem.to_string(),
            parametros: req.parametros.unwrap_or_default(),
            depuracao: Depuracao::default(),
            saida: saida.clone(),
            cancelado: cancelado.clone(),
            chegada: Instant::now(),
            efemero: false,
            ferramentas_internas: req.ferramentas_internas.clone(),
            conversa: None,
        };
        let na_frente = inst.enfileirar(Tarefa::Gerar { sessao: Arc::new(Mutex::new(s)), mensagens, pedido }, req.prioridade, cancelado);
        if na_frente > 0 {
            saida.fila(ex::PosicaoFila { pedido_id: pedido_id.clone(), posicao: na_frente as u32 });
        }
        Ok(pedido_id)
    }

    /// O endereço da API HTTP (`compativel.rs`), para o painel mostrar.
    pub fn anunciar_http(&self, http: Option<&compativel::Acesso>) {
        let mut a = self.acessos.lock().unwrap();
        if !a.is_object() {
            *a = serde_json::json!({});
        }
        a["http"] = serde_json::json!(http.map(|x| x.endereco.to_string()));
    }

    /// O modelo vê imagens? (Erro se ele não existe ou é online sem o aceite.)
    pub fn enxerga(&self, modelo: &str) -> Result<bool, Falha> {
        Ok(self.capacidades_de(&*self.instancia(modelo, None)?).imagem)
    }

    /// Quantos tokens de contexto dá para usar neste modelo: o máximo dele, ou o que a memória aguenta. Com uma conversa
    /// aberta o número não muda: o corte dela depende dele.
    pub fn janela(&self, modelo: &str) -> u32 {
        let em_uso = self.comp.instancia_das_sessoes.lock().unwrap().iter().any(|(s, c)| s.starts_with("conversa-") && c.starts_with(&format!("{modelo}@")));
        if em_uso && let Some(&j) = self.janelas.lock().unwrap().get(modelo) {
            return j;
        }
        let j = self.medir_janela(modelo);
        self.janelas.lock().unwrap().insert(modelo.to_string(), j);
        j
    }

    fn medir_janela(&self, modelo: &str) -> u32 {
        let pasta = cadastro::pasta_de_texto(&self.pasta_modelos(), modelo);
        let Some(d) = catalogo::ler_pasta(&pasta) else { return conversa::JANELA_SEM_INFORMACAO };
        let max = if d.contexto_max == 0 { conversa::JANELA_SEM_INFORMACAO } else { d.contexto_max };
        let cfg = self.config();
        let m = cfg.modelo(modelo);
        let conta = nivel::Conta::agora(&m.dispositivo, &nivel::Uso::default(), &nivel::Uso::default());
        let info = self.achar(modelo, &m.dispositivo).map(|i| i.info());
        let na_placa = m.dispositivo != "cpu";
        let carregado = info.as_ref().is_some_and(|i| if na_placa { i.bytes_vram > 0 } else { na_memoria(i) });
        let (uso, _) = uso_texto(&cfg, &d, &m.dispositivo, info.as_ref(), &nivel::Uso::default());
        let (sobra, pesos) = if na_placa { (conta.vram.sobra, uso.vram) } else { (conta.ram.sobra, uso.ram) };
        let livre = sobra.saturating_sub(if carregado { 0 } else { pesos }).saturating_sub(nivel::folga_conversa());
        conversa::janela_que_cabe(max, livre, |n| motor::bytes_do_cache(&pasta, m.cache.motor(), u64::from(n)).ok()).max(conversa::JANELA_ANUNCIADA.min(max))
    }

    /// Um pedido que traz a conversa inteira (a API no formato da OpenAI). A sessão que já leu o começo dela continua, e só
    /// o que é novo passa pelo modelo. `resumo`: o cliente está compactando, e a resposta também vai para a memória.
    pub fn conversar(&self, req: ex::PedidoGerar, resumo: bool, origem: &str, saida: Saida) -> Result<String, Falha> {
        let modelo = req.modelo.clone();
        self.conversar_na_fila(req, resumo, origem, saida).inspect_err(|f| self.comp.registrar_recusa("", origem, "", &modelo, f))
    }

    fn conversar_na_fila(&self, req: ex::PedidoGerar, resumo: bool, origem: &str, saida: Saida) -> Result<String, Falha> {
        let inst = self.instancia(&req.modelo, None)?;
        // online não há KV nosso para guardar
        if inst.online {
            return self.gerar_avulso_em(&inst, req, origem, saida);
        }
        self.conferir_internas(req.ferramentas_internas.as_ref())?;
        let caps = self.capacidades_de(&inst);
        let mut mensagens = Vec::new();
        for m in &req.mensagens {
            mensagens.extend(self.converter(&m.papel, &m.partes, &caps)?);
        }
        ligar_resultados(&mut mensagens);
        if mensagens.is_empty() {
            return Err(Falha::nova(ex::CodigoErro::PedidoInvalido, "a pergunta está vazia"));
        }
        let marcas: Vec<u64> = mensagens.iter().map(conversa::marca).collect();
        let janela = self.janela(&inst.modelo);
        // o id das chamadas sai do id do pedido e volta no histórico: não pode repetir o de antes de o motor reabrir
        let unico = |c: &str| self.comp.proximo_id(&format!("{c}{:x}-", registro::agora_ms() as u64));
        let pedido_id = unico("p-");
        let (sessao, sessao_id, cancelado) = {
            let mut abertas = self.conversas.lock().unwrap();
            abertas.retain(|a| self.sessao(&a.sessao).is_some());
            let mut aberta = match conversa::achar(&abertas, &inst.chave, &marcas) {
                Some(i) => abertas.remove(i),
                None => {
                    while abertas.len() >= conversa::MAX_CONVERSAS {
                        let parada = abertas.iter().position(|a| !self.comp.sessao_ocupada(&a.sessao)).unwrap_or(0);
                        let velha = abertas.remove(parada);
                        self.fechar_sessao(&velha.sessao);
                    }
                    let id = unico("conversa-");
                    let mut s = Sessao::nova(id.clone(), inst.chave.clone(), inst.modelo.clone(), String::new());
                    s.dono = origem.to_string();
                    self.comp.sessoes.lock().unwrap().insert(id.clone(), Arc::new(Mutex::new(s)));
                    self.comp.instancia_das_sessoes.lock().unwrap().insert(id.clone(), inst.chave.clone());
                    conversa::Aberta { sessao: id, instancia: inst.chave.clone(), marcas: Default::default() }
                }
            };
            aberta.marcas = marcas.iter().copied().collect();
            let id = aberta.sessao.clone();
            // a usada por último fica no fim
            abertas.push(aberta);
            let s = self.sessao(&id).ok_or_else(|| Falha::nova(ex::CodigoErro::SessaoInexistente, "a conversa foi fechada: mande de novo"))?;
            let cancelado = self.registrar_pedido(&pedido_id, &id, "");
            (s, id, cancelado)
        };
        self.comp.sistema_das_sessoes.lock().unwrap().insert(sessao_id, req.system.clone());
        let pedido = PedidoGeracao {
            id: pedido_id.clone(),
            origem: origem.to_string(),
            parametros: req.parametros.unwrap_or_default(),
            depuracao: Depuracao::default(),
            saida,
            cancelado: cancelado.clone(),
            chegada: Instant::now(),
            efemero: false,
            ferramentas_internas: req.ferramentas_internas,
            conversa: Some(conversa::NovaConversa { system: req.system, ferramentas: req.ferramentas, janela, marcas, resumo }),
        };
        inst.enfileirar(Tarefa::Gerar { sessao, mensagens, pedido }, req.prioridade, cancelado);
        Ok(pedido_id)
    }

    pub fn cancelar(&self, pedido_id: &str) -> bool {
        match self.comp.cancelamentos.lock().unwrap().get(pedido_id) {
            Some((flag, _, _)) => {
                flag.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// A conexão caiu: tudo o que ela pediu para.
    pub fn cancelar_da_conexao(&self, conexao: &str) {
        for (flag, _, c) in self.comp.cancelamentos.lock().unwrap().values() {
            if c == conexao {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }
}

/// Uma chamada que o assistente fez, como veio no histórico: os templates e os provedores exigem um objeto JSON nos argumentos.
fn conferir_chamada(c: &ex::ChamadaFerramenta) -> Result<ex::ChamadaFerramenta, Falha> {
    let ruim = |m: String| Falha::nova(ex::CodigoErro::PedidoInvalido, m);
    if c.nome.trim().is_empty() {
        return Err(ruim("a chamada de ferramenta do histórico está sem o nome".into()));
    }
    let argumentos_json = if c.argumentos_json.trim().is_empty() { "{}".to_string() } else { c.argumentos_json.clone() };
    if !serde_json::from_str::<Value>(&argumentos_json).is_ok_and(|v| v.is_object()) {
        return Err(ruim(format!("os argumentos da chamada de \"{}\" no histórico não são um objeto JSON", c.nome)));
    }
    Ok(ex::ChamadaFerramenta { argumentos_json, ..c.clone() })
}

/// Num histórico refeito, cada resultado acha a chamada dele: pelo id; sem id, pela ordem. O nome que faltar vem da chamada, e uma
/// chamada sem id ganha um: os provedores online recusam as duas pontas soltas.
fn ligar_resultados(mensagens: &mut [Mensagem]) {
    let mut abertas: Vec<(String, String)> = Vec::new(); // (id, nome) à espera do resultado
    let mut n = 0;
    for m in mensagens {
        for c in &mut m.chamadas {
            if c.chamada_id.trim().is_empty() {
                n += 1;
                c.chamada_id = format!("historico_{n}");
            }
            abertas.push((c.chamada_id.clone(), c.nome.clone()));
        }
        if m.papel == "tool" {
            let i = if m.chamada_id.is_empty() {
                abertas.iter().position(|(_, nome)| m.nome_ferramenta.is_empty() || *nome == m.nome_ferramenta)
            } else {
                abertas.iter().position(|(id, _)| *id == m.chamada_id)
            };
            if let Some(i) = i {
                let (id, nome) = abertas.remove(i);
                m.chamada_id = id;
                if m.nome_ferramenta.is_empty() {
                    m.nome_ferramenta = nome;
                }
            }
        }
    }
}

/// Os limites da sessão ao vivo.
fn validar_ao_vivo(av: &ex::AoVivo) -> Result<(), Falha> {
    let ruim = |m: String| Err(Falha::nova(ex::CodigoErro::PedidoInvalido, m));
    if !matches!(av.tokens_por_quadro, 0 | 70 | 140 | 280) {
        return ruim(format!("tokens_por_quadro {}: use 70, 140 ou 280", av.tokens_por_quadro));
    }
    if av.max_quadros > ao_vivo::MAX_QUADROS {
        return ruim(format!("max_quadros {}: no máximo {}", av.max_quadros, ao_vivo::MAX_QUADROS));
    }
    if av.gerar_a_cada_ms > 0 && av.gerar_a_cada_ms < ao_vivo::INTERVALO_MINIMO_MS {
        return ruim(format!("gerar_a_cada_ms {}: no mínimo {} ms", av.gerar_a_cada_ms, ao_vivo::INTERVALO_MINIMO_MS));
    }
    if av.gerar_a_cada_ms > 0 && av.pergunta.trim().is_empty() {
        return ruim("gerar_a_cada_ms pede a `pergunta` da geração automática".into());
    }
    Ok(())
}

/// As páginas de fora que a tela oferece: onde pegar a chave de cada provedor e a licença de cada modelo 3D e de imagem. O programa só
/// abre no navegador o que está numa lista.
pub fn pagina_conhecida(url: &str) -> bool {
    online::provedores::PROVEDORES.iter().any(|p| p.site_chaves == url)
        || tresd::provedores::PROVEDORES.iter().any(|p| p.site_chaves == url)
        || voz::provedores::PROVEDORES.iter().any(|p| p.site_chaves == url)
        || tresd::modelos::todos().iter().any(|m| m.licencas.iter().any(|l| l.url == url))
        || imagens::modelos::todos().iter().any(|m| m.licencas.iter().any(|l| l.url == url))
        || imagens::modelos::LICENCA_PROGRAMA.url == url
        || baixaveis::pagina_de_licenca(url)
        // a página de um modelo no Hugging Face (a licença de um adicionado)
        || url.strip_prefix(huggingface::SITE).and_then(|r| r.strip_prefix('/')).is_some_and(huggingface::repositorio_valido)
}

#[cfg(test)]
mod testes_historico {
    use super::*;

    fn chamada(id: &str, nome: &str, args: &str) -> ex::ChamadaFerramenta {
        ex::ChamadaFerramenta { chamada_id: id.into(), nome: nome.into(), argumentos_json: args.into(), ..Default::default() }
    }

    fn resultado(id: &str, nome: &str) -> Mensagem {
        Mensagem { chamada_id: id.into(), nome_ferramenta: nome.into(), ..Mensagem::texto("tool", "ok") }
    }

    #[test]
    fn a_chamada_do_historico_e_conferida() {
        assert_eq!(conferir_chamada(&chamada("1", "clima", "")).unwrap().argumentos_json, "{}");
        assert_eq!(conferir_chamada(&chamada("1", "clima", r#"{"cidade":"Natal"}"#)).unwrap().argumentos_json, r#"{"cidade":"Natal"}"#);
        for (nome, args) in [("", "{}"), ("clima", "[1]"), ("clima", "{cidade")] {
            assert_eq!(conferir_chamada(&chamada("1", nome, args)).unwrap_err().codigo, ex::CodigoErro::PedidoInvalido);
        }
    }

    #[test]
    fn cada_resultado_acha_a_sua_chamada() {
        let mut m = vec![
            Mensagem { chamadas: vec![chamada("a", "clima", "{}"), chamada("", "hora", "{}")], partes: Vec::new(), ..Mensagem::texto("assistant", "") },
            resultado("a", ""),
            resultado("", "hora"),
            resultado("perdido", "x"),
        ];
        ligar_resultados(&mut m);
        assert_eq!(m[0].chamadas[1].chamada_id, "historico_1");
        assert_eq!((m[1].chamada_id.as_str(), m[1].nome_ferramenta.as_str()), ("a", "clima"));
        assert_eq!((m[2].chamada_id.as_str(), m[2].nome_ferramenta.as_str()), ("historico_1", "hora"));
        assert_eq!(m[3].chamada_id, "perdido", "sem par, fica como veio");
        // no template local e nos provedores, a chamada volta como chamada
        let v = sessao::mensagens_template("", &m);
        assert_eq!(v[0]["tool_calls"][0]["function"]["name"], "clima");
        assert_eq!(v[1]["name"], "clima");
    }
}

#[cfg(test)]
mod testes_paginas {
    #[test]
    fn so_abre_paginas_da_lista() {
        for u in ["https://platform.openai.com/api-keys", "https://elevenlabs.io/app/settings/api-keys", "https://github.com/facebookresearch/dinov3/blob/main/LICENSE.md", "https://huggingface.co/Qwen/Qwen-Image-2.1/blob/main/LICENSE"] {
            assert!(super::pagina_conhecida(u), "{u}");
        }
        for u in ["", "https://platform.openai.com/", "https://platform.openai.com/api-keys?x=1", "https://exemplo.com", "file:///c:/windows"] {
            assert!(!super::pagina_conhecida(u), "{u}");
        }
    }
}
