//! Configuração do motor (`dados/config.json`) e as pastas de dados.
//!
//! Dados ao lado do executável (`<pasta do exe>/dados`), com recuo para
//! a pasta que a pessoa escolheu na primeira abertura (pastas.rs). `--dados <pasta>` usa outra.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Onde o modelo fica entre um pedido e outro.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Residencia {
    /// Fora da memória: carrega no primeiro pedido.
    Disco,
    /// Pesos na RAM. Na CPU já responde; na GPU sobe para a placa no primeiro pedido.
    #[default]
    Ram,
    /// Pesos na placa, aquecidos: responde na hora.
    Vram,
}

impl Residencia {
    pub fn nome(self) -> &'static str {
        match self {
            Residencia::Disco => "disco",
            Residencia::Ram => "ram",
            Residencia::Vram => "vram",
        }
    }
}

/// Formato dos pesos na memória.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PrecisaoPesos {
    /// blocos de 32 int8 + escala: metade da memória do bf16 e decode ~1,4–1,6× mais rápido; o token
    /// escolhido é o mesmo em ~100% das posições (medido no Gemma 4 E2B e no Qwen3.5)
    #[default]
    Q8,
    /// como vieram do arquivo (bf16)
    Original,
    /// blocos de 32 inteiros de 6 bits + escala: ~41% da memória do bf16 (o Q8 fica em ~53%). A conversão é feita
    /// ao carregar; o arquivo no disco não muda. EXPERIMENTAL: qualidade e velocidade ainda não medidas
    Q6,
}

impl PrecisaoPesos {
    /// Os que dá para escolher neste motor (o Q6 pode estar desligado: `motor::formatos::Q6_LIGADO`).
    pub fn disponiveis() -> Vec<Self> {
        [Self::Q8, Self::Original, Self::Q6].into_iter().filter(|p| *p != Self::Q6 || motor::formatos::q6_ligado()).collect()
    }
    pub fn motor(self) -> motor::Precisao {
        match self {
            PrecisaoPesos::Q8 => motor::Precisao::Q8,
            PrecisaoPesos::Original => motor::Precisao::Original,
            PrecisaoPesos::Q6 => motor::Precisao::Q6,
        }
    }
    pub fn nome(self) -> &'static str {
        match self {
            PrecisaoPesos::Q8 => "q8",
            PrecisaoPesos::Original => "original",
            PrecisaoPesos::Q6 => "q6",
        }
    }
}

/// Formato do cache KV (o que a atenção guarda de cada token da conversa) na memória. É separado do formato dos
/// pesos: qualquer combinação vale. Só o cache KV muda; estados recorrentes e de convolução (Qwen3.5, LFM)
/// continuam em f32.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FormatoCache {
    /// sem perda, 4 bytes por valor: o de sempre
    #[default]
    F32,
    /// metade do f32: cada valor arredondado para bf16
    Bf16,
    /// blocos de 32 int8 + escala: ~27% do f32
    Q8,
    /// blocos de 32 inteiros de 6 bits + escala: ~20% do f32. EXPERIMENTAL, como o Q6 dos pesos
    Q6,
}

