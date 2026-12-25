//! Uma instância = um modelo num dispositivo (`gemma-4-E2B-it@gpu:0`). Tem UMA thread (o executor) que faz
//! tudo o que toca o modelo — carregar, mudar de residência, processar sessão, gerar —, uma tarefa de cada
//! vez, na ordem de uma fila com prioridade. Uma thread só também é o que a GPU pede (o contexto e a fila
//! da placa são da thread).

use crate::Compartilhado;
use crate::config::Residencia;
use crate::contexto::Contexto;
use crate::escolher::PedidoEscolha;
use crate::geracao::{self, PedidoGeracao, PlacaCheia, com_placa_cheia};
use crate::saida::{Falha, Saida};
use crate::sessao::{Mensagem, Sessao};
use crate::sistema;
use protocolo::externo as ex;
use serde_json::{Value, json};
use std::cmp::Ordering as Ord_;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

pub type RefSessao = Arc<Mutex<Sessao>>;

/// Sessões derivadas do Escolher guardadas por instância (as mais antigas saem).
const MAX_DERIVADAS: usize = 32;

/// Depois de a placa encher, quanto tempo o modelo fica na RAM antes de tentar voltar.
const TEMPO_NA_RAM: Duration = Duration::from_secs(60);

/// Pedidos ao mesmo tempo num modelo online (a "placa" é do provedor: não precisa ser um de cada vez).
pub const MAX_ONLINE_SIMULTANEOS: usize = 4;

#[allow(clippy::large_enum_variant)] // fica na fila poucos instantes; o tamanho não pesa
pub enum Tarefa {
    /// Leva o modelo para a residência pedida (disco = descarrega).
    Residencia { alvo: Residencia, aviso: Option<tokio::sync::oneshot::Sender<Result<(), Falha>>> },
    /// Processa o que a sessão tem (o system, ao abrir; mensagens, com `processar_agora`).
    Processar { sessao: RefSessao, pedido_id: String, saida: Saida, mensagens: Vec<Mensagem>, abrir: bool, reaproveitada: bool, processar: bool, chegada: Instant },
    /// Acrescenta as mensagens novas e gera.
    Gerar { sessao: RefSessao, mensagens: Vec<Mensagem>, pedido: PedidoGeracao },
}

struct Item {
    prioridade: i32,
    seq: u64,
    tarefa: Tarefa,
    cancelado: Arc<AtomicBool>,
}

impl PartialEq for Item {
    fn eq(&self, o: &Self) -> bool {
        self.prioridade == o.prioridade && self.seq == o.seq
    }
}
impl Eq for Item {}
impl PartialOrd for Item {
    fn partial_cmp(&self, o: &Self) -> Option<Ord_> {
        Some(self.cmp(o))
    }
}
impl Ord for Item {
    /// maior prioridade primeiro; empate = quem chegou antes
    fn cmp(&self, o: &Self) -> Ord_ {
        self.prioridade.cmp(&o.prioridade).then(o.seq.cmp(&self.seq))
    }
}

/// O que a tela e o contrato mostram de uma instância.
#[derive(Clone, Debug)]
pub struct Info {
    pub situacao: ex::Situacao,
    pub residencia: Residencia,
    pub progresso: f32,
    pub etapa: String,
    pub erro: String,
    pub bytes_ram: u64,
    pub bytes_vram: u64,
    /// a tabela por camada desta carga ficou no disco
    pub tabela_no_disco: bool,
    /// os formatos desta carga: a configuração pode já pedir outros
    pub formatos: Option<(crate::config::PrecisaoPesos, crate::config::FormatoCache)>,
    pub carregado_em_ms: f64,
    pub pedidos: u64,
    pub ultimo_uso: Option<Instant>,
}

pub struct Instancia {
    pub chave: String,
    pub modelo: String,
    pub dispositivo: String,
    pub pasta: PathBuf,
    pub info: Mutex<Info>,
    fila: Mutex<(BinaryHeap<Item>, u64)>,
    sinal: Condvar,
    pub ocupada: AtomicBool,
    comp: Arc<Compartilhado>,
    /// os Escolher esperando: furam a fila comum e são atendidos até no meio de uma geração, entre tokens
    urgentes: Mutex<VecDeque<PedidoEscolha>>,
    n_urgentes: AtomicUsize,
    /// as sessões derivadas do Escolher (por sessão × tarefa): só a memória de contexto, para ficar rápido
    derivadas: Mutex<HashMap<String, Sessao>>,
    /// a placa encheu: responde pela RAM até esta hora; depois, volta para a placa se couber (`fica_na_ram`)
    ram_ate: Mutex<Option<Instant>>,
    /// quanto da placa o modelo ocupava antes de ir para a RAM
    vram_precisa: AtomicU64,
    /// modelo online (`provedor:modelo`, dispositivo "online"): o executor manda os pedidos ao provedor
    pub online: bool,
    /// gerações online em andamento (até `MAX_ONLINE_SIMULTANEOS`)
    ativos: AtomicUsize,
}

impl Instancia {
    pub fn nova(comp: Arc<Compartilhado>, modelo: &str, dispositivo: &str, pasta: PathBuf) -> Arc<Self> {
        Self::criar(comp, modelo, dispositivo, pasta, false)
    }

    /// Um modelo online (`provedor:modelo`): nada a carregar; pronto se o consentimento e a chave estão ok.
    pub fn nova_online(comp: Arc<Compartilhado>, modelo: &str) -> Arc<Self> {
        let inst = Self::criar(comp, modelo, crate::online::DISPOSITIVO, PathBuf::new(), true);
        inst.info.lock().unwrap().situacao = ex::Situacao::Online;
        inst
    }

    fn criar(comp: Arc<Compartilhado>, modelo: &str, dispositivo: &str, pasta: PathBuf, online: bool) -> Arc<Self> {
        let inst = Arc::new(Self {
            chave: format!("{modelo}@{dispositivo}"),
            modelo: modelo.to_string(),
            dispositivo: dispositivo.to_string(),
            pasta,
            info: Mutex::new(Info {
                situacao: ex::Situacao::NoDisco,
                residencia: Residencia::Disco,
                progresso: 0.0,
                etapa: String::new(),
                erro: String::new(),
                bytes_ram: 0,
                bytes_vram: 0,
                tabela_no_disco: false,
                formatos: None,
                carregado_em_ms: 0.0,
                pedidos: 0,
                ultimo_uso: None,
            }),
            fila: Mutex::new((BinaryHeap::new(), 0)),
            sinal: Condvar::new(),
            ocupada: AtomicBool::new(false),
            comp,
            urgentes: Mutex::new(VecDeque::new()),
            n_urgentes: AtomicUsize::new(0),
            derivadas: Mutex::new(HashMap::new()),
            ram_ate: Mutex::new(None),
            vram_precisa: AtomicU64::new(0),
            online,
            ativos: AtomicUsize::new(0),
        });
        let i = inst.clone();
        std::thread::Builder::new().name(format!("executor {}", inst.chave)).spawn(move || i.executor()).expect("thread do executor");
        inst
    }

    /// Põe uma tarefa na fila. Devolve quantas estão na frente dela (contando a que está rodando).
    pub fn enfileirar(&self, tarefa: Tarefa, prioridade: i32, cancelado: Arc<AtomicBool>) -> usize {
        let mut f = self.fila.lock().unwrap();
        let na_frente = f.0.iter().filter(|i| i.prioridade >= prioridade).count() + usize::from(self.ocupada.load(Ordering::Relaxed));
        f.1 += 1;
        let seq = f.1;
        f.0.push(Item { prioridade, seq, tarefa, cancelado });
        self.sinal.notify_one();
        na_frente
    }

