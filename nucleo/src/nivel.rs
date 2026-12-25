//! O nível de um modelo LOCAL (baixo, médio, alto) pelo pico de memória, e a escolha por nível: em vez de um modelo, o
//! padrão de uma função pode ser `@baixo`, `@medio`, `@alto` ou `@automatico` (o maior nível que cabe agora).
//!
//! As funções (texto, transcrição, voz, 3D) só montam a lista de [`Candidato`]; as regras moram aqui.

use crate::saida::Falha;
use crate::sistema;
use protocolo::externo as ex;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

const GB: u64 = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Nivel {
    Baixo,
    Medio,
    Alto,
}

pub const NIVEIS: [Nivel; 3] = [Nivel::Baixo, Nivel::Medio, Nivel::Alto];

impl Nivel {
    pub fn nome(self) -> &'static str {
        match self {
            Nivel::Baixo => "baixo",
            Nivel::Medio => "medio",
            Nivel::Alto => "alto",
        }
    }

    /// O pico precisa ficar ABAIXO disto, na VRAM e na RAM (GB de 1024³, como a tela mostra).
    pub fn limite(self) -> u64 {
        match self {
            Nivel::Baixo => 5 * GB / 2,
            Nivel::Medio => 5 * GB,
            Nivel::Alto => 16 * GB,
        }
    }
}

/// O pico de memória de um modelo em uso.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Uso {
    pub vram: u64,
    pub ram: u64,
    /// medido nesta base de código; `false` = estimado
    pub medido: bool,
}

impl std::ops::Add for Uso {
    type Output = Uso;
    fn add(self, o: Uso) -> Uso {
        Uso { vram: self.vram + o.vram, ram: self.ram + o.ram, medido: self.medido && o.medido }
    }
}

impl Uso {
    /// O menor nível em que os dois picos cabem; `None` = passa do alto.
    pub fn nivel(&self) -> Option<Nivel> {
        NIVEIS.into_iter().find(|n| self.vram < n.limite() && self.ram < n.limite())
    }