impl FormatoCache {
    /// Os que dá para escolher neste motor. Um modelo ainda pode recusar o Q8 e o Q6 (`motor::conferir_formatos`).
    pub fn disponiveis() -> Vec<Self> {
        [Self::F32, Self::Bf16, Self::Q8, Self::Q6].into_iter().filter(|c| *c != Self::Q6 || motor::formatos::q6_ligado()).collect()
    }
    pub fn motor(self) -> motor::FormatoCache {
        match self {
            FormatoCache::F32 => motor::FormatoCache::F32,
            FormatoCache::Bf16 => motor::FormatoCache::Bf16,
            FormatoCache::Q8 => motor::FormatoCache::Q8,
            FormatoCache::Q6 => motor::FormatoCache::Q6,
        }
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

/// Configuração de um modelo: onde roda, onde fica e em que formato.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ConfigModelo {
    /// `cpu`, `gpu:0`, `gpu:1`…
    pub dispositivo: String,
    pub residencia: Residencia,
    /// Carrega ao abrir o app (na residência escolhida).
    pub pre_carregar: bool,
    pub precisao: PrecisaoPesos,
    /// formato do cache KV; ausente numa config antiga = f32
    pub cache: FormatoCache,
    pub tabela: Tabela,
}

impl Default for ConfigModelo {
    fn default() -> Self {
        let dispositivo = crate::sistema::dispositivo_preferido();
        let residencia = if dispositivo == "cpu" { Residencia::Ram } else { Residencia::Vram };
        Self { dispositivo, residencia, pre_carregar: false, precisao: PrecisaoPesos::Q8, cache: FormatoCache::F32, tabela: Tabela::Auto }
    }
}

/// Quando as ferramentas internas (calculadora, calendário, busca na web) entram nos pedidos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModoFerramentas {
    /// nunca: o modelo não as vê (o campo `ferramentas_internas` do pedido é ignorado)
    #[default]
    Desativado,
    /// só as que o pedido listar em `ferramentas_internas` (sem o campo, nenhuma)
    SobDemanda,
    /// todas as ligadas, a menos que o pedido liste outras (lista vazia = nenhuma)
    Padrao,
}

impl ModoFerramentas {
    pub fn nome(self) -> &'static str {
        match self {
            ModoFerramentas::Desativado => "desativado",
            ModoFerramentas::SobDemanda => "sob_demanda",
            ModoFerramentas::Padrao => "padrao",
        }
    }
}

/// As ferramentas internas: o modo e quais estão ligadas.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ConfigFerramentas {
    pub modo: ModoFerramentas,
    pub calculadora: bool,
    pub calendario: bool,
    /// a única que sai para a internet (Wikipedia e DuckDuckGo)
    pub busca_web: bool,
}

impl Default for ConfigFerramentas {
    fn default() -> Self {
        Self { modo: ModoFerramentas::Desativado, calculadora: true, calendario: true, busca_web: true }
    }
}

impl ConfigFerramentas {
    pub fn ligada(&self, nome: &str) -> bool {
        match nome {
            crate::internas::CALCULADORA => self.calculadora,
            crate::internas::CALENDARIO => self.calendario,
            crate::internas::BUSCA => self.busca_web,
            _ => false,
        }
    }
}

/// Nível de detalhe padrão de cada origem de pedido.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NivelDetalhe {
    #[default]
    Nenhum,
    Basico,
    Depuracao,
}

/// O modelo de uma função (ou um nível: `@automatico`, `@alto`…, ver `nivel.rs`) e quem assume quando ele não está
/// disponível. Vazio = nenhum.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Padrao {
    pub modelo: String,
    pub reserva: String,
}

/// O padrão de cada função que não é o texto (o do texto é `modelo_padrao` + `reserva_local`, como sempre foi: um
/// `config.json` antigo vale igual, e um motor antigo ainda lê o novo).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Padroes {
    pub transcricao: Padrao,
    pub voz: Padrao,
    #[serde(rename = "3d")]
    pub tresd: Padrao,
    pub imagem: Padrao,
    pub musica: Padrao,
    pub efeito: Padrao,
    pub movimento: Padrao,
    pub video: Padrao,
}

impl Default for Padroes {
    fn default() -> Self {
        let recomendado = crate::fala::MODELOS[0].nome.to_string();
        // as outras começam sem padrão: vale o primeiro modelo baixado que faz o que se pede
        Self {
            transcricao: Padrao { modelo: recomendado, reserva: String::new() },
            voz: Padrao::default(),
            tresd: Padrao::default(),
            imagem: Padrao::default(),
            musica: Padrao::default(),
            efeito: Padrao::default(),
            movimento: Padrao::default(),
            video: Padrao::default(),
        }
    }
}

/// O que os modelos deixam livre ao decidir o que carregar (a conta está em `nivel::Conta`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ReservaMemoria {
    pub margem_vram_mb: u32,
    pub margem_ram_mb: u32,
    /// só entra na conta com o jogo fechado: aberto, o uso dele já saiu da memória livre
    pub jogo_vram_mb: u32,
    pub jogo_ram_mb: u32,
    /// os executáveis que dizem que o jogo está aberto
    pub jogos: Vec<String>,
}

