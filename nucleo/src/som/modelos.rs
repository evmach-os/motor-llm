//! Os modelos de música e de efeitos deste computador: o que são, as licenças, baixar, conferir e remover.
//!
//! ```text
//! dados\som\modelos\<arquivo>       os pesos; o ACE-Step serve a duas entradas do catálogo e só sai com a última
//! dados\voz\modelos\programa\       o audio.cpp, o mesmo da voz: um sai com o último dos dois
//! ```

use super::*;
use crate::cadastro;
use crate::nivel::{Cabe, Conta, Uso};
use crate::tresd::modelos::Licenca;
use crate::voz::pacote::{self, Arquivo};

const MB: u64 = 1 << 20;

const ACE_STEP: Arquivo = Arquivo {
    nome: "ace-step-1.5-turbo-q8_0.gguf",
    url: "https://huggingface.co/audio-cpp/audio.cpp-gguf/resolve/3992b70f14da9eea86d85097c0105619177096c2/ACE-Step1.5-GGUF/turbo/ace-step-1.5-turbo-q8_0.gguf",
    bytes: 6_185_468_096,
    sha256: "1f0015f81c10a1182531e6207c7aeaa060b8cad3470a2f88daa3cb74ed636e63",
};
const MOSS_EFEITOS: Arquivo = Arquivo {
    nome: "moss-soundeffect-v2-q8_0.gguf",
    url: "https://huggingface.co/audio-cpp/audio.cpp-gguf/resolve/3992b70f14da9eea86d85097c0105619177096c2/MOSS-SoundEffect-v2-GGUF/moss-soundeffect-v2-q8_0.gguf",
    bytes: 4_001_175_520,
    sha256: "99feab80176e5fdd178aa005fa5e4079f8f6a8c45e576b8c4b48f26981ce63a1",
};

/// Como o programa conhece o modelo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Familia {
    /// `planeja`: um modelo de linguagem compõe antes (estrutura, melodia, acordes). Sem ele, menos memória e menos capricho.
    AceStep {
        planeja: bool,
    },
    MossEfeitos,
}

#[derive(Clone, Copy)]
pub struct ModeloSom {
    pub id: &'static str,
    pub nome: &'static str,
    pub descricao: &'static str,
    pub dica: &'static str,
    pub familia: Familia,
    pesos: &'static Arquivo,
    pub musica: bool,
    pub efeito: bool,
    pub letra: bool,
    pub segundos_min: f32,
    pub segundos_max: f32,
    pub segundos: f32,
    /// o máximo que se gera a mais para emendar o fim no começo (veja `sobra_de`)
    pub sobra: f32,
    pub licencas: &'static [Licenca],
    pub resumo_licenca: &'static str,
    /// O pico, ESTIMADO pelo tamanho dos pesos e pelas medidas publicadas do audio.cpp: ainda não foi medido aqui.
    pub uso: Uso,
}

const fn estimado(vram_mb: u64, ram_mb: u64) -> Uso {
    Uso { vram: vram_mb * MB, ram: ram_mb * MB, medido: false }
}

const LICENCAS_ACE: &[Licenca] = &[
    Licenca { de: "ACE-Step 1.5 (ACE Studio e StepFun)", nome: "MIT", url: "https://huggingface.co/ACE-Step/Ace-Step1.5" },
    LICENCA_PROGRAMA,
    LICENCA_CUDA,
];
const LICENCAS_MOSS: &[Licenca] = &[
    Licenca {
        de: "MOSS-SoundEffect v2 (OpenMOSS e MOSS AI)",
        nome: "Apache-2.0",
        url: "https://huggingface.co/OpenMOSS-Team/MOSS-SoundEffect-v2.0",
    },
    LICENCA_PROGRAMA,
    LICENCA_CUDA,
];
const LICENCA_PROGRAMA: Licenca =
    Licenca { de: "audio.cpp, que roda o modelo (ShugoAI)", nome: "Apache-2.0", url: "https://github.com/0xShug0/audio.cpp" };
const LICENCA_CUDA: Licenca =
    Licenca { de: "bibliotecas CUDA (NVIDIA)", nome: "NVIDIA CUDA EULA", url: "https://docs.nvidia.com/cuda/eula/index.html" };