    pub fn no_contrato(&self, cabe: Cabe) -> ex::UsoLocal {
        ex::UsoLocal {
            nivel: self.nivel().map(Nivel::nome).unwrap_or_default().into(),
            bytes_vram: self.vram,
            bytes_ram: self.ram,
            medido: self.medido,
            cabe: match cabe {
                Cabe::Agora => "agora",
                Cabe::SeLiberar => "se_liberar",
                Cabe::Nao => "nao",
            }
            .into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cabe {
    Agora,
    /// cabe na máquina, mas não com o que está aberto agora
    SeLiberar,
    Nao,
}

/// A memória da máquina que interessa a um modelo, crua: a RAM e a VRAM da placa em que ele roda.
#[derive(Clone, Copy, Debug, Default)]
pub struct Maquina {
    pub vram_total: u64,
    pub vram_livre: u64,
    pub ram_total: u64,
    /// a RAM disponível de verdade agora (`ullAvailPhys`)
    pub ram_livre: u64,
    /// quanto o Windows ainda deixa reservar (RAM + arquivo de paginação): a VRAM usada também conta aqui
    pub commit_livre: u64,
}

impl Maquina {
    /// `dispositivo`: `cpu` ou `gpu:N`.
    pub fn agora(dispositivo: &str) -> Self {
        let ram = memoria();
        let placa = dispositivo.strip_prefix("gpu:").and_then(|n| placas().into_iter().find(|p| p.indice.to_string() == n));
        let (vram_total, vram_livre) = placa.map(|p| (p.vram_total, p.vram_livre)).unwrap_or_default();
        Self { vram_total, vram_livre, ram_total: ram.total, ram_livre: ram.livre, commit_livre: ram.commit_livre }
    }
}

/// O que não é dos modelos.
#[derive(Clone, Debug, Default)]
pub struct Reserva {
    pub margem: Uso,
    pub jogo: Uso,
    /// os executáveis dos jogos: com um deles aberto, o uso dele já saiu da memória livre
    pub jogos: Vec<String>,
}

static RESERVA: RwLock<Reserva> = RwLock::new(Reserva { margem: ZERO, jogo: ZERO, jogos: Vec::new() });
const ZERO: Uso = Uso { vram: 0, ram: 0, medido: false };

/// A reserva da configuração vale para o processo todo (há um motor por processo).
pub fn reservar(r: Reserva) {
    *RESERVA.write().unwrap() = r;
}

static USAR_RAM: AtomicBool = AtomicBool::new(true);
static FOLGA_CONVERSA: AtomicU64 = AtomicU64::new(2 << 30);

/// O que fazer quando a placa enche (configuração): `usar_ram` e a VRAM que uma conversa deixa livre.
pub fn placa_cheia(usar_ram: bool, folga_conversa_mb: u32) {
    USAR_RAM.store(usar_ram, Ordering::Relaxed);
    FOLGA_CONVERSA.store(u64::from(folga_conversa_mb) << 20, Ordering::Relaxed);
}

pub fn usar_ram() -> bool {
    USAR_RAM.load(Ordering::Relaxed)
}

pub fn folga_conversa() -> u64 {
    FOLGA_CONVERSA.load(Ordering::Relaxed)
}

/// O jogo aberto agora, entre os da reserva. Conferido no máximo a cada 2 s.
fn jogo_aberto(jogos: &[String]) -> String {
    static ULTIMO: Mutex<Option<(Instant, Vec<String>, String)>> = Mutex::new(None);
    let mut u = ULTIMO.lock().unwrap();
    if let Some((t, quais, achado)) = u.as_ref()
        && t.elapsed() < Duration::from_secs(2)
        && quais == jogos
    {
        return achado.clone();
    }
    let achado = sistema::processo_aberto(jogos).unwrap_or_default();
    *u = Some((Instant::now(), jogos.to_vec(), achado.clone()));
    achado
}

// ─── a memória que outro programa reservou (rpc Reservar) ─────────────────────────────────────────

/// Um pedido de memória de um jogo ou programa, enquanto o fluxo dele estiver aberto.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Reservada {
    pub id: u64,
    pub cliente: String,
    /// `None` = só RAM
    pub placa: Option<u32>,
    pub vram: u64,
    pub ram: u64,
    pub atendida: bool,
    pub esperando: String,
}

#[derive(Default)]
struct Reservas {
    ultimo: u64,
    abertas: Vec<Reservada>,
    /// o que os outros programas já usavam de cada placa quando a primeira reserva dela chegou
    fora_vram: BTreeMap<u32, u64>,
    fora_ram: u64,
}

static RESERVAS: Mutex<Reservas> = Mutex::new(Reservas { ultimo: 0, abertas: Vec::new(), fora_vram: BTreeMap::new(), fora_ram: 0 });

/// Vale enquanto existir: soltar devolve a memória na hora.
pub struct Arrendamento(u64);

impl Arrendamento {
    pub fn novo(cliente: &str, placa: Option<u32>, vram: u64, ram: u64) -> Self {
        let (na_placa, de_fora) = (placa.and_then(fora_da_placa), fora_da_ram());
        let mut r = RESERVAS.lock().unwrap();
        if r.abertas.is_empty() {
            r.fora_ram = de_fora;
        }
        if let (Some(i), Some(fora)) = (placa, na_placa)
            && !r.abertas.iter().any(|x| x.placa == Some(i))
        {
            r.fora_vram.insert(i, fora);
        }
        r.ultimo += 1;
        let id = r.ultimo;
        r.abertas.push(Reservada { id, cliente: cliente.into(), placa, vram, ram, ..Default::default() });
        Self(id)
    }

    /// O que a tela mostra (e o que faz a voz sair da memória ao terminar uma fala).
    pub fn anotar(&self, atendida: bool, esperando: &str) {
        if let Some(x) = RESERVAS.lock().unwrap().abertas.iter_mut().find(|x| x.id == self.0) {
            (x.atendida, x.esperando) = (atendida, esperando.into());
        }
    }
}

impl Drop for Arrendamento {
    fn drop(&mut self) {
        let mut r = RESERVAS.lock().unwrap();
        r.abertas.retain(|x| x.id != self.0);
        let vivas: Vec<u32> = r.abertas.iter().filter_map(|x| x.placa).collect();
        r.fora_vram.retain(|i, _| vivas.contains(i));
    }
}

pub fn reservas() -> Vec<Reservada> {
    RESERVAS.lock().unwrap().abertas.clone()
}

/// O primeiro programa com memória reservada; vazio = nenhum.
pub fn quem_reservou() -> String {
    RESERVAS.lock().unwrap().abertas.first().map(|x| x.cliente.clone()).unwrap_or_default()
}

/// Alguma reserva ainda espera memória? Quem termina um trabalho agora sai da memória.
pub fn reserva_esperando() -> bool {
    RESERVAS.lock().unwrap().abertas.iter().any(|x| !x.atendida)
}

/// O que ainda falta o dono usar do que reservou: o que os outros programas passaram a ocupar desde a reserva é dele, e já saiu
/// da memória livre.
fn resta(reservado: u64, fora_agora: Option<u64>, fora_antes: Option<u64>) -> u64 {
    match (fora_agora, fora_antes) {
        (Some(agora), Some(antes)) => reservado.saturating_sub(agora.saturating_sub(antes)),
        // sem medida, o lado seguro: nada foi usado ainda
        _ => reservado,
    }
}

/// O que os outros programas ocupam da placa; `None` = não deu para medir a parte do motor.
fn fora_da_placa(indice: u32) -> Option<u64> {
    let p = sistema::placas().into_iter().find(|p| p.indice == indice)?;
    let motor = *sistema::uso_do_motor().vram.get(&indice)?;
    Some(p.vram_total.saturating_sub(p.vram_livre).saturating_sub(motor))
}

fn fora_da_ram() -> u64 {
    let m = sistema::memoria();
    m.total.saturating_sub(m.livre).saturating_sub(sistema::uso_do_motor().ram)
}

pub fn resta_vram(indice: u32) -> u64 {
    let (soma, antes) = {
        let r = RESERVAS.lock().unwrap();
        (r.abertas.iter().filter(|x| x.placa == Some(indice)).map(|x| x.vram).sum::<u64>(), r.fora_vram.get(&indice).copied())
    };
    if soma == 0 { 0 } else { resta(soma, fora_da_placa(indice), antes) }
}

pub fn resta_ram() -> u64 {
    let (soma, antes) = {
        let r = RESERVAS.lock().unwrap();
        (r.abertas.iter().map(|x| x.ram).sum::<u64>(), r.fora_ram)
    };
    if soma == 0 { 0 } else { resta(soma, Some(fora_da_ram()), Some(antes)) }
}

thread_local! {
    static SEM_RESERVA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Roda `f` como se ninguém tivesse reservado: diz se a falta de memória é só da reserva.
fn sem_reserva<T>(f: impl FnOnce() -> T) -> T {
    struct Volta(bool);
    impl Drop for Volta {
        fn drop(&mut self) {
            SEM_RESERVA.with(|x| x.set(self.0));
        }
    }
    let _volta = Volta(SEM_RESERVA.with(|x| x.replace(true)));
    f()
}

/// As placas com a memória livre PARA O MOTOR: o que foi reservado por outro programa e ainda não foi usado não conta.
pub fn placas() -> Vec<sistema::Placa> {
    let mut v = sistema::placas();
    if !SEM_RESERVA.with(|x| x.get()) {
        v.iter_mut().for_each(|p| p.vram_livre = p.vram_livre.saturating_sub(resta_vram(p.indice)));
    }
    v
}

/// A RAM do mesmo jeito. O limite do Windows conta a RAM e a placa juntas.
pub fn memoria() -> sistema::Memoria {
    let mut m = sistema::memoria();
    if !SEM_RESERVA.with(|x| x.get()) && !quem_reservou().is_empty() {
        let ram = resta_ram();
        let vram: u64 = sistema::placas().iter().map(|p| resta_vram(p.indice)).sum();
        m.livre = m.livre.saturating_sub(ram);
        m.commit_livre = m.commit_livre.saturating_sub(ram + vram);
    }
    m
}

/// Um modelo que ficou carregado sem ninguém usando agora.
pub trait Parado: Send + Sync {
    /// Sai da memória. `false` = não havia nada, ou está em uso.
    fn soltar(&self) -> bool;
}

static PARADOS: Mutex<Vec<std::sync::Weak<dyn Parado>>> = Mutex::new(Vec::new());

pub fn registrar_parado<T: Parado + 'static>(x: &std::sync::Arc<T>) {
    let fraco: std::sync::Weak<T> = std::sync::Arc::downgrade(x);
    let mut l = PARADOS.lock().unwrap();
    l.retain(|p| p.strong_count() > 0);
    l.push(fraco);
}

/// Tira da memória os que estão carregados e parados: o que vai rodar agora vem antes. `true` = algum saiu.
pub fn soltar_parados() -> bool {
    let l: Vec<_> = PARADOS.lock().unwrap().iter().filter_map(std::sync::Weak::upgrade).collect();
    l.iter().filter(|p| p.soltar()).count() > 0
}

/// Escolhe onde rodar (`escolher`, que falha com `sem_memoria`). Quando só falta o que outro programa reservou, espera ele usar
/// ou soltar, avisando por quem; as outras faltas voltam na hora.
pub fn esperar_memoria<T>(parar: &dyn Fn() -> bool, avisar: &dyn Fn(&str), escolher: impl Fn() -> Result<T, Falha>) -> Result<T, Falha> {
    loop {
        let f = match escolher() {
            Err(f) if f.motivo == "sem_memoria" => f,
            r => return r,
        };
        if soltar_parados() {
            // o driver devolve a memória um instante depois de o programa sair
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        let quem = quem_reservou();
        if quem.is_empty() || sem_reserva(&escolher).is_err() {
            return Err(f);
        }
        if parar() {
            return Err(Falha::nova(ex::CodigoErro::Cancelado, "cancelada enquanto esperava memória"));
        }
        avisar(&format!("esperando a memória reservada por {quem}"));
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
thread_local! {
    /// A máquina que [`Conta::agora`] vê nesta thread: o teste não depende da memória livre de onde roda.
    pub(crate) static MAQUINA_DE_TESTE: std::cell::Cell<Option<Maquina>> = const { std::cell::Cell::new(None) };
}

/// A conta de uma das memórias: `sobra = livre + do_motor − margem − jogo − outros`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Lado {
    pub livre: u64,
    /// já é nosso e vai sair (ou é o próprio que se está contando)
    pub do_motor: u64,
    pub margem: u64,
    /// 0 com o jogo aberto: o uso dele já não está no livre
    pub jogo: u64,
    /// guardado para o que o motor ainda vai carregar
    pub outros: u64,
    pub sobra: u64,
    /// o máximo que sobraria com tudo fechado, menos o jogo
    pub maximo: u64,
}

/// Quanto dá para um modelo (ou um conjunto) usar agora.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Conta {
    pub vram: Lado,
    pub ram: Lado,
    /// a sobra do limite de reserva do Windows, para a RAM e a VRAM juntas
    pub commit: u64,
    /// o executável aberto; vazio = nenhum dos configurados
    pub jogo_aberto: String,
}

impl Conta {
    pub fn agora(dispositivo: &str, do_motor: &Uso, outros: &Uso) -> Self {
        #[cfg(test)]
        if let Some(m) = MAQUINA_DE_TESTE.get() {
            return Self::calcular(&m, &Reserva::default(), String::new(), do_motor, outros);
        }
        let r = RESERVA.read().unwrap().clone();
        // quem pediu a memória pelo contrato é o jogo: a reserva fixa da configuração não se soma à dele
        let aberto = Some(jogo_aberto(&r.jogos)).filter(|j| !j.is_empty()).unwrap_or_else(quem_reservou);
        Self::calcular(&Maquina::agora(dispositivo), &r, aberto, do_motor, outros)
    }

    /// A conta em si, sem olhar a máquina.
    pub fn calcular(m: &Maquina, r: &Reserva, jogo_aberto: String, do_motor: &Uso, outros: &Uso) -> Self {
        let jogo = if jogo_aberto.is_empty() { r.jogo } else { ZERO };
        let lado = |livre: u64, total: u64, de: fn(&Uso) -> u64| Lado {
            livre,
            do_motor: de(do_motor),
            margem: de(&r.margem),
            jogo: de(&jogo),
            outros: de(outros),
            sobra: (livre + de(do_motor)).saturating_sub(de(&r.margem) + de(&jogo) + de(outros)),
            maximo: total.saturating_sub(de(&r.margem) + de(&r.jogo)),
        };
        let soma = |u: &Uso| u.vram + u.ram;
        Self {
            vram: lado(m.vram_livre, m.vram_total, |u| u.vram),
            ram: lado(m.ram_livre, m.ram_total, |u| u.ram),
            commit: (m.commit_livre + soma(do_motor)).saturating_sub(r.margem.ram + soma(&jogo) + soma(outros)),
            jogo_aberto,
        }
    }

    /// `carregado`: já está na memória, então cabe.
    pub fn cabe(&self, u: &Uso, carregado: bool) -> Cabe {
        let em = |vram: u64, ram: u64| (u.vram == 0 || u.vram <= vram) && u.ram <= ram;
        match () {
            _ if carregado || (em(self.vram.sobra, self.ram.sobra) && u.vram + u.ram <= self.commit) => Cabe::Agora,
            _ if em(self.vram.maximo, self.ram.maximo) => Cabe::SeLiberar,
            _ => Cabe::Nao,
        }
    }
}

/// Um modelo que pode ser escolhido pelo nível.
#[derive(Clone, Debug)]
pub struct Candidato {
    pub nome: String,
    pub uso: Uso,
    pub cabe: Cabe,
    /// baixado e em condição de rodar
    pub pronto: bool,
    /// já está na memória
    pub carregado: bool,
    /// desempata dentro do nível: o maior ganha
    pub preferencia: u32,
}

/// O nome é uma escolha por nível, e não um modelo?
pub fn por_nivel(nome: &str) -> bool {
    nome.starts_with('@')
}

/// `@baixo` | `@medio` | `@alto` → o nível; `@automatico` → `None`.
pub fn ler(nome: &str) -> Result<Option<Nivel>, String> {
    if nome == "@automatico" {
        return Ok(None);
    }
    NIVEIS
        .into_iter()
        .find(|n| nome.strip_prefix('@') == Some(n.nome()))
        .map(Some)
        .ok_or_else(|| format!("nível desconhecido: \"{nome}\" (use @automatico, @baixo, @medio ou @alto)"))
}

/// Por que uma escolha por nível não achou modelo.
pub fn sem_modelo(nome: &str) -> String {
    match nome.strip_prefix('@') {
        Some("automatico") => "nenhum modelo local baixado cabe na memória livre agora".into(),
        n => format!("nenhum modelo local do nível {} está pronto e cabe na memória livre agora", n.unwrap_or(nome)),
    }
}

/// `anterior`: o que esta mesma escolha deu da última vez. Enquanto ele estiver carregado, continua: trocar a cada
/// variação da memória livre carregaria um segundo modelo no meio do jogo.
fn escolher<'a>(nivel: Option<Nivel>, lista: &'a [Candidato], anterior: Option<&str>) -> Option<&'a Candidato> {
    let serve = |c: &&Candidato| c.pronto && c.cabe == Cabe::Agora && c.uso.nivel().is_some_and(|n| nivel.is_none_or(|q| q == n));
    let mantido = lista.iter().filter(serve).find(|c| c.carregado && Some(c.nome.as_str()) == anterior);
    mantido.or_else(|| lista.iter().filter(serve).max_by_key(|c| (c.uso.nivel(), c.carregado, c.preferencia)))
}

/// As escolhas por nível de uma função e o que cada uma deu.
#[derive(Default)]
pub struct Escolhas(Mutex<HashMap<String, String>>);

impl Escolhas {
    /// O modelo que `nome` quer dizer agora: ele mesmo ou, se é um nível, o que couber. `lista` só é montada no segundo caso.
    pub fn resolver(&self, nome: &str, lista: impl FnOnce() -> Vec<Candidato>) -> Option<String> {
        if !por_nivel(nome) {
            return Some(nome.into());
        }
        let nivel = ler(nome).ok()?;
        let lista = lista();
        let mut g = self.0.lock().unwrap();
        let achado = escolher(nivel, &lista, g.get(nome).map(String::as_str)).map(|c| c.nome.clone());
        match &achado {
            Some(m) => g.insert(nome.into(), m.clone()),
            None => g.remove(nome),
        };
        achado
    }