    /// Um Escolher fura a fila: vai para a fila urgente, que o executor atende antes da comum e também no meio
    /// de uma geração longa, entre um token e outro.
    pub fn enfileirar_escolha(&self, p: PedidoEscolha) {
        self.urgentes.lock().unwrap().push_back(p);
        self.n_urgentes.fetch_add(1, Ordering::SeqCst);
        let _f = self.fila.lock().unwrap();
        self.sinal.notify_one();
    }

    fn ha_urgentes(&self) -> bool {
        self.n_urgentes.load(Ordering::Relaxed) > 0
    }

    /// Atende os Escolher que esperam (o executor chama antes da fila comum; a geração chama entre tokens).
    pub(crate) fn atender_urgentes(&self, c: &Contexto) {
        while self.ha_urgentes() {
            let Some(p) = self.urgentes.lock().unwrap().pop_front() else { break };
            self.n_urgentes.fetch_sub(1, Ordering::SeqCst);
            if p.venceu() {
                let e = p.atrasada(&self.modelo);
                self.comp.registro.publicar(json!({ "tipo": "escolha", "modelo": self.chave, "atrasada": true, "ms_fila": e.ms_fila }));
                continue;
            }
            let chave = p.chave_derivada();
            let r = {
                let mut d = self.derivadas.lock().unwrap();
                if !d.contains_key(&chave)
                    && d.len() >= MAX_DERIVADAS
                    && let Some(velha) = d.iter().min_by_key(|(_, s)| s.ultimo_uso).map(|(k, _)| k.clone())
                {
                    d.remove(&velha);
                }
                let tentar = |d: &mut HashMap<String, Sessao>| {
                    let s = d.entry(chave.clone()).or_insert_with(|| Sessao::nova(format!("escolher:{}", p.req.tarefa.trim()), self.chave.clone(), self.modelo.clone(), String::new()));
                    com_placa_cheia(|| crate::escolher::atender(c, s, &p, &self.comp.aprendizado, &self.modelo))
                };
                tentar(&mut d)
                    .or_else(|PlacaCheia| {
                        // solta a memória das outras decisões e tenta de novo
                        d.clear();
                        tentar(&mut d)
                    })
                    .unwrap_or_else(|PlacaCheia| {
                        d.clear();
                        // o próximo pedido já vai pela RAM
                        self.marcar_ram();
                        Err(Falha::nova(ex::CodigoErro::SemMemoria, if crate::nivel::usar_ram() { "a placa está sem memória; as próximas decisões vão pela RAM" } else { "a placa está sem memória livre" }))
                    })
            };
            match &r {
                Ok(e) => self.comp.registro.publicar(json!({
                    "tipo": "escolha", "modelo": self.chave, "tarefa": p.req.tarefa.trim(), "decisao_id": e.decisao_id, "escolhida": e.escolhida,
                    "explorou": e.explorou, "experiencias": e.experiencias, "ms_fila": e.ms_fila, "ms_calculo": e.ms_calculo,
                })),
                Err(f) => self.comp.registro.publicar(json!({ "tipo": "escolha", "modelo": self.chave, "tarefa": p.req.tarefa.trim(), "erro": f.mensagem })),
            }
            p.responder(r);
        }
    }

    /// Recusa os Escolher que esperam (o modelo não ficou pronto).
    fn recusar_urgentes(&self, f: &Falha) {
        loop {
            let Some(p) = self.urgentes.lock().unwrap().pop_front() else { break };
            self.n_urgentes.fetch_sub(1, Ordering::SeqCst);
            p.responder(Err(f.clone()));
        }
    }

    /// A memória das sessões derivadas sai junto com a das sessões (o modelo saiu da placa ou da memória).
    fn descartar_derivadas(&self) {
        self.derivadas.clear_poison();
        self.derivadas.lock().unwrap().clear();
    }

    pub fn na_fila(&self) -> usize {
        self.fila.lock().unwrap().0.len()
    }

    /// Nada rodando nem esperando: dá para recarregar sem interromper ninguém.
    pub fn parada(&self) -> bool {
        !self.ocupada.load(Ordering::Relaxed) && self.na_fila() == 0 && !self.ha_urgentes()
    }

    pub fn info(&self) -> Info {
        self.info.lock().unwrap().clone()
    }

    fn mudar(&self, f: impl FnOnce(&mut Info)) {
        let snapshot = {
            let mut i = self.info.lock().unwrap();
            f(&mut i);
            i.clone()
        };
        self.comp.publicar_estado(self, &snapshot);
    }

    // ─── o executor ──────────────────────────────────────────────────────────────────────────────

    /// A próxima tarefa da fila (espera até 400 ms; `None` = nada, ou chegou um Escolher urgente).
    fn proximo(&self) -> Option<Item> {
        let mut f = self.fila.lock().unwrap();
        loop {
            if self.ha_urgentes() {
                return None;
            }
            if let Some(i) = f.0.pop() {
                return Some(i);
            }
            let (g, espera) = self.sinal.wait_timeout(f, Duration::from_millis(400)).unwrap();
            f = g;
            if espera.timed_out() && !self.ha_urgentes() {
                return None;
            }
        }
    }