/// Na ordem da tela; o primeiro de cada tipo é o recomendado.
pub const MODELOS: &[ModeloSom] = &[
    ModeloSom {
        id: "ace-step-1.5-turbo",
        nome: "ACE-Step 1.5 Turbo",
        descricao: "Música instrumental ou cantada, com letra em mais de 50 idiomas. Compõe a estrutura antes de gerar o som.",
        dica: "Diga o estilo, os instrumentos, o clima e a voz. Na letra, marque as partes com [verse], [chorus] e [bridge].",
        familia: Familia::AceStep { planeja: true },
        pesos: &ACE_STEP,
        musica: true,
        efeito: false,
        letra: true,
        segundos_min: 5.0,
        segundos_max: 240.0,
        segundos: 30.0,
        sobra: 2.0,
        licencas: LICENCAS_ACE,
        resumo_licenca: "livre, inclusive para uso comercial (MIT)",
        uso: estimado(7600, 7600),
    },
    ModeloSom {
        id: "ace-step-1.5-turbo-leve",
        nome: "ACE-Step 1.5 Turbo leve",
        descricao: "O mesmo modelo sem a etapa que compõe antes: usa menos memória da placa e é mais rápido, com estrutura mais simples. Não baixa nada além do ACE-Step 1.5 Turbo.",
        dica: "Bom para trechos curtos e fundos que repetem. Diga o estilo, os instrumentos e o clima.",
        familia: Familia::AceStep { planeja: false },
        pesos: &ACE_STEP,
        musica: true,
        efeito: false,
        letra: true,
        segundos_min: 5.0,
        segundos_max: 240.0,
        segundos: 30.0,
        sobra: 2.0,
        licencas: LICENCAS_ACE,
        resumo_licenca: "livre, inclusive para uso comercial (MIT)",
        uso: estimado(5600, 7600),
    },
    ModeloSom {
        id: "moss-soundeffect-v2",
        nome: "MOSS-SoundEffect v2",
        descricao: "Efeitos e ambientes: passos, portas, chuva, motores, criaturas. Até 30 segundos, em mono.",
        dica: "Escreva em inglês: o modelo só foi treinado com descrições em inglês e chinês. Ex.: heavy wooden door creaking open, then slamming shut.",
        familia: Familia::MossEfeitos,
        pesos: &MOSS_EFEITOS,
        musica: false,
        efeito: true,
        letra: false,
        segundos_min: 0.5,
        segundos_max: 30.0,
        segundos: 5.0,
        sobra: 1.0,
        licencas: LICENCAS_MOSS,
        resumo_licenca: "livre, inclusive para uso comercial (Apache 2.0)",
        uso: estimado(5000, 5000),
    },
];

/// Os que a pessoa adicionou, das mesmas famílias.
static ADICIONADOS: cadastro::Extras<ModeloSom> = cadastro::Extras::novo();

/// O catálogo e os adicionados.
pub fn todos() -> Vec<&'static ModeloSom> {
    MODELOS.iter().chain(ADICIONADOS.lista()).collect()
}

pub fn achar(id: &str) -> Option<&'static ModeloSom> {
    todos().into_iter().find(|m| m.id == id)
}

pub fn trocar_adicionados(l: &[cadastro::Adicionado]) {
    ADICIONADOS.trocar(l.iter().filter_map(do_cadastro).collect());
}

fn do_cadastro(a: &cadastro::Adicionado) -> Option<ModeloSom> {
    use cadastro::preso;
    let b = MODELOS.iter().find(|m| m.id == a.base)?;
    let p = a.partes.first()?;
    let pesos = Arquivo { nome: preso(&a.lugar(p)), url: preso(&p.url), bytes: p.bytes, sha256: preso(&p.sha256) };
    let url = if a.licenca_url.is_empty() { b.licencas[0].url } else { preso(&a.licenca_url) };
    let licencas: Vec<Licenca> = [Licenca { de: preso(&a.nome), nome: preso(a.nome_da_licenca()), url }, LICENCA_PROGRAMA, LICENCA_CUDA].into();
    Some(ModeloSom {
        id: preso(&a.id),
        nome: preso(&a.nome),
        descricao: preso(&a.descricao()),
        pesos: Box::leak(Box::new(pesos)),
        licencas: Box::leak(licencas.into_boxed_slice()),
        resumo_licenca: a.resumo_da_licenca(),
        uso: a.uso(),
        ..*b
    })
}