/// A lista de fábrica até o protocolo 7.
const JOGOS_ATE_V7: [&str; 6] = ["SkyrimSE.exe", "Cyberpunk2077.exe", "witcher3.exe", "bg3.exe", "bg3_dx11.exe", "VRChat.exe"];
const JOGOS_DA_EVENGIA: [&str; 2] = ["evengia-runtime.exe", "evengia-editor.exe"];

impl Default for ReservaMemoria {
    fn default() -> Self {
        let jogos = JOGOS_ATE_V7.iter().chain(&JOGOS_DA_EVENGIA).map(|j| j.to_string()).collect();
        Self { margem_vram_mb: 512, margem_ram_mb: 1536, jogo_vram_mb: 4096, jogo_ram_mb: 2560, jogos }
    }
}

impl ReservaMemoria {
    /// Quem nunca mexeu na lista de fábrica ganha os jogos novos dela; uma lista mudada pela pessoa fica como está.
    fn atualizar_jogos(&mut self) {
        if self.jogos == JOGOS_ATE_V7 {
            self.jogos = Self::default().jogos;
        }
    }

    pub fn em_bytes(&self) -> crate::nivel::Reserva {
        let uso = |vram: u32, ram: u32| crate::nivel::Uso { vram: u64::from(vram) << 20, ram: u64::from(ram) << 20, medido: true };
        crate::nivel::Reserva { margem: uso(self.margem_vram_mb, self.margem_ram_mb), jogo: uso(self.jogo_vram_mb, self.jogo_ram_mb), jogos: self.jogos.clone() }
    }
}

/// Onde fica a tabela por camada do Gemma 4 (nos outros modelos, não muda nada).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tabela {
    /// na RAM, se couber com folga na hora de carregar; senão, no disco
    #[default]
    Auto,
    Ram,
    /// lida a cada token: metade da RAM
    Disco,
}

pub const FUNCOES: [&str; 9] = ["texto", "transcricao", "voz", "3d", "imagem", "musica", "efeito", "movimento", "video"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Pasta dos modelos; vazio = `<dados>/modelos`.
    pub pasta_modelos: String,
    /// Endereço TCP do gRPC externo; vazio = desligado.
    pub tcp: String,
    /// Nome do named pipe do gRPC externo (`\\.\pipe\<nome>`); vazio = desligado.
    pub pipe: String,
    /// Endereço da API HTTP no formato da OpenAI (VS Code e outros programas); vazio = desligada.
    pub http: String,
    /// Modelo usado quando o pedido não diz qual (local, ou online `provedor:modelo` com o consentimento aceito).
    pub modelo_padrao: String,
    /// O modelo local que assume quando o padrão é online e o consentimento não vale (revogado); vazio = o de
    /// fábrica.
    pub reserva_local: String,
    /// O modelo de cada uma das outras funções: transcrição, voz, 3D, imagem, música e efeitos.
    pub padroes: Padroes,
    /// A margem e a reserva do jogo, na conta da memória.
    pub memoria: ReservaMemoria,
    /// Quando a placa enche, o modelo responde pela RAM (mais devagar)? Desligado: só pela placa, ou erro.
    pub usar_ram: bool,
    /// VRAM que uma conversa longa deixa livre (MB): antes de passar disso, ela é compactada (`conversa.rs`).
    pub folga_conversa_mb: u32,
    /// Threads da CPU para as contas; 0 = uma por núcleo físico.
    pub threads_cpu: usize,
    /// Detalhe dos pedidos que chegam pelo gRPC externo (o painel sempre usa depuração).
    pub detalhe_externo: NivelDetalhe,
    /// Sessão sem uso por este tempo é fechada (minutos); 0 = nunca.
    pub sessao_expira_min: u64,
    /// Máximo de sessões vivas por modelo (cada uma segura o seu KV na memória).
    pub max_sessoes_por_modelo: usize,
    /// Trava o clock da memória da placa enquanto o app roda (tarefas agendadas do Windows).
    pub travar_clock_placa: bool,
    /// Com sessão aberta, não deixa a placa cair para o modo de economia entre pedidos.
    pub manter_placa_acordada: bool,
    /// Abrir com o Windows (já na bandeja).
    pub iniciar_com_windows: bool,
    /// Prioridade alta do processo durante a geração.
    pub prioridade_alta: bool,
    /// Ferramentas internas (calculadora, calendário, busca na web): desligadas por padrão.
    pub ferramentas_internas: ConfigFerramentas,
    pub modelos: BTreeMap<String, ConfigModelo>,
    /// Os que não são de texto, por `funcao:id` (`ajustes.rs`); sem entrada = os de fábrica.
    pub outros: BTreeMap<String, crate::ajustes::AjusteModelo>,
}