    fn executor(self: Arc<Self>) {
        if self.online {
            return self.executor_online();
        }
        let mut ctx: Option<Contexto> = None;
        loop {
            if self.ha_urgentes() {
                self.atender_urgentes_no_executor(&mut ctx);
                continue;
            }
            let item = self.proximo();
            let Some(item) = item else {
                if !self.ha_urgentes() {
                    self.manter_acordada(&ctx);
                }
                continue;
            };
            self.ocupada.store(true, Ordering::Relaxed);
            self.comp.ocupados_mais(1);
            // um defeito (pânico) numa tarefa não pode matar a instância: o modelo sai da memória, a tarefa
            // recebe o erro e a próxima recarrega do disco
            let mut aviso_falha: Option<Box<dyn FnOnce(Falha) + Send>> = None;
            let sessao_da_tarefa = match &item.tarefa {
                Tarefa::Processar { sessao, .. } | Tarefa::Gerar { sessao, .. } => Some(sessao.clone()),
                Tarefa::Residencia { .. } => None,
            };
            let resultado = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match item.tarefa {
                Tarefa::Residencia { alvo, aviso } => {
                    // quem pede a placa de propósito não espera o prazo da RAM
                    *self.ram_ate.lock().unwrap() = None;
                    let r = self.levar_para(&mut ctx, alvo);
                    if let Some(a) = aviso {
                        let _ = a.send(r);
                    }
                }
                Tarefa::Processar { sessao, pedido_id, saida, mensagens, abrir, reaproveitada, processar, chegada } => {
                    let (s2, p2) = (saida.clone(), pedido_id.clone());
                    aviso_falha = Some(Box::new(move |f: Falha| s2.erro(f.para_erro(&p2, ""))));
                    self.processar(&mut ctx, &sessao, &pedido_id, &saida, mensagens, abrir, reaproveitada, processar, chegada, &item.cancelado);
                }
                Tarefa::Gerar { sessao, mensagens, pedido } => {
                    let (s2, p2, comp) = (pedido.saida.clone(), pedido.id.clone(), self.comp.clone());
                    aviso_falha = Some(Box::new(move |f: Falha| {
                        s2.erro(f.para_erro(&p2, ""));
                        comp.encerrar_pedido(&p2);
                    }));
                    self.gerar(&mut ctx, &sessao, mensagens, pedido);
                }
            }));
            if let Err(p) = resultado {
                let motivo = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                let f = Falha::interna(format!("o modelo falhou e foi descarregado ({motivo})"));
                ctx = None;
                // o pânico aconteceu com a conversa travada: sem isto ela nunca mais responderia
                if let Some(s) = sessao_da_tarefa {
                    s.clear_poison();
                    s.lock().unwrap().descartar_kv();
                }
                self.comp.descartar_kv_da_instancia(&self.chave);
                self.descartar_derivadas();
                self.mudar(|i| {
                    i.situacao = ex::Situacao::Erro;
                    i.erro = f.mensagem.clone();
                    i.residencia = Residencia::Disco;
                });
                self.comp.registro.publicar(json!({ "tipo": "erro", "modelo": self.chave, "mensagem": f.mensagem }));
                if let Some(a) = aviso_falha.take() {
                    a(f);
                }
            }
            self.ocupada.store(false, Ordering::Relaxed);
            self.comp.ocupados_mais(-1);
            self.limitar_sessoes();
        }
    }

    /// Os Escolher fora de uma geração: garante o modelo pronto (carrega se preciso) e atende. Um defeito (pânico)
    /// não derruba a instância: o modelo sai da memória e quem esperava recebe o erro.
    fn atender_urgentes_no_executor(&self, ctx: &mut Option<Contexto>) {
        self.ocupada.store(true, Ordering::Relaxed);
        self.comp.ocupados_mais(1);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match self.garantir_pronto(ctx) {
            Ok(()) => self.atender_urgentes(ctx.as_ref().expect("pronto")),
            Err(f) => self.recusar_urgentes(&f),
        }));
        if let Err(p) = r {
            let motivo = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            let f = Falha::interna(format!("o modelo falhou e foi descarregado ({motivo})"));
            *ctx = None;
            self.comp.descartar_kv_da_instancia(&self.chave);
            self.descartar_derivadas();
            self.mudar(|i| {
                i.situacao = ex::Situacao::Erro;
                i.erro = f.mensagem.clone();
                i.residencia = Residencia::Disco;
            });
            self.comp.registro.publicar(json!({ "tipo": "erro", "modelo": self.chave, "mensagem": f.mensagem }));
            self.recusar_urgentes(&f);
        }
        self.ocupada.store(false, Ordering::Relaxed);
        self.comp.ocupados_mais(-1);
    }

    /// Sem trabalho: se a configuração pede e o modelo está numa placa usada há pouco (5 min), cutuca a placa
    /// para ela não cair para o modo de economia.
    fn manter_acordada(&self, ctx: &Option<Contexto>) {
        let Some(c) = ctx else { return };
        if c.dispositivo == "cpu" || !self.comp.config().manter_placa_acordada {
            return;
        }
        if self.info().ultimo_uso.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(300)) {
            motor::cutucar(c.calc.as_ref());
        }
    }

    /// Garante o modelo pronto para gerar no dispositivo configurado (carrega se preciso; na GPU, sobe para a
    /// placa se ainda estiver só na RAM).
    fn garantir_pronto(&self, ctx: &mut Option<Contexto>) -> Result<(), Falha> {
        let (alvo, onde) = if self.dispositivo == "cpu" || self.fica_na_ram() { (Residencia::Ram, "cpu") } else { (Residencia::Vram, self.dispositivo.as_str()) };
        let precisa = match ctx {
            None => true,
            Some(c) => c.dispositivo != onde,
        };
        if precisa { self.levar_para(ctx, alvo) } else { Ok(()) }
    }

    /// A placa encheu há pouco? Passado o prazo, só volta para ela se couber o que o modelo ocupava, com 1 GB de folga
    /// para a conversa.
    fn fica_na_ram(&self) -> bool {
        let mut ate = self.ram_ate.lock().unwrap();
        if !crate::nivel::usar_ram() {
            *ate = None;
        }
        let Some(t) = *ate else { return false };
        if Instant::now() < t {
            return true;
        }
        let precisa = self.vram_precisa.load(Ordering::Relaxed) + (1 << 30);
        let livre = crate::nivel::placas().iter().find(|p| self.dispositivo == format!("gpu:{}", p.indice)).map_or(0, |p| p.vram_livre);
        if livre < precisa {
            *ate = Some(Instant::now() + TEMPO_NA_RAM);
            return true;
        }
        *ate = None;
        false
    }

    /// Subir para a placa tomaria a memória que outro programa reservou (rpc Reservar)? Sem reserva, quem decide é a placa.
    fn placa_reservada(&self) -> bool {
        let Some(p) = crate::nivel::placas().into_iter().find(|p| self.dispositivo == format!("gpu:{}", p.indice)) else { return false };
        if crate::nivel::resta_vram(p.indice) == 0 {
            return false;
        }
        let medido = self.vram_precisa.load(Ordering::Relaxed);
        let precisa = if medido > 0 {
            medido
        } else {
            let cfg = crate::config::ConfigModelo { dispositivo: self.dispositivo.clone(), ..self.comp.config().modelo(&self.modelo) };
            crate::catalogo::ler_pasta(&self.pasta).map_or(0, |d| crate::recomendados::uso(&d, &cfg, self.info().tabela_no_disco).vram)
        };
        p.vram_livre < precisa
    }

    fn marcar_ram(&self) {
        let i = self.info();
        // sem medida (nem chegou a caber): os pesos na RAM são a melhor estimativa
        let precisa = if i.bytes_vram > 0 { i.bytes_vram } else { i.bytes_ram };
        if precisa > 0 {
            self.vram_precisa.store(precisa, Ordering::Relaxed);
        }
        *self.ram_ate.lock().unwrap() = Some(Instant::now() + TEMPO_NA_RAM);
    }

    /// Para a tela: vale enquanto o modelo está na RAM porque a placa encheu.
    pub(crate) fn aviso(&self) -> String {
        if self.ram_ate.lock().unwrap().is_some() && self.info().situacao == ex::Situacao::NaRam {
            match crate::nivel::quem_reservou() {
                q if q.is_empty() => "A placa está sem memória livre: este modelo responde pela RAM, mais devagar. Ele volta para a placa sozinho quando couber.".into(),
                q => format!("A memória da placa está reservada por {q}: este modelo responde pela RAM, mais devagar. Ele volta para a placa sozinho quando couber."),
            }
        } else {
            String::new()
        }
    }

    /// Solta da placa a memória das conversas paradas e das decisões (o histórico fica: elas só releem).
    fn liberar_placa(&self) {
        self.comp.descartar_kv_da_instancia(&self.chave);
        self.descartar_derivadas();
    }

    /// Faltou memória na placa: as contas passam para a CPU, com os pesos que já estão na RAM. Mais lento, mas responde.
    /// A sessão em uso (travada por quem chama) não é tocada.
    fn ir_para_ram(&self, ctx: &mut Option<Contexto>) -> Result<(), Falha> {
        if !crate::nivel::usar_ram() {
            self.liberar_placa();
            let f = Falha::nova(ex::CodigoErro::SemMemoria, "a placa está sem memória livre, e a configuração não deixa o modelo responder pela RAM: feche o que usa a placa ou ligue \"usar a RAM quando a placa encher\"");
            self.mudar(|i| {
                i.etapa.clear();
                i.erro = f.mensagem.clone();
                if i.situacao == ex::Situacao::Carregando {
                    i.situacao = ex::Situacao::NaRam;
                }
            });
            return Err(f);
        }
        self.marcar_ram();
        self.liberar_placa();
        let Some(c) = ctx.as_mut() else { return Ok(()) };
        let (nome, calc) = motor::dispositivo(Some("cpu")).map_err(|e| Falha::interna(format!("{e:#}")))?;
        c.calc = calc;
        c.dispositivo = nome;
        self.mudar(|i| {
            i.situacao = ex::Situacao::NaRam;
            i.residencia = Residencia::Ram;
            i.progresso = 1.0;
            i.etapa = "a placa está cheia: respondendo pela RAM (mais lento)".into();
            i.erro.clear();
            i.bytes_vram = 0;
        });
        self.comp.registro.publicar(json!({ "tipo": "modelo", "chave": self.chave, "acao": "placa cheia: na RAM", "residencia": Residencia::Ram.nome() }));
        Ok(())
    }

    /// Roda `f` com o modelo pronto. Se a placa encher: solta a memória das conversas paradas e tenta de novo; se ainda
    /// faltar, vai para a RAM. `f` não pode ter mandado texto quando a placa enche (a geração cuida do meio da resposta).
    fn com_reserva<T>(&self, ctx: &mut Option<Contexto>, s: &mut Sessao, f: &mut dyn FnMut(&Contexto, &mut Sessao) -> Result<T, Falha>) -> Result<T, Falha> {
        for tentativa in 0..3 {
            let antes = ctx.as_ref().map(|c| c.dispositivo.clone());
            self.garantir_pronto(ctx)?;
            let c = ctx.as_ref().expect("pronto");
            // o KV mora onde as contas rodam; esta sessão está travada e `levar_para` não a alcança
            if antes.is_some_and(|a| a != c.dispositivo) {
                s.descartar_kv();
            }
            match com_placa_cheia(|| f(c, s)) {
                Ok(r) => return r,
                Err(PlacaCheia) => {
                    s.descartar_kv();
                    if tentativa == 0 { self.liberar_placa() } else { self.ir_para_ram(ctx)? }
                }
            }
        }
        Err(Falha::nova(ex::CodigoErro::SemMemoria, "faltou memória na placa e na RAM"))
    }

    /// Muda a residência: disco (descarrega), RAM (pesos na memória; contas na CPU até o 1º pedido na GPU) ou
    /// VRAM (pesos na placa, aquecidos).
    fn levar_para(&self, ctx: &mut Option<Contexto>, alvo: Residencia) -> Result<(), Falha> {
        if alvo == Residencia::Disco {
            // o KV das sessões (na placa) sai antes do modelo
            self.comp.descartar_kv_da_instancia(&self.chave);
            self.descartar_derivadas();
            ctx.take();
            self.mudar(|i| {
                i.situacao = ex::Situacao::NoDisco;
                i.residencia = Residencia::Disco;
                i.progresso = 0.0;
                i.etapa.clear();
                i.bytes_ram = 0;
                i.bytes_vram = 0;
            });
            self.comp.registro.publicar(json!({ "tipo": "modelo", "chave": self.chave, "acao": "descarregado" }));
            self.fixar_memoria();
            return Ok(());
        }
        if alvo == Residencia::Vram && self.dispositivo == "cpu" {
            return Err(Falha::nova(ex::CodigoErro::PedidoInvalido, "residência VRAM exige um dispositivo de GPU"));
        }
        let t0 = Instant::now();
        if ctx.is_none() {
            self.abrir_espaco();
            let r = self.ler_do_disco(ctx);
            if let Err(f) = r {
                self.mudar(|i| {
                    i.situacao = ex::Situacao::Erro;
                    i.erro = f.mensagem.clone();
                    i.progresso = 0.0;
                });
                return Err(f);
            }
        }
        let c = ctx.as_mut().expect("carregado acima");
        let quer_placa = alvo == Residencia::Vram;
        let esta_na_placa = c.dispositivo != "cpu";
        if quer_placa && !esta_na_placa && self.placa_reservada() {
            return self.ir_para_ram(ctx);
        }
        if quer_placa != esta_na_placa {
            // o KV das sessões mora onde as contas rodam: muda junto
            self.comp.descartar_kv_da_instancia(&self.chave);
            self.descartar_derivadas();
            let destino = if quer_placa { self.dispositivo.clone() } else { "cpu".to_string() };
            self.mudar(|i| {
                i.situacao = ex::Situacao::Carregando;
                i.etapa = if quer_placa { "subindo para a placa".into() } else { "liberando a placa".into() };
                i.progresso = 0.9;
            });
            match motor::dispositivo(Some(&destino)) {
                Ok((_, calc)) => {
                    c.calc = calc;
                    c.dispositivo = destino;
                }
                Err(e) if quer_placa && geracao::e_placa_cheia(&format!("{e:#}")) => return self.ir_para_ram(ctx),
                Err(e) => {
                    let f = Falha::nova(ex::CodigoErro::ModeloIndisponivel, format!("não deu para usar {}: {e:#}", self.dispositivo));
                    self.mudar(|i| {
                        i.situacao = ex::Situacao::NaRam;
                        i.erro = f.mensagem.clone();
                    });
                    return Err(f);
                }
            }
        }
        if quer_placa {
            self.mudar(|i| {
                i.etapa = "aquecendo (pesos na placa + kernels)".into();
                i.progresso = 0.95;
            });
            if com_placa_cheia(|| motor::aquecer(c.modelo.as_ref(), c.calc.as_ref())).is_err() {
                return self.ir_para_ram(ctx);
            }
        }
        let vram = if quer_placa { motor::bytes_na_placa(c.calc.as_ref()) } else { 0 };
        self.mudar(|i| {
            i.situacao = if quer_placa { ex::Situacao::NaVram } else { ex::Situacao::NaRam };
            i.residencia = alvo;
            i.progresso = 1.0;
            i.etapa = "pronto".into();
            i.erro.clear();
            i.bytes_vram = vram;
            i.carregado_em_ms += t0.elapsed().as_secs_f64() * 1000.0;
        });
        self.comp.registro.publicar(json!({
            "tipo": "modelo", "chave": self.chave, "acao": "pronto", "residencia": alvo.nome(),
            "ms": t0.elapsed().as_secs_f64() * 1000.0
        }));
        self.fixar_memoria();
        Ok(())
    }

    /// Se este não cabe agora, o modelo de imagem ou vídeo que estiver carregado e parado sai antes.
    fn abrir_espaco(&self) {
        let cfg = self.comp.config();
        let Some(d) = crate::catalogo::ler_pasta(&self.pasta) else { return };
        let nada = crate::nivel::Uso::default();
        if crate::uso_texto(&cfg, &d, &self.dispositivo, None, &nada).1 != crate::nivel::Cabe::Agora && crate::nivel::soltar_parados() {
            // o driver devolve a memória um instante depois de o programa sair
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }

    /// D4: a RAM que o processo usa agora (pesos, tabelas) não pagina; registra o resultado. Com pouca memória, não trava:
    /// o jogo e o Windows precisam poder usá-la.
    fn fixar_memoria(&self) {
        let folga = sistema::memoria().livre >= self.comp.config().memoria.em_bytes().margem.ram;
        let r = sistema::fixar_memoria(folga && !self.info().tabela_no_disco);
        self.comp.registro.publicar(match &r {
            Ok(b) => json!({ "tipo": "memoria", "acao": "travada", "bytes": b }),
            Err(e) => json!({ "tipo": "memoria", "acao": "nao_travada", "erro": e }),
        });
    }

    /// Lê os pesos do disco (com progresso: uma leitura sequencial aquece o cache do sistema, e o carregamento
    /// em si sai dele) e monta o contexto, ainda com as contas na CPU.
    fn ler_do_disco(&self, ctx: &mut Option<Contexto>) -> Result<(), Falha> {
        let t0 = Instant::now();
        self.mudar(|i| {
            i.situacao = ex::Situacao::Carregando;
            i.etapa = "lendo pesos".into();
            i.progresso = 0.0;
            i.erro.clear();
        });
        let arquivos: Vec<PathBuf> = motor::pesos::arquivos_de_pesos(&self.pasta)
            .map_err(|e| Falha::nova(ex::CodigoErro::ModeloIndisponivel, format!("pasta do modelo não abre ({}): {e:#}", self.pasta.display())))?
            .into_iter()
            .map(|f| self.pasta.join(f))
            .collect();
        let total: u64 = arquivos.iter().filter_map(|p| p.metadata().ok().map(|m| m.len())).sum::<u64>().max(1);
        // o que fica na RAM depois de carregar: a cada 32 pesos, 34 bytes em Q8 e 26 em Q6 (o arquivo é bf16, 2 bytes cada)
        let cfg = self.comp.config().modelo(&self.modelo);
        let precisao = cfg.precisao;
        // antes de ler gigabytes: esta combinação de pesos e cache funciona neste modelo?
        motor::conferir_formatos(&self.pasta, precisao.motor(), cfg.cache.motor()).map_err(|e| Falha::nova(ex::CodigoErro::ModeloIndisponivel, format!("{e:#}")))?;
        // decidido agora, com a memória que há agora; até a próxima carga, não muda
        let no_disco = crate::catalogo::ler_pasta(&self.pasta).is_some_and(|d| crate::tabela_no_disco(&self.comp, &d, &self.dispositivo));
        let tabela = no_disco.then(|| motor::pesos::tabela_por_camada(&self.pasta)).flatten();
        self.mudar(|i| {
            i.tabela_no_disco = no_disco;
            i.formatos = Some((precisao, cfg.cache));
        });
        let na_ram = total - tabela.as_ref().map_or(0, |t| t.bytes).min(total);
        let ocupa = precisao.motor().bytes(na_ram / 2);
        let memoria = crate::nivel::memoria();
        let livre = memoria.livre.min(memoria.commit_livre);
        if livre > 0 && ocupa > livre {
            return Err(Falha::nova(
                ex::CodigoErro::SemMemoria,
                format!(
                    "o modelo precisa de ≈{} em {}, mais ≈{} de cache em {} numa conversa de 4 mil tokens, e a RAM livre é {}: feche programas ou descarregue outro modelo",
                    sistema::humano(ocupa),
                    precisao.nome(),
                    sistema::humano(motor::bytes_do_cache(&self.pasta, cfg.cache.motor(), 4096).unwrap_or(0)),
                    cfg.cache.nome(),
                    sistema::humano(livre)
                ),
            ));
        }
        let mut lidos = 0u64;
        let mut buf = vec![0u8; 8 << 20];
        let mut ultimo = 0.0f32;
        for a in &arquivos {
            if let Ok(mut f) = std::fs::File::open(a) {
                let pular = tabela.as_ref().filter(|t| t.arquivo == *a);
                let mut pos = 0u64;
                loop {
                    // a tabela que fica no disco não é lida aqui: tomaria o cache do Windows à toa
                    if let Some(t) = pular.filter(|t| (t.inicio..t.inicio + t.bytes).contains(&pos))
                        && f.seek(SeekFrom::Start(t.inicio + t.bytes)).is_ok()
                    {
                        lidos += t.inicio + t.bytes - pos;
                        pos = t.inicio + t.bytes;
                    }
                    let ate = pular.filter(|t| pos < t.inicio).map_or(buf.len(), |t| buf.len().min((t.inicio - pos) as usize));
                    let Ok(n) = f.read(&mut buf[..ate]) else { break };
                    if n == 0 {
                        break;
                    }
                    (lidos, pos) = (lidos + n as u64, pos + n as u64);
                    let p = 0.7 * lidos as f32 / total as f32;
                    if p - ultimo >= 0.02 {
                        ultimo = p;
                        self.mudar(|i| i.progresso = p);
                    }
                }
            }
        }
        self.mudar(|i| {
            i.etapa = "montando o modelo".into();
            i.progresso = 0.75;
        });
        let antes = sistema::memoria_processo();
        let c = motor::com_cache(cfg.cache.motor(), || Contexto::carregar_com(&self.pasta, "cpu", precisao, no_disco)).map_err(|e| Falha::nova(ex::CodigoErro::ModeloIndisponivel, format!("o modelo não carregou: {e:#}")))?;
        let ram = sistema::memoria_processo().saturating_sub(antes);
        if crate::catalogo::ler_pasta(&self.pasta).is_some_and(|d| d.capacidades.json) {
            c.preparar_restricao();
        }
        // continua "carregando": a situação final (RAM ou VRAM) quem decide é `levar_para`
        self.mudar(|i| {
            i.bytes_ram = ram;
            i.carregado_em_ms = t0.elapsed().as_secs_f64() * 1000.0;
            i.progresso = 0.85;
        });
        *ctx = Some(c);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn processar(
        &self,
        ctx: &mut Option<Contexto>,
        sessao: &RefSessao,
        pedido_id: &str,
        saida: &Saida,
        mensagens: Vec<Mensagem>,
        abrir: bool,
        reaproveitada: bool,
        processar: bool,
        chegada: Instant,
        cancelado: &AtomicBool,
    ) {
        let mut s = sessao.lock().unwrap();
        s.acrescentar(mensagens);
        s.ultimo_uso = Instant::now();
        let r = if cancelado.load(Ordering::Relaxed) {
            Err(Falha::nova(ex::CodigoErro::Cancelado, "a sessão foi fechada"))
        } else if processar {
            self.com_reserva(ctx, &mut s, &mut |c, s| {
                // o prompt processado já leva as ferramentas internas padrão da sessão (o KV bate com o 1º turno)
                s.internas_ativas = self.internas_do_turno(c.capacidades.ferramentas, s, None, "");
                geracao::processar(c, s, cancelado)
            })
        } else {
            Ok(0)
        };
        let ms = chegada.elapsed().as_secs_f64() * 1000.0;
        match r {
            Ok(_) if abrir => saida.sessao_aberta(ex::SessaoAberta {
                pedido_id: pedido_id.into(),
                sessao_id: s.id.clone(),
                modelo: s.modelo.clone(),
                reaproveitada,
                tokens_no_contexto: s.tokens_no_contexto(),
                ms,
            }),
            Ok(_) => saida.adicionado(ex::Adicionado {
                pedido_id: pedido_id.into(),
                sessao_id: s.id.clone(),
                tokens_no_contexto: s.tokens_no_contexto(),
                ms,
                descartado: false,
            }),
            Err(f) => saida.erro(f.para_erro(pedido_id, &s.id)),
        }
        drop(s);
        self.comp.encerrar_pedido(pedido_id);
    }

    /// As ferramentas internas que valem neste turno: a regra do modo (configuração) + pedido + sessão, e só se o
    /// modelo sabe chamar ferramenta. Nome inválido já foi recusado na entrada (`Nucleo::gerar`).
    fn internas_do_turno(&self, chama_ferramentas: bool, s: &crate::sessao::Sessao, pedido: Option<&ex::FerramentasInternas>, origem: &str) -> Vec<&'static str> {
        if !chama_ferramentas {
            return Vec::new();
        }
        // a comparação de modelos usa as ferramentas que o cenário pede, seja qual for o modo configurado
        let cfg = if origem == crate::comparacao::ORIGEM {
            crate::config::ConfigFerramentas { modo: crate::config::ModoFerramentas::SobDemanda, calculadora: true, calendario: true, busca_web: true }
        } else {
            self.comp.config().ferramentas_internas
        };
        crate::internas::escolher(&cfg, pedido, s.ferramentas_internas.as_ref()).unwrap_or_default()
    }

    /// Gera a resposta e, se o modelo chamar ferramentas INTERNAS, o motor executa (em paralelo), devolve o
    /// resultado na conversa e gera de novo — até `MAX_RODADAS` vezes. As chamadas a ferramentas do cliente
    /// saem como sempre (o cliente executa e devolve no próximo pedido). O `Fim` junta o texto das rodadas,
    /// soma os tokens gerados e traz os usos.
    fn gerar_com_internas(
        &self,
        chama_ferramentas: bool,
        s: &mut crate::sessao::Sessao,
        pedido: &PedidoGeracao,
        uma_rodada: &mut dyn FnMut(&mut crate::sessao::Sessao) -> Result<geracao::Resultado, Falha>,
    ) -> Result<geracao::Resultado, Falha> {
        const MAX_RODADAS: usize = 4;
        s.internas_ativas = self.internas_do_turno(chama_ferramentas, s, pedido.ferramentas_internas.as_ref(), &pedido.origem);
        let sessao_id = if s.avulsa { String::new() } else { s.id.clone() };
        let (mut textos, mut pensamentos, mut usos) = (Vec::new(), Vec::new(), Vec::new());
        let mut primeira: Option<ex::Metricas> = None;
        let (mut gerados, mut decode_ms, mut prefill_ms, mut custo) = (0u32, 0.0f64, 0.0f64, 0.0f64);
        let mut rodada = 0;
        loop {
            let mut res = uma_rodada(s)?;
            if let Some(m) = &res.fim.metricas {
                custo += m.custo_usd;
                gerados += m.tokens_gerados;
                decode_ms += m.decode_ms;
                prefill_ms += m.prefill_ms;
                primeira.get_or_insert_with(|| m.clone());
            }
            if !res.fim.texto.is_empty() {
                textos.push(res.fim.texto.clone());
            }
            if !res.fim.pensamento.is_empty() {
                pensamentos.push(res.fim.pensamento.clone());
            }
            let fim_aqui = res.chamadas_internas.is_empty() || pedido.cancelado() || rodada >= MAX_RODADAS;
            if !res.chamadas_internas.is_empty() && !pedido.cancelado() && rodada < MAX_RODADAS {
                // executa as internas pedidas nesta rodada (ao mesmo tempo: a busca é rede, o resto é imediato)
                let feitas: Vec<(ex::ChamadaFerramenta, String, f64)> = std::thread::scope(|esc| {
                    let tarefas: Vec<_> = res
                        .chamadas_internas
                        .iter()
                        .map(|ch| {
                            esc.spawn(move || {
                                let t = Instant::now();
                                let r = crate::internas::executar(&ch.nome, &ch.argumentos_json);
                                (ch.clone(), r, t.elapsed().as_secs_f64() * 1000.0)
                            })
                        })
                        .collect();
                    tarefas.into_iter().filter_map(|t| t.join().ok()).collect()
                });
                for (ch, resultado, ms) in feitas {
                    let erro = serde_json::from_str::<Value>(&resultado).ok().is_some_and(|v| v.get("erro").is_some());
                    let mut m = Mensagem::texto("tool", resultado.clone());
                    m.chamada_id = ch.chamada_id.clone();
                    m.nome_ferramenta = ch.nome.clone();
                    s.mensagens.push(m);
                    let uso = ex::UsoFerramenta {
                        pedido_id: pedido.id.clone(),
                        sessao_id: sessao_id.clone(),
                        nome: ch.nome,
                        argumentos_json: ch.argumentos_json,
                        resultado,
                        erro,
                        ms,
                    };
                    pedido.saida.uso(uso.clone());
                    // pedidos de outros programas também aparecem na Depuração, na hora (o painel já recebe pela saída)
                    if !pedido.saida.e_painel() {
                        self.comp.registro.publicar(json!({
                            "tipo": "uso_ferramenta", "pedido_id": uso.pedido_id, "sessao": uso.sessao_id, "nome": uso.nome,
                            "argumentos_json": uso.argumentos_json, "resultado": uso.resultado, "erro": uso.erro, "ms": uso.ms,
                        }));
                    }
                    usos.push(uso);
                }
            }
            // chamadas do cliente na mesma rodada: devolve agora (os resultados internos já estão na conversa)
            if fim_aqui || !res.fim.chamadas.is_empty() {
                if rodada >= MAX_RODADAS && !res.chamadas_internas.is_empty() && res.fim.motivo == "ferramenta" {
                    res.fim.motivo = "limite".into();
                }
                res.fim.texto = textos.join("\n\n");
                res.fim.pensamento = pensamentos.join("\n\n");
                if !usos.is_empty()
                    && let (Some(m), Some(p)) = (res.fim.metricas.as_mut(), primeira)
                {
                    m.tokens_gerados = gerados;
                    m.decode_ms = decode_ms;
                    m.prefill_ms = prefill_ms;
                    m.ttft_ms = p.ttft_ms;
                    m.espera_fila_ms = p.espera_fila_ms;
                    // total_ms fica o da última rodada: já conta desde a chegada do pedido
                    m.decode_tok_s = if decode_ms > 0.0 { f64::from(gerados) / (decode_ms / 1000.0) } else { 0.0 };
                    m.custo_usd = custo;
                }
                res.fim.usos = usos;
                return Ok(res);
            }
            rodada += 1;
        }
    }

    fn gerar(&self, ctx: &mut Option<Contexto>, sessao: &RefSessao, mensagens: Vec<Mensagem>, pedido: PedidoGeracao) {
        let detalhe = self.comp.detalhe_da_origem(&pedido.origem);
        self.gerar_com(sessao, mensagens, pedido, &mut |s, pedido| {
            let ferramentas = self.com_reserva(ctx, s, &mut |c, _| Ok(c.capacidades.ferramentas))?;
            self.gerar_com_internas(ferramentas, s, pedido, &mut |s| {
                let r = self.com_reserva(ctx, s, &mut |c, s| {
                    crate::conversa::compactar(c, s, pedido, &self.comp.registro, &self.comp.dados.memorias(), &|cx: &Contexto| self.atender_urgentes(cx), &|| self.liberar_placa())?;
                    geracao::gerar(c, s, pedido, &self.comp.registro, detalhe, &|cx: &Contexto| self.atender_urgentes(cx), &|| self.liberar_placa())
                })?;
                if r.na_ram {
                    // a resposta terminou na CPU: o modelo acompanha (o KV desta sessão já é de lá)
                    self.ir_para_ram(ctx)?;
                }
                Ok(r)
            })
        });
    }

    /// O que é igual no local e no online: registro do pedido, histórico, cancelamento, efêmero, o `Fim` ou o
    /// erro, a contagem de pedidos. `rodar` gera (com as ferramentas internas).
    fn gerar_com(
        &self,
        sessao: &RefSessao,
        mensagens: Vec<Mensagem>,
        pedido: PedidoGeracao,
        rodar: &mut dyn FnMut(&mut Sessao, &PedidoGeracao) -> Result<geracao::Resultado, Falha>,
    ) {
        let mut s = sessao.lock().unwrap();
        let sessao_id = if s.avulsa { String::new() } else { s.id.clone() };
        let t0 = crate::registro::agora_ms() as u64;
        // o conteúdo de um pedido online tem regra própria (retenção, desligar, limpar)
        let guarda = !self.online || self.comp.online.chamadas.guarda_conteudo();
        if self.online {
            self.comp.registro.marcar_online(&pedido.id, guarda);
        }
        let antes = s.mensagens.len();
        // a conversa inteira vem de novo a cada pedido: o registro fica com o que chegou depois da última resposta
        let novas = if pedido.conversa.is_some() { mensagens.iter().rposition(|m| m.papel == "assistant").map_or(0, |i| i + 1) } else { 0 };
        self.comp.registro.publicar(json!({
            "tipo": "pedido", "t": t0, "pedido_id": pedido.id, "origem": pedido.origem, "sessao": sessao_id,
            "modelo": self.chave, "sistema": s.system, "anteriores": antes, "mensagens": self.partes_para_depurar(&mensagens[novas..], guarda),
        }));
        match &pedido.conversa {
            Some(nova) => crate::conversa::recomecar(&mut s, nova, mensagens),
            None => s.acrescentar(mensagens),
        }
        if pedido.cancelado() {
            if pedido.efemero {
                s.mensagens.truncate(antes);
            }
            pedido.saida.fim(ex::Fim { pedido_id: pedido.id.clone(), sessao_id: sessao_id.clone(), motivo: "cancelado".into(), ..Default::default() });
            self.comp.registro.publicar(json!({ "tipo": "fim", "pedido_id": pedido.id, "motivo": "cancelado" }));
            self.medir(&pedido, &sessao_id, t0, None, Some(&Falha::nova(ex::CodigoErro::Cancelado, "cancelado na fila")), None);
            self.comp.encerrar_pedido(&pedido.id);
            return;
        }
        // a prioridade do processo só importa para as contas locais
        let alta = self.comp.config().prioridade_alta && !self.online;
        if alta {
            sistema::prioridade_alta(true);
        }
        let mut r = rodar(&mut s, &pedido);
        if let (Ok(res), Some(nova)) = (&r, &pedido.conversa) {
            crate::conversa::guardar_resposta(&mut s, &res.fim);
            if nova.resumo
                && res.fim.motivo != "cancelado"
                && let Err(e) = crate::conversa::gravar_memoria(&self.comp.dados.memorias(), &s.id, &self.modelo, &res.fim.texto)
            {
                self.comp.registro.publicar(json!({ "tipo": "erro", "pedido_id": pedido.id, "sessao": sessao_id, "mensagem": format!("a memória da conversa não foi gravada: {e}") }));
            }
        }
        // online: o que o provedor informou, somado nas rodadas das ferramentas internas
        let online = if self.online {
            let feitas = self.comp.online.chamadas.do_pedido(&pedido.id, t0);
            crate::online::chamadas::Medidas::somar(&feitas.iter().map(|c| &c.medidas).collect::<Vec<_>>())
        } else {
            None
        };
        if let (Ok(res), Some(o)) = (&mut r, &online)
            && let Some(m) = res.fim.metricas.as_mut()
        {
            m.online = Some(o.para_ex());
        }
        self.medir(&pedido, &sessao_id, t0, r.as_ref().ok().map(|x| &x.fim), r.as_ref().err(), online);
        if alta && self.comp.ocupados() <= 1 {
            sistema::prioridade_alta(false);
        }
        if pedido.efemero {
            s.mensagens.truncate(antes);
        }
        // livre ANTES do aviso: quem recebe o fim pode mandar o próximo quadro na mesma hora (`descartar_se_ocupado`)
        drop(s);
        self.comp.encerrar_pedido(&pedido.id);
        match r {
            Ok(res) => {
                let m = res.fim.metricas.clone().unwrap_or_default();
                self.comp.registro.publicar(json!({
                    "tipo": "fim", "pedido_id": pedido.id, "origem": pedido.origem, "sessao": sessao_id, "modelo": self.chave,
                    "motivo": res.fim.motivo, "texto": res.fim.texto, "pensamento": res.fim.pensamento, "metricas": m,
                    "chamadas": res.fim.chamadas, "usos": res.fim.usos,
                }));
                pedido.saida.fim(res.fim);
            }
            Err(f) => {
                if f.codigo == ex::CodigoErro::Cancelado {
                    pedido.saida.fim(ex::Fim { pedido_id: pedido.id.clone(), sessao_id: sessao_id.clone(), motivo: "cancelado".into(), ..Default::default() });
                } else {
                    pedido.saida.erro(f.para_erro(&pedido.id, &sessao_id));
                }
                self.comp.registro.publicar(json!({ "tipo": "erro", "pedido_id": pedido.id, "sessao": sessao_id, "mensagem": f.mensagem, "motivo": if f.codigo == ex::CodigoErro::Cancelado { "cancelado" } else { f.motivo.as_str() } }));
            }
        }
        self.mudar(|i| {
            i.pedidos += 1;
            i.ultimo_uso = Some(Instant::now());
        });
    }

    /// As mensagens novas do pedido para a Depuração: por papel, com a ferramenta a que respondem e as imagens (só o
    /// identificador; a miniatura fica na memória).
    fn partes_para_depurar(&self, mensagens: &[Mensagem], guarda: bool) -> Vec<Value> {
        use crate::sessao::ParteSessao;
        let mut todas = Vec::new();
        let v = mensagens
            .iter()
            .map(|m| {
                let midias: Vec<_> = m
                    .partes
                    .iter()
                    .filter_map(|p| match p {
                        ParteSessao::Imagem(i) => Some(i.clone()),
                        ParteSessao::Quadro { midia, .. } => Some(midia.clone()),
                        ParteSessao::Texto(_) => None,
                    })
                    .collect();
                let imagens: Vec<Value> =
                    midias.iter().map(|i| json!({ "id": format!("{:016x}", i.hash), "largura": i.largura, "altura": i.altura })).collect();
                todas.extend(midias);
                json!({ "papel": m.papel, "texto": m.texto_plano(), "imagens": imagens, "ferramenta": m.nome_ferramenta, "chamada_id": m.chamada_id })
            })
            .collect();
        if guarda {
            self.comp.miniaturas.guardar(todas);
        }
        v
    }

    /// A medida do pedido no histórico de desempenho (deu certo ou não).
    fn medir(&self, p: &PedidoGeracao, sessao: &str, t0: u64, fim: Option<&ex::Fim>, falha: Option<&Falha>, online: Option<crate::online::chamadas::Medidas>) {
        use crate::online::chamadas::resultado_do_motivo;
        let motivo = match falha {
            None if fim.is_some_and(|f| f.motivo == "cancelado") => "cancelado",
            None => "",
            Some(f) if f.codigo == ex::CodigoErro::Cancelado => "cancelado",
            Some(f) if f.motivo.is_empty() => "erro",
            Some(f) => f.motivo.as_str(),
        };
        self.comp.desempenho.guardar(crate::desempenho::Medida {
            inicio_unix_ms: t0,
            pedido_id: p.id.clone(),
            sessao: sessao.into(),
            origem: p.origem.clone(),
            modelo: self.modelo.clone(),
            dispositivo: self.dispositivo.clone(),
            provedor: if self.online { self.modelo.split(':').next().unwrap_or_default().into() } else { String::new() },
            resultado: resultado_do_motivo(motivo).into(),
            motivo: motivo.into(),
            erro: falha.map(|f| f.mensagem.clone()).unwrap_or_default(),
            fim: fim.map(|f| f.motivo.clone()).unwrap_or_default(),
            duracao_ms: p.chegada.elapsed().as_secs_f64() * 1000.0,
            numeros: fim.and_then(|f| f.metricas.as_ref()).map(crate::desempenho::Numeros::de),
            online,
        });
    }

    // ─── online ──────────────────────────────────────────────────────────────────────────────────

    /// O executor de um modelo online: nada a carregar; "carregar" confere chave e modelo no provedor; processar
    /// só guarda as mensagens (o provedor relê a conversa a cada pedido); as gerações rodam em paralelo (até
    /// `MAX_ONLINE_SIMULTANEOS`), cada uma na sua thread.
    fn executor_online(self: Arc<Self>) {
        loop {
            if self.ha_urgentes() {
                self.recusar_urgentes(&Falha::nova(
                    ex::CodigoErro::PedidoInvalido,
                    "o nível Escolher precisa de um modelo local: os modelos online não dão a probabilidade de cada opção",
                ));
                continue;
            }
            let Some(item) = self.proximo() else { continue };
            match item.tarefa {
                Tarefa::Residencia { alvo, aviso } => {
                    let r = if alvo == Residencia::Disco { Ok(()) } else { self.validar_online() };
                    if let Some(a) = aviso {
                        let _ = a.send(r);
                    }
                }
                Tarefa::Processar { sessao, pedido_id, saida, mensagens, abrir, reaproveitada, chegada, .. } => {
                    let mut s = sessao.lock().unwrap();
                    s.acrescentar(mensagens);
                    s.ultimo_uso = Instant::now();
                    let ms = chegada.elapsed().as_secs_f64() * 1000.0;
                    if item.cancelado.load(Ordering::Relaxed) {
                        saida.erro(Falha::nova(ex::CodigoErro::Cancelado, "a sessão foi fechada").para_erro(&pedido_id, &s.id));
                    } else if abrir {
                        saida.sessao_aberta(ex::SessaoAberta { pedido_id: pedido_id.clone(), sessao_id: s.id.clone(), modelo: s.modelo.clone(), reaproveitada, tokens_no_contexto: tokens_online(&s), ms });
                    } else {
                        saida.adicionado(ex::Adicionado { pedido_id: pedido_id.clone(), sessao_id: s.id.clone(), tokens_no_contexto: tokens_online(&s), ms, descartado: false });
                    }
                    drop(s);
                    self.comp.encerrar_pedido(&pedido_id);
                }
                Tarefa::Gerar { sessao, mensagens, pedido } => {
                    while self.ativos.load(Ordering::SeqCst) >= MAX_ONLINE_SIMULTANEOS {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    self.ativos.fetch_add(1, Ordering::SeqCst);
                    self.ocupada.store(true, Ordering::Relaxed);
                    self.comp.ocupados_mais(1);
                    let eu = self.clone();
                    let feito = std::thread::Builder::new().name(format!("online {}", self.chave)).spawn(move || {
                        let (s2, p2, comp) = (pedido.saida.clone(), pedido.id.clone(), eu.comp.clone());
                        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| eu.gerar_online(&sessao, mensagens, pedido)));
                        if r.is_err() {
                            s2.erro(Falha::interna("a geração online falhou").para_erro(&p2, ""));
                            comp.encerrar_pedido(&p2);
                        }
                        let resta = eu.ativos.fetch_sub(1, Ordering::SeqCst) - 1;
                        eu.ocupada.store(resta > 0, Ordering::Relaxed);
                        eu.comp.ocupados_mais(-1);
                    });
                    if feito.is_err() {
                        self.ativos.fetch_sub(1, Ordering::SeqCst);
                        self.comp.ocupados_mais(-1);
                    }
                }
            }
        }
    }

    /// "Carregar" um modelo online: o consentimento, a chave e o modelo conferidos no provedor.
    fn validar_online(&self) -> Result<(), Falha> {
        self.mudar(|i| {
            i.situacao = ex::Situacao::Carregando;
            i.etapa = "conferindo a chave e o modelo no provedor".into();
            i.progresso = 0.5;
            i.erro.clear();
        });
        let t0 = Instant::now();
        let r = self.comp.online.validar(&self.modelo);
        self.mudar(|i| {
            i.progresso = if r.is_ok() { 1.0 } else { 0.0 };
            match &r {
                Ok(()) => {
                    i.situacao = ex::Situacao::Online;
                    i.etapa = "pronto".into();
                    i.carregado_em_ms = t0.elapsed().as_secs_f64() * 1000.0;
                }
                Err(f) => {
                    i.situacao = ex::Situacao::Erro;
                    i.etapa.clear();
                    i.erro = f.mensagem.clone();
                }
            }
        });
        self.comp.registro.publicar(match &r {
            Ok(()) => json!({ "tipo": "modelo", "chave": self.chave, "acao": "pronto", "online": true, "ms": t0.elapsed().as_secs_f64() * 1000.0 }),
            Err(f) => json!({ "tipo": "erro", "modelo": self.chave, "mensagem": f.mensagem }),
        });
        r
    }

    fn gerar_online(&self, sessao: &RefSessao, mensagens: Vec<Mensagem>, pedido: PedidoGeracao) {
        let detalhe = self.comp.detalhe_da_origem(&pedido.origem);
        self.gerar_com(sessao, mensagens, pedido, &mut |s, pedido| {
            let r = self.gerar_com_internas(true, s, pedido, &mut |s| crate::online::gerar::gerar(&self.comp.online, &self.comp.registro, &self.modelo, s, pedido, detalhe));
            // a chave recusada (ou apagada) deixa o modelo em erro na tela; um pedido que deu certo limpa. Antes de a
            // resposta sair: quem a recebe já vê a situação nova
            let situacao = self.info().situacao;
            match r.as_ref().err() {
                None if situacao != ex::Situacao::Online => self.mudar(|i| {
                    i.situacao = ex::Situacao::Online;
                    i.erro.clear();
                }),
                Some(f) if matches!(f.motivo.as_str(), "chave_invalida" | "sem_chave" | "consentimento_online") => self.mudar(|i| {
                    i.situacao = ex::Situacao::Erro;
                    i.erro = f.mensagem.clone();
                }),
                _ => {}
            }
            r
        });
    }

    /// Mais sessões com KV vivo do que o permitido? descarta o KV das menos usadas (o histórico fica).
    fn limitar_sessoes(&self) {
        let max = self.comp.config().max_sessoes_por_modelo.max(1);
        let sessoes = self.comp.sessoes_da_instancia(&self.chave);
        let mut vivas: Vec<(Instant, RefSessao)> = sessoes
            .into_iter()
            .filter_map(|s| {
                let g = s.try_lock().ok()?;
                g.estado.is_some().then(|| (g.ultimo_uso, s.clone()))
            })
            .collect();
        if vivas.len() <= max {
            return;
        }
        vivas.sort_by_key(|(t, _)| *t);
        let sobra = vivas.len() - max;
        for (_, s) in vivas.into_iter().take(sobra) {
            if let Ok(mut g) = s.try_lock() {
                g.descartar_kv();
            }
        }
    }
}

/// Num modelo online não há KV local: o "contexto" é uma estimativa (4 caracteres por token, imagem ≈ 500).
fn tokens_online(s: &Sessao) -> u32 {
    let chars: usize = s.system.len() + s.mensagens.iter().map(|m| m.texto_plano().len() + m.pensamento.len()).sum::<usize>();
    let imagens = s.mensagens.iter().filter(|m| m.tem_midia()).count();
    (chars / 4 + imagens * 500) as u32
}