/// O nome serve como padrão desta função? Um modelo dela, ou um nível.
pub fn conferir_nome(tipo: Tipo, nome: &str) -> Result<(), String> {
    if crate::nivel::por_nivel(nome) {
        return crate::nivel::ler(nome).map(|_| ());
    }
    let da_funcao = || todos().into_iter().filter(|m| m.faz(tipo));
    if da_funcao().any(|m| m.id == nome) {
        return Ok(());
    }
    Err(format!("modelo de {} desconhecido: \"{nome}\" (use {})", tipo.nome(), da_funcao().map(|m| m.id).collect::<Vec<_>>().join(", ")))
}

impl ModeloSom {
    pub fn faz(&self, tipo: Tipo) -> bool {
        match tipo {
            Tipo::Musica => self.musica,
            Tipo::Efeito => self.efeito,
        }
    }

    /// Quanto gerar a mais para emendar um trecho desta duração: até metade dele, para a mistura não passar do fim.
    pub(super) fn sobra_de(&self, segundos: f32) -> f32 {
        self.sobra.min(segundos / 2.0)
    }

    pub fn bytes_dos_pesos(&self) -> u64 {
        self.pesos.bytes
    }

    pub(super) fn arquivo(&self) -> &'static str {
        self.pesos.nome
    }
}

#[derive(Default, Clone)]
pub(super) struct Baixando {
    pub feitos: u64,
    pub total: u64,
    pub etapa: String,
    pub erro: String,
    pub andando: bool,
    sinal: Arc<AtomicBool>,
}

impl Som {
    fn pasta_modelos(&self) -> PathBuf {
        self.pasta.join("modelos")
    }

    /// A pasta de modelos da voz: é lá que o programa mora.
    fn da_voz(&self) -> PathBuf {
        self.pasta.parent().unwrap_or(&self.pasta).join("voz").join("modelos")
    }

    pub(super) fn programa(&self) -> PathBuf {
        self.da_voz().join("programa")
    }

    fn tem_pesos(&self, m: &ModeloSom) -> bool {
        pacote::do_tamanho(&self.pasta_modelos().join(m.pesos.nome), m.pesos.bytes)
    }

    pub fn modelo_baixado(&self, m: &ModeloSom) -> bool {
        self.tem_pesos(m) && pacote::programa_inteiro(&self.programa())
    }