pub const TCP_PADRAO: &str = "127.0.0.1:47950";
pub const PIPE_PADRAO: &str = "motor-llm";
pub const HTTP_PADRAO: &str = "127.0.0.1:47951";
pub const MODELO_PADRAO: &str = "gemma-4-E2B-it";

impl Default for Config {
    fn default() -> Self {
        let mut modelos = BTreeMap::new();
        // o modelo padrão já sobe ao abrir; a GPU entra quando o backend nativo estiver disponível
        let dispositivo = crate::sistema::dispositivo_preferido();
        let residencia = if dispositivo == "cpu" { Residencia::Ram } else { Residencia::Vram };
        modelos.insert(MODELO_PADRAO.to_string(), ConfigModelo { dispositivo, residencia, pre_carregar: true, ..ConfigModelo::default() });
        Self {
            pasta_modelos: String::new(),
            tcp: TCP_PADRAO.into(),
            pipe: PIPE_PADRAO.into(),
            http: HTTP_PADRAO.into(),
            modelo_padrao: MODELO_PADRAO.into(),
            reserva_local: String::new(),
            padroes: Padroes::default(),
            memoria: ReservaMemoria::default(),
            usar_ram: true,
            folga_conversa_mb: 2048,
            threads_cpu: 0,
            detalhe_externo: NivelDetalhe::Nenhum,
            sessao_expira_min: 60,
            max_sessoes_por_modelo: 16,
            travar_clock_placa: false,
            // no Windows nativo, com o modelo na placa, ela já fica em P2 entre pedidos: sem ganho medido
            manter_placa_acordada: false,
            iniciar_com_windows: false,
            prioridade_alta: true,
            ferramentas_internas: ConfigFerramentas::default(),
            modelos,
            outros: BTreeMap::new(),
        }
    }
}

impl Config {
    /// A configuração de um modelo (a gravada ou a padrão).
    pub fn modelo(&self, nome: &str) -> ConfigModelo {
        self.modelos.get(nome).cloned().unwrap_or_default()
    }

    /// O principal e a reserva de uma função.
    pub fn padrao(&self, funcao: &str) -> Option<Padrao> {
        Some(match funcao {
            "texto" => Padrao { modelo: self.modelo_padrao.clone(), reserva: self.reserva_local.clone() },
            "transcricao" => self.padroes.transcricao.clone(),
            "voz" => self.padroes.voz.clone(),
            "3d" => self.padroes.tresd.clone(),
            "imagem" => self.padroes.imagem.clone(),
            "musica" => self.padroes.musica.clone(),
            "efeito" => self.padroes.efeito.clone(),
            "movimento" => self.padroes.movimento.clone(),
            "video" => self.padroes.video.clone(),
            _ => return None,
        })
    }

    /// Troca o de uma função; os outros ficam como estão.
    pub fn trocar_padrao(&mut self, funcao: &str, p: Padrao) -> Result<(), String> {
        let p = Padrao { modelo: p.modelo.trim().into(), reserva: p.reserva.trim().into() };
        match funcao {
            "texto" if p.modelo.is_empty() => return Err("escolha o modelo de texto".into()),
            "texto" => (self.modelo_padrao, self.reserva_local) = (p.modelo, p.reserva),
            "transcricao" => self.padroes.transcricao = p,
            "voz" => self.padroes.voz = p,
            "3d" => self.padroes.tresd = p,
            "imagem" => self.padroes.imagem = p,
            "musica" => self.padroes.musica = p,
            "efeito" => self.padroes.efeito = p,
            "movimento" => self.padroes.movimento = p,
            "video" => self.padroes.video = p,
            _ => return Err(format!("função desconhecida: \"{funcao}\" (use {})", FUNCOES.join(", "))),
        }
        Ok(())
    }