    /// O que a última resolução deu, sem conferir a memória de novo.
    pub fn ultima(&self, nome: &str) -> Option<String> {
        if por_nivel(nome) { self.0.lock().unwrap().get(nome).cloned() } else { Some(nome.into()) }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_reserva_desconta_so_o_que_o_dono_ainda_nao_usou() {
        // reservou 6, ninguém usou: faltam 6
        assert_eq!(resta(6 * GB, Some(2 * GB), Some(2 * GB)), 6 * GB);
        // o jogo já ocupou 4: a memória livre caiu, faltam 2
        assert_eq!(resta(6 * GB, Some(6 * GB), Some(2 * GB)), 2 * GB);
        assert_eq!(resta(6 * GB, Some(9 * GB), Some(2 * GB)), 0, "usou mais do que pediu");
        // outro programa fechou: continua reservado inteiro
        assert_eq!(resta(6 * GB, Some(GB), Some(2 * GB)), 6 * GB);
        // sem como medir, nada é dado como usado
        assert_eq!(resta(6 * GB, None, Some(2 * GB)), 6 * GB);
    }

    #[test]
    fn soltar_o_arrendamento_devolve_na_hora() {
        // sem placa: não depende da máquina nem muda a conta dos outros testes
        let a = Arrendamento::novo("jogo-de-teste", None, 0, 0);
        assert!(reservas().iter().any(|r| r.cliente == "jogo-de-teste" && !r.atendida));
        a.anotar(true, "");
        assert!(reservas().iter().any(|r| r.cliente == "jogo-de-teste" && r.atendida));
        drop(a);
        assert!(!reservas().iter().any(|r| r.cliente == "jogo-de-teste"));
    }

    fn uso(vram: f64, ram: f64) -> Uso {
        Uso { vram: (vram * GB as f64) as u64, ram: (ram * GB as f64) as u64, medido: true }
    }

    fn conta(m: &Maquina) -> Conta {
        Conta::calcular(m, &Reserva::default(), String::new(), &ZERO, &ZERO)
    }

    fn c(nome: &str, u: Uso, livre: &Maquina, carregado: bool, preferencia: u32) -> Candidato {
        Candidato { nome: nome.into(), uso: u, cabe: conta(livre).cabe(&u, carregado), pronto: true, carregado, preferencia }
    }

    fn maquina(vram_livre: u64, ram_livre: u64) -> Maquina {
        Maquina { vram_total: 12 * GB, vram_livre: vram_livre * GB, ram_total: 32 * GB, ram_livre: ram_livre * GB, commit_livre: 60 * GB }
    }

    #[test]
    fn o_nivel_sai_do_maior_dos_dois_picos() {
        assert_eq!(uso(0.0, 2.4).nivel(), Some(Nivel::Baixo));
        assert_eq!(uso(2.5, 0.1).nivel(), Some(Nivel::Medio)); // o limite é "menor que"
        assert_eq!(uso(1.0, 5.0).nivel(), Some(Nivel::Alto));
        assert_eq!(uso(5.7, 3.0).nivel(), Some(Nivel::Alto));
        assert_eq!(uso(16.0, 1.0).nivel(), None);
    }

    #[test]
    fn cabe_agora_se_liberar_ou_nunca() {
        let m = maquina(3, 20);
        assert_eq!(conta(&m).cabe(&uso(2.0, 2.0), false), Cabe::Agora);
        assert_eq!(conta(&m).cabe(&uso(5.0, 2.0), false), Cabe::SeLiberar);
        assert_eq!(conta(&m).cabe(&uso(5.0, 2.0), true), Cabe::Agora);
        assert_eq!(conta(&m).cabe(&uso(14.0, 2.0), false), Cabe::Nao);
        // só na CPU: a máquina não precisa de placa
        assert_eq!(conta(&Maquina { vram_total: 0, vram_livre: 0, ..m }).cabe(&uso(0.0, 2.0), false), Cabe::Agora);
        // há RAM e VRAM, mas o Windows não deixa reservar as duas
        assert_eq!(conta(&Maquina { commit_livre: 3 * GB, ..m }).cabe(&uso(2.0, 2.0), false), Cabe::SeLiberar);
    }

    #[test]
    fn a_conta_da_memoria() {
        // 16 GB com 10 livres, placa de 8 GB com 7,5 livres
        let m = Maquina { vram_total: 8 * GB, vram_livre: uso(7.5, 0.0).vram, ram_total: 16 * GB, ram_livre: 10 * GB, commit_livre: 20 * GB };
        let r = Reserva { margem: uso(0.5, 1.5), jogo: uso(4.0, 2.5), jogos: vec!["jogo.exe".into()] };
        let gb = |b: u64| b as f64 / GB as f64;
        let fechado = Conta::calcular(&m, &r, String::new(), &ZERO, &ZERO);
        assert_eq!((gb(fechado.vram.sobra), gb(fechado.ram.sobra), gb(fechado.commit)), (3.0, 6.0, 12.0));
        // o jogo abriu: o livre já caiu, e a reserva dele não é descontada outra vez
        let com_jogo = Maquina { vram_livre: uso(3.5, 0.0).vram, ram_livre: uso(0.0, 7.5).ram, ..m };
        let aberto = Conta::calcular(&com_jogo, &r, "jogo.exe".into(), &ZERO, &ZERO);
        assert_eq!((gb(aberto.vram.sobra), gb(aberto.ram.sobra)), (3.0, 6.0));
        assert_eq!((aberto.vram.jogo, aberto.ram.jogo), (0, 0));
        // o que é do motor e vai sair volta; o que ele ainda vai carregar sai
        let c = Conta::calcular(&m, &r, String::new(), &uso(2.0, 3.0), &uso(0.0, 1.0));
        assert_eq!((gb(c.vram.sobra), gb(c.ram.sobra)), (5.0, 8.0));
        // sem memória, sobra zero (e não um número enorme)
        let c = Conta::calcular(&Maquina { ram_livre: GB, vram_livre: 0, ..m }, &r, String::new(), &ZERO, &ZERO);
        assert_eq!((c.vram.sobra, c.ram.sobra), (0, 0));
    }

    #[test]
    fn o_automatico_pega_o_maior_que_cabe_e_nao_fica_trocando() {
        let e = Escolhas::default();
        let lista = |m: Maquina, carregado: &'static str| {
            move || {
                [("p", uso(1.0, 1.0), 9), ("m1", uso(3.0, 3.0), 1), ("m2", uso(4.0, 4.0), 5), ("g", uso(8.0, 8.0), 0)]
                    .map(|(n, u, p)| c(n, u, &m, n == carregado, p))
                    .to_vec()
            }
        };
        let auto = |m: Maquina, carregado| e.resolver("@automatico", lista(m, carregado));
        assert_eq!(auto(maquina(11, 20), "").as_deref(), Some("g"));
        assert_eq!(auto(maquina(5, 20), "").as_deref(), Some("m2"));
        // o m2 carregou e a memória livre caiu; depois o jogo fechou: fica nele
        assert_eq!(auto(maquina(1, 20), "m2").as_deref(), Some("m2"));
        assert_eq!(auto(maquina(11, 20), "m2").as_deref(), Some("m2"));
        // saiu da memória: vale de novo o maior
        assert_eq!(auto(maquina(11, 20), "").as_deref(), Some("g"));
        assert_eq!(auto(maquina(0, 20), ""), None);
        assert_eq!(e.ultima("@automatico"), None);
        // no nível pedido, o que já está carregado ganha do preferido
        assert_eq!(e.resolver("@medio", lista(maquina(11, 20), "m1")).as_deref(), Some("m1"));
        assert_eq!(e.resolver("@baixo", lista(maquina(11, 20), "")).as_deref(), Some("p"));
        assert_eq!(e.resolver("um-modelo", Vec::new).as_deref(), Some("um-modelo"));
    }

    #[test]
    fn nivel_sem_modelo_fica_vazio() {
        let e = Escolhas::default();
        let lista = || vec![c("p", uso(1.0, 1.0), &maquina(11, 20), false, 0)];
        assert_eq!(e.resolver("@alto", lista), None);
        assert_eq!(e.resolver("@automatico", || lista().into_iter().map(|c| Candidato { pronto: false, ..c }).collect()), None);
        assert!(ler("@enorme").is_err() && ler("@automatico") == Ok(None));
    }
}