    /// Os arquivos que faltam, com a pasta de cada um. O programa antes: sem ele os pesos não servem.
    fn faltam(&self, m: &'static ModeloSom) -> Vec<(&'static Arquivo, PathBuf)> {
        let mut v: Vec<(&'static Arquivo, PathBuf)> =
            pacote::pacotes_que_faltam(&self.programa()).into_iter().map(|a| (a, self.da_voz())).collect();
        if !self.tem_pesos(m) {
            v.push((m.pesos, self.pasta_modelos()));
        }
        v
    }

    /// O download inteiro, como a tela mostra antes de começar.
    pub fn bytes(m: &ModeloSom) -> u64 {
        m.pesos.bytes + pacote::AUDIO_CPP.bytes + pacote::CUDA.bytes
    }

    pub(super) fn baixando(&self, m: &ModeloSom) -> Baixando {
        self.baixando.lock().unwrap().get(m.pesos.nome).cloned().unwrap_or_default()
    }

    pub fn modelos(&self) -> Vec<Value> {
        let placas = crate::sistema::placas();
        todos()
            .into_iter()
            .map(|m| {
                let d = self.baixando(m);
                let motivo = if placas.is_empty() {
                    "precisa de uma placa de vídeo NVIDIA".to_string()
                } else if Self::cabe(m) == Cabe::Nao {
                    format!("o uso estimado é de {} de VRAM e {} de RAM: não cabe nesta máquina", crate::sistema::humano(m.uso.vram), crate::sistema::humano(m.uso.ram))
                } else {
                    String::new()
                };
                json!({
                    "id": m.id, "nome": m.nome, "descricao": m.descricao, "dica": m.dica, "musica": m.musica, "efeito": m.efeito, "letra": m.letra,
                    "segundos_min": m.segundos_min, "segundos_max": m.segundos_max, "segundos": m.segundos, "sobra": m.sobra,
                    "nivel": m.uso.nivel().map(crate::nivel::Nivel::nome), "vram": m.uso.vram, "ram": m.uso.ram, "medido": m.uso.medido,
                    "licencas": m.licencas, "resumo_licenca": m.resumo_licenca, "cabe": motivo.is_empty(), "motivo": motivo,
                    "bytes": Self::bytes(m), "falta": self.faltam(m).iter().map(|(a, _)| a.bytes).sum::<u64>(), "baixado": self.modelo_baixado(m),
                    "baixando": d.andando, "feitos": d.feitos, "total": d.total, "etapa": d.etapa, "erro": d.erro,
                })
            })
            .collect()
    }

    // ─── baixar ──────────────────────────────────────────────────────────────────────────────────

    /// Começa, ou continua de onde parou, em segundo plano. As duas entradas do ACE-Step são o mesmo download.
    pub fn baixar_modelo(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let m = achar(id).ok_or("modelo de som desconhecido")?;
        if self.modelo_baixado(m) {
            return Ok(());
        }
        let faltam = self.faltam(m);
        for pasta in [self.pasta_modelos(), self.da_voz()] {
            std::fs::create_dir_all(&pasta).map_err(|e| format!("não deu para criar {}: {e}", pasta.display()))?;
        }
        let ja: u64 = faltam.iter().map(|(a, p)| pacote::ja_veio(&p.join(format!("{}.novo", a.nome)))).sum();
        let abrir = if pacote::programa_inteiro(&self.programa()) { 0 } else { pacote::bytes_do_programa() };
        let precisa = faltam.iter().map(|(a, _)| a.bytes).sum::<u64>().saturating_sub(ja) + abrir + 512 * MB;
        if let Some(livre) = pacote::espaco_livre(&self.pasta_modelos())
            && livre < precisa
        {
            return Err(format!(
                "falta espaço no disco: precisa de {} livres e há {}",
                crate::sistema::humano(precisa),
                crate::sistema::humano(livre)
            ));
        }
        let sinal = Arc::new(AtomicBool::new(false));
        {
            let mut b = self.baixando.lock().unwrap();
            if b.get(m.pesos.nome).is_some_and(|d| d.andando) {
                return Ok(());
            }
            b.insert(
                m.pesos.nome,
                Baixando { andando: true, total: faltam.iter().map(|(a, _)| a.bytes).sum(), sinal: sinal.clone(), ..Default::default() },
            );
        }
        let eu = self.clone();
        std::thread::spawn(move || {
            let r = eu.baixar_partes(m, &faltam, &sinal);
            let mut b = eu.baixando.lock().unwrap();
            let d = b.entry(m.pesos.nome).or_default();
            d.andando = false;
            d.etapa.clear();
            d.erro = match r {
                Ok(()) => String::new(),
                _ if sinal.load(Ordering::Relaxed) => "cancelado: baixar de novo continua daqui".into(),
                Err(e) => e,
            };
            eu.registro.publicar(json!({ "tipo": "som", "acao": "download", "modelo": m.id, "erro": d.erro }));
        });
        Ok(())
    }

    pub fn andamento_do_download(&self, m: &ModeloSom) -> crate::baixaveis::Andamento {
        let d = self.baixando(m);
        crate::baixaveis::Andamento { andando: d.andando, feitos: d.feitos, total: d.total, etapa: d.etapa, erro: d.erro }
    }

    pub fn cancelar_download(&self, id: &str) {
        if let Some(m) = achar(id)
            && let Some(d) = self.baixando.lock().unwrap().get(m.pesos.nome)
        {
            d.sinal.store(true, Ordering::Relaxed);
        }
    }

    fn baixar_partes(&self, m: &'static ModeloSom, faltam: &[(&'static Arquivo, PathBuf)], sinal: &AtomicBool) -> Result<(), String> {
        let andar = |feitos: u64, etapa: &str| {
            if let Some(d) = self.baixando.lock().unwrap().get_mut(m.pesos.nome) {
                (d.feitos, d.etapa) = (feitos, etapa.into());
            }
        };
        let mut base = 0;
        for (a, pasta) in faltam {
            let do_programa = a.nome != m.pesos.nome;
            if do_programa {
                andar(base, "baixando o programa");
                pacote::baixar_pacote(a, pasta, &self.programa(), sinal, &mut |f, etapa| andar(base + f, etapa))?;
            } else {
                let novo = pasta.join(format!("{}.novo", a.nome));
                std::fs::create_dir_all(novo.parent().unwrap_or(pasta)).map_err(|e| format!("disco: {e}"))?;
                pacote::baixar_conferido(a, &novo, sinal, &mut |f, etapa| andar(base + f, etapa))?;
                std::fs::rename(&novo, pasta.join(a.nome)).map_err(|e| format!("disco: {e}"))?;
            }
            base += a.bytes;
            andar(base, "");
        }
        if self.modelo_baixado(m) { Ok(()) } else { Err("o download veio incompleto: baixe de novo".into()) }
    }

    /// Apaga os pesos (o arquivo do ACE-Step serve às duas entradas: as duas saem) e, se a voz não o usa, o programa. Os sons
    /// feitos ficam.
    pub fn remover_modelo(&self, id: &str) -> Result<(), String> {
        let m = achar(id).ok_or("modelo de som desconhecido")?;
        // a trava fica até o fim: nenhum download começa no meio
        let mut b = self.baixando.lock().unwrap();
        if b.values().any(|d| d.andando) {
            return Err("há um modelo de som baixando: cancele antes de remover".into());
        }
        if self.ocupado.swap(true, Ordering::SeqCst) {
            return Err("há um som sendo gerado: espere terminar ou cancele".into());
        }
        let r = (|| {
            // o apontado é da pessoa: nunca sai do disco
            if !Path::new(m.pesos.nome).is_absolute() {
                let pesos = self.pasta_modelos().join(m.pesos.nome);
                let novo = self.pasta_modelos().join(format!("{}.novo", m.pesos.nome));
                for p in [pacote::parcial(&novo), novo, pesos] {
                    cadastro::apagar_arquivo(&p)?;
                }
                cadastro::apagar_se_vazia(&self.pasta_modelos().join(m.id));
            }
            let em_uso = pacote::tem_arquivos(&self.pasta_modelos()) || cadastro::ha_apontado(&["musica", "efeito", "voz"], m.id);
            if !em_uso && !pacote::voz_instalada(&self.da_voz()) {
                pacote::remover_programa(&self.da_voz())?;
            }
            Ok(())
        })();
        self.ocupado.store(false, Ordering::SeqCst);
        b.remove(m.pesos.nome);
        r
    }

    // ─── a memória ───────────────────────────────────────────────────────────────────────────────

    pub fn cabe(m: &ModeloSom) -> Cabe {
        let vram = crate::sistema::placas().iter().map(|p| p.vram_total).max().unwrap_or(0);
        match () {
            _ if vram < m.uso.vram || crate::sistema::memoria().total < m.uso.ram => Cabe::Nao,
            _ if Self::escolher_placa(m).is_ok() => Cabe::Agora,
            _ => Cabe::SeLiberar,
        }
    }

    /// A placa com mais memória livre para o motor. Como nas imagens, só a margem é descontada: o modelo sai em minutos.
    pub(super) fn escolher_placa(m: &ModeloSom) -> Result<crate::sistema::Placa, Falha> {
        let h = crate::sistema::humano;
        let falta = |o_que: &str, precisa: u64, livre: u64| {
            Falha::nova(
                ex::CodigoErro::ModeloIndisponivel,
                format!("falta {o_que}: o {} precisa de {} e dá para usar {} agora. Feche programas ou tire o modelo de conversa da memória (tela Modelos) e tente de novo", m.nome, h(precisa), h(livre)),
            )
            .com_motivo("sem_memoria")
        };
        let (placa, vram, ram) = crate::nivel::placas()
            .into_iter()
            .map(|p| {
                let c = Conta::agora(&format!("gpu:{}", p.indice), &Uso::default(), &Uso::default());
                (p, c.vram.livre.saturating_sub(c.vram.margem), c.ram.livre.saturating_sub(c.ram.margem))
            })
            .max_by_key(|x| x.1)
            .ok_or_else(|| {
                Falha::nova(ex::CodigoErro::ModeloIndisponivel, "gerar sons precisa de uma placa de vídeo NVIDIA").com_motivo("sem_placa")
            })?;
        if vram < m.uso.vram {
            return Err(falta("memória na placa de vídeo", m.uso.vram, vram));
        }
        if ram < m.uso.ram {
            return Err(falta("memória RAM", m.uso.ram, ram));
        }
        Ok(placa)
    }

    pub(super) fn candidatos(&self, tipo: Tipo) -> Vec<crate::nivel::Candidato> {
        let todos = todos();
        let n = todos.len() as u32;
        todos
            .into_iter()
            .filter(|m| m.faz(tipo))
            .zip((0..n).rev())
            .map(|(m, preferencia)| crate::nivel::Candidato {
                nome: m.id.into(),
                uso: m.uso,
                cabe: Self::cabe(m),
                pronto: self.modelo_baixado(m),
                carregado: false,
                preferencia,
            })
            .collect()
    }
}