    fn validar_padroes(&self) -> Result<(), String> {
        type Conferir = fn(&str) -> Result<(), String>;
        use crate::som::{Tipo, modelos::conferir_nome as de_som};
        let conferir: [(&str, &Padrao, Conferir); 8] = [
            ("transcrição", &self.padroes.transcricao, crate::fala::conferir_nome),
            ("voz", &self.padroes.voz, crate::voz::conferir_nome),
            ("3D", &self.padroes.tresd, crate::tresd::conferir_nome),
            ("imagem", &self.padroes.imagem, crate::imagens::modelos::conferir_nome),
            ("música", &self.padroes.musica, |m| de_som(Tipo::Musica, m)),
            ("efeito", &self.padroes.efeito, |m| de_som(Tipo::Efeito, m)),
            ("movimento", &self.padroes.movimento, crate::movimento::modelos::conferir_nome),
            ("vídeo", &self.padroes.video, crate::video::modelos::conferir_nome),
        ];
        for (funcao, p, nome_vale) in conferir {
            for m in [&p.modelo, &p.reserva] {
                if !m.is_empty() {
                    nome_vale(m).map_err(|e| format!("padrão de {funcao}: {e}"))?;
                }
            }
            if !p.modelo.is_empty() && p.modelo == p.reserva {
                return Err(format!("padrão de {funcao}: a reserva precisa ser outro modelo"));
            }
        }
        Ok(())
    }

    /// Confere os valores (mensagens em linguagem de usuário).
    pub fn validar(&self) -> Result<(), String> {
        if !self.tcp.is_empty() {
            let addr: std::net::SocketAddr = self.tcp.parse().map_err(|_| format!("endereço TCP inválido: \"{}\" (ex.: 127.0.0.1:47950)", self.tcp))?;
            if !addr.ip().is_loopback() {
                return Err("o gRPC só pode ouvir em 127.0.0.1 (é local, sem chave)".into());
            }
        }
        if !self.http.is_empty() {
            let addr: std::net::SocketAddr = self.http.parse().map_err(|_| format!("endereço da API para o VS Code inválido: \"{}\" (ex.: {HTTP_PADRAO})", self.http))?;
            if !addr.ip().is_loopback() {
                return Err("a API para o VS Code só pode ouvir em 127.0.0.1 (é local, sem chave)".into());
            }
            if self.http == self.tcp {
                return Err("a API para o VS Code e o gRPC precisam de portas diferentes".into());
            }
        }
        if self.pipe.contains(['\\', '/']) && !self.pipe.starts_with(r"\\.\pipe\") {
            return Err(format!("nome de pipe inválido: \"{}\" (ex.: motor-llm)", self.pipe));
        }
        if self.tcp.is_empty() && self.pipe.is_empty() {
            return Err("deixe pelo menos um acesso ligado (TCP ou pipe)".into());
        }
        for n in [&self.modelo_padrao, &self.reserva_local] {
            if crate::nivel::por_nivel(n) {
                crate::nivel::ler(n).map_err(|e| format!("padrão de texto: {e}"))?;
            }
        }
        if crate::online::parece_online(&self.reserva_local) {
            return Err("a reserva local precisa ser um modelo local".into());
        }
        self.validar_padroes()?;
        for (nome, m) in &self.modelos {
            // um modelo online não tem dispositivo nem residência
            if crate::online::parece_online(nome) {
                continue;
            }
            if !crate::sistema::dispositivo_valido(&m.dispositivo) {
                return Err(format!("{nome}: dispositivo \"{}\" não existe nesta máquina", m.dispositivo));
            }
            if m.residencia == Residencia::Vram && m.dispositivo == "cpu" {
                return Err(format!("{nome}: residência VRAM exige um dispositivo de GPU"));
            }
        }
        if self.max_sessoes_por_modelo == 0 {
            return Err("o máximo de sessões por modelo precisa ser pelo menos 1".into());
        }
        Ok(())
    }
}

/// As pastas do app.
#[derive(Clone, Debug)]
pub struct Dados {
    pub raiz: PathBuf,
}

impl Dados {
    /// `--dados <pasta>`, senão a já escolhida, senão a de quem não tem como perguntar (pastas.rs).
    pub fn resolver(explicita: Option<PathBuf>) -> Result<Self> {
        let raiz = explicita.unwrap_or_else(crate::pastas::sem_perguntar);
        std::fs::create_dir_all(&raiz).with_context(|| format!("criando a pasta de dados {}", raiz.display()))?;
        std::fs::create_dir_all(raiz.join("registros"))?;
        Ok(Self { raiz })
    }

    pub fn arquivo_config(&self) -> PathBuf {
        self.raiz.join("config.json")
    }

    /// As memórias das conversas compactadas (`conversa.rs`).
    pub fn memorias(&self) -> PathBuf {
        self.raiz.join("memorias")
    }

    pub fn registros(&self) -> PathBuf {
        self.raiz.join("registros")
    }

    pub fn pasta_modelos(&self, cfg: &Config) -> PathBuf {
        if cfg.pasta_modelos.trim().is_empty() { self.raiz.join("modelos") } else { PathBuf::from(cfg.pasta_modelos.trim()) }
    }

    /// Lê a configuração (a padrão, se ainda não existe ou não abre — e avisa).
    pub fn ler_config(&self) -> (Config, Option<String>) {
        let p = self.arquivo_config();
        match std::fs::read_to_string(&p) {
            Err(_) => (Config::default(), None),
            Ok(s) => match serde_json::from_str::<Config>(&s) {
                Ok(mut c) => {
                    c.memoria.atualizar_jogos();
                    (c, None)
                }
                Err(e) => (Config::default(), Some(format!("config.json inválido ({e}); usando a configuração padrão"))),
            },
        }
    }

    pub fn gravar_config(&self, cfg: &Config) -> Result<()> {
        let p = self.arquivo_config();
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(cfg)?)?;
        std::fs::rename(&tmp, &p)?;
        Ok(())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn padrao_e_valido_e_volta_igual_do_json() {
        let c = Config::default();
        assert!(c.validar().is_ok());
        let s = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&s).unwrap(), c);
    }

    #[test]
    fn a_lista_de_jogos_de_fabrica_ganha_a_evengia() {
        let mut m = ReservaMemoria { jogos: JOGOS_ATE_V7.map(String::from).to_vec(), ..Default::default() };
        m.atualizar_jogos();
        assert!(m.jogos.contains(&"evengia-runtime.exe".to_string()) && m.jogos.contains(&"evengia-editor.exe".to_string()));
        let mut minha = ReservaMemoria { jogos: vec!["MeuJogo.exe".into()], ..Default::default() };
        minha.atualizar_jogos();
        assert_eq!(minha.jogos, ["MeuJogo.exe"]);
    }

    #[test]
    fn recusa_tcp_fora_do_loopback_e_vram_na_cpu() {
        let c = Config { tcp: "0.0.0.0:47950".into(), ..Config::default() };
        assert!(c.validar().unwrap_err().contains("127.0.0.1"));
        let c = Config { http: "0.0.0.0:47951".into(), ..Config::default() };
        assert!(c.validar().unwrap_err().contains("127.0.0.1"));
        let c = Config { http: TCP_PADRAO.into(), ..Config::default() };
        assert!(c.validar().unwrap_err().contains("portas diferentes"));
        let mut c = Config::default();
        c.modelos.insert("x".into(), ConfigModelo { dispositivo: "cpu".into(), residencia: Residencia::Vram, ..ConfigModelo::default() });
        assert!(c.validar().unwrap_err().contains("VRAM"));
    }

    #[test]
    fn config_antigo_passa_para_os_padroes_por_funcao_sem_perder_nada() {
        // como a versão anterior gravava, com um padrão online e uma reserva escolhidos
        let antigo = r#"{"modelo_padrao": "anthropic:claude-sonnet-5-5", "reserva_local": "Qwen3.5-4B", "pipe": "outro", "sessao_expira_min": 5}"#;
        let mut c: Config = serde_json::from_str(antigo).unwrap();
        assert!(c.validar().is_ok());
        assert_eq!(c.padrao("texto").unwrap(), Padrao { modelo: "anthropic:claude-sonnet-5-5".into(), reserva: "Qwen3.5-4B".into() });
        assert_eq!(c.padrao("transcricao").unwrap().modelo, "whisper-small", "o que o motor já usava sem dizer");
        assert_eq!((c.padrao("voz").unwrap(), c.padrao("3d").unwrap()), Default::default());
        assert_eq!((c.pipe.as_str(), c.sessao_expira_min), ("outro", 5));

        // mudar um não mexe nos outros, nem no resto
        let antes = c.clone();
        c.trocar_padrao("voz", Padrao { modelo: " azure:MAI-Voice-2.1 ".into(), reserva: "motor-local".into() }).unwrap();
        assert!(c.validar().is_ok());
        assert_eq!(c.padroes.voz.modelo, "azure:MAI-Voice-2.1");
        assert_eq!(Config { padroes: antes.padroes.clone(), ..c.clone() }, antes);
        let volta: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(volta, c);
        // e os nomes antigos continuam no arquivo, para um motor anterior
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!((&v["modelo_padrao"], &v["reserva_local"]), (&"anthropic:claude-sonnet-5-5".into(), &"Qwen3.5-4B".into()));
    }

    #[test]
    fn recusa_padrao_que_nao_serve_para_a_funcao() {
        for (funcao, modelo, reserva) in [
            ("transcricao", "gemma-4-E2B-it", ""),
            ("voz", "openai:tts", ""),
            ("voz", "elevenlabs:", ""),
            ("voz", "azure:MAI-Voice-2.1", "azure:MAI-Voice-2.1"),
            ("3d", "blender", ""),
            ("texto", "gemma-4-E2B-it", "openai:gpt"),
        ] {
            let mut c = Config::default();
            let r = c.trocar_padrao(funcao, Padrao { modelo: modelo.into(), reserva: reserva.into() }).and_then(|()| c.validar());
            assert!(r.is_err(), "{funcao}: {modelo} / {reserva}");
        }
        let mut c = Config::default();
        assert!(c.trocar_padrao("texto", Padrao::default()).is_err(), "texto sem modelo");
        assert!(c.trocar_padrao("sonho", Padrao::default()).unwrap_err().contains("transcricao"));
        c.trocar_padrao("3d", Padrao { modelo: "tripo".into(), reserva: "local".into() }).unwrap();
        assert!(c.validar().is_ok());
    }

    #[test]
    fn formatos_antigos_e_novos_no_json() {
        // como a versão anterior gravava: sem o campo do cache
        let m: ConfigModelo = serde_json::from_str(r#"{"dispositivo": "cpu", "precisao": "original"}"#).unwrap();
        assert_eq!((m.precisao, m.cache), (PrecisaoPesos::Original, FormatoCache::F32));
        for (p, c) in [("q6", "bf16"), ("q8", "q6"), ("original", "q8"), ("q6", "f32")] {
            let m: ConfigModelo = serde_json::from_str(&format!(r#"{{"precisao": "{p}", "cache": "{c}"}}"#)).unwrap();
            assert_eq!((m.precisao.nome(), m.cache.nome()), (p, c));
            assert_eq!(serde_json::from_str::<ConfigModelo>(&serde_json::to_string(&m).unwrap()).unwrap(), m);
        }
    }

    #[test]
    fn json_parcial_completa_com_o_padrao() {
        let c: Config = serde_json::from_str(r#"{"tcp": "127.0.0.1:5000"}"#).unwrap();
        assert_eq!(c.tcp, "127.0.0.1:5000");
        assert_eq!(c.pipe, PIPE_PADRAO);
    }
}
