//! Os modelos de vídeo deste computador: o que fazem, as licenças, baixar, conferir e remover.
//!
//! Os pesos e o programa ficam na pasta das imagens (`dados\imagens\modelos` e `dados\imagens\programa`): o LTX-2.3 é o mesmo
//! nas duas funções, e um arquivo só sai do disco com o último modelo que o usa, de imagem ou de vídeo.

use super::arquivos::*;
use super::*;
use crate::imagens::arquivos::{Arquivo, GEMMA3_12B, LTX_23, LTX_23_LIGACAO, PROGRAMA, VAE_LTX_23};
use crate::imagens::modelos::{ACEITE_LTX, LICENCA_PROGRAMA, abrir_programa, falta_no_computador, tem_tudo_do_windows};
use crate::nivel::{Cabe, Conta, Uso};
use crate::tresd::modelos::{FALTA_VISUAL_C, Licenca, do_tamanho, espaco_livre, hash_de, novo, parcial};

const GB: u64 = 1 << 30;
const MB: u64 = 1 << 20;

pub struct ModeloVideo {
    pub id: &'static str,
    pub nome: &'static str,
    pub descricao: &'static str,
    pub dica: &'static str,
    /// (a opção do `sd-cli`, o arquivo)
    pub pecas: &'static [(&'static str, &'static Arquivo)],
    /// argumentos que valem sempre
    pub extras: &'static [&'static str],
    pub modos: &'static [Modo],
    /// usa o prompt negativo. Os destilados rodam com guia 1, em que ele não tem efeito
    pub negativo: bool,
    pub passos: u32,
    /// o número de passos é do modelo: não muda
    pub passos_fixos: bool,
    pub guia: f32,
    pub largura: u32,
    pub altura: u32,
    pub multiplo: u32,
    /// largura × altura até aqui
    pub area_max: u32,
    pub quadros: u32,
    /// por trecho
    pub quadros_max: u32,
    /// os quadros são um múltiplo disto, mais 1
    pub passo_quadros: u32,
    pub fps: u32,
    pub licencas: &'static [Licenca],
    /// a licença em uma linha, para a tela
    pub resumo_licenca: &'static str,
    /// O que a pessoa precisa aceitar antes de baixar (vazio = licença livre).
    pub aceite: &'static str,
    /// ESTIMADO pelo tamanho dos arquivos: nenhum foi medido ainda
    pub uso: Uso,
    /// com menos placa livre que isto, nem dividindo o modelo em partes (estimado)
    pub vram_minima: u64,
}

const fn uso(vram_mb: u64, ram_mb: u64) -> Uso {
    Uso { vram: vram_mb * MB, ram: ram_mb * MB, medido: false }
}

const LIVRE: &str = "livre, inclusive para uso comercial";
const UMT5: Licenca = Licenca { de: "UMT5-XXL (Google), que lê o texto", nome: "Apache 2.0", url: "https://huggingface.co/google/umt5-xxl" };
const WAN22: Licenca = Licenca { de: "Wan2.2 TI2V 5B (Alibaba)", nome: "Apache 2.0", url: "https://huggingface.co/Wan-AI/Wan2.2-TI2V-5B" };

/// O negativo que os autores do Wan usam, em inglês.
pub const NEGATIVO_WAN: &str = "bright colors, overexposed, static, blurred details, subtitles, style, artwork, painting, picture, still, overall gray, worst quality, low quality, JPEG compression residue, ugly, incomplete, extra fingers, poorly drawn hands, poorly drawn faces, deformed, disfigured, malformed limbs, fused fingers, still picture, cluttered background, three legs, many people in the background, walking backwards";

/// Na ordem da tela.
pub const MODELOS: &[ModeloVideo] = &[
    ModeloVideo {
        id: "fastwan2.2-ti2v-5b",
        nome: "FastWan 2.2 5B",
        descricao: "O melhor para começar: vídeo de um texto em 3 passos, de uso livre.",
        dica: "Descreva a cena e o movimento em frases, de preferência em inglês. Ele também parte de uma imagem, mas não foi treinado para isso: para ela, prefira o Wan 2.2 5B.",
        pecas: &[("--diffusion-model", &FASTWAN22_TI2V_5B), ("--t5xxl", &UMT5_XXL), ("--vae", &VAE_WAN22)],
        extras: &["--sampling-method", "lcm", "--sigmas", "1,0.757,0.522,0"],
        modos: &[Modo::Texto, Modo::Imagem, Modo::Continuar],
        negativo: false,
        passos: 3,
        passos_fixos: true,
        guia: 1.0,
        largura: 832,
        altura: 480,
        multiplo: 32,
        area_max: 1280 * 704,
        quadros: 81,
        quadros_max: 121,
        passo_quadros: 4,
        fps: 16,
        licencas: &[Licenca { de: "FastWan2.2 TI2V 5B (FastVideo)", nome: "Apache 2.0", url: "https://huggingface.co/FastVideo/FastWan2.2-TI2V-5B-FullAttn-Diffusers" }, WAN22, UMT5],
        resumo_licenca: LIVRE,
        aceite: "",
        uso: uso(10400, 13000),
        vram_minima: 5 * GB,
    },
    ModeloVideo {
        id: "wan2.2-ti2v-5b",
        nome: "Wan 2.2 5B",
        descricao: "Vídeo de um texto, de uma imagem, ou entre a primeira e a última imagem. Mais fiel e bem mais lento que o FastWan.",
        dica: "Descreva a cena e o movimento em frases, de preferência em inglês. Com uma imagem, diga o que se mexe nela.",
        pecas: &[("--diffusion-model", &WAN22_TI2V_5B), ("--t5xxl", &UMT5_XXL), ("--vae", &VAE_WAN22)],
        extras: &["--sampling-method", "euler", "--flow-shift", "3"],
        modos: &[Modo::Imagem, Modo::Texto, Modo::Continuar],
        negativo: true,
        passos: 30,
        passos_fixos: false,
        guia: 6.0,
        largura: 832,
        altura: 480,
        multiplo: 32,
        area_max: 1280 * 704,
        quadros: 81,
        quadros_max: 121,
        passo_quadros: 4,
        fps: 24,
        licencas: &[WAN22, UMT5],
        resumo_licenca: LIVRE,
        aceite: "",
        uso: uso(10400, 14000),
        vram_minima: 5 * GB,
    },
    ModeloVideo {
        id: "wan2.1-vace-1.3b",
        nome: "Wan 2.1 VACE 1.3B",
        descricao: "Muda um vídeo pelo texto ou troca a pessoa pela de uma imagem. O leve: bom para testar.",
        dica: "Descreva a cena inteira como ela deve ficar, e não só a mudança, de preferência em inglês.",
        pecas: &[("--diffusion-model", &WAN21_VACE_1B), ("--t5xxl", &UMT5_XXL), ("--vae", &VAE_WAN21)],
        extras: &[],
        modos: &[Modo::Editar, Modo::TrocarPessoa],
        negativo: true,
        passos: 25,
        passos_fixos: false,
        guia: 5.0,
        largura: 832,
        altura: 480,
        multiplo: 16,
        area_max: 832 * 480,
        quadros: 81,
        quadros_max: 81,
        passo_quadros: 4,
        fps: 16,
        licencas: &[Licenca { de: "Wan2.1 VACE 1.3B (Alibaba)", nome: "Apache 2.0", url: "https://huggingface.co/Wan-AI/Wan2.1-VACE-1.3B" }, UMT5],
        resumo_licenca: LIVRE,
        aceite: "",
        uso: uso(9000, 11000),
        vram_minima: 4 * GB,
    },
    ModeloVideo {
        id: "wan2.1-vace-14b",
        nome: "Wan 2.1 VACE 14B",
        descricao: "O melhor para mudar um vídeo e trocar a pessoa. Muito pesado e lento: cada 5 segundos é um trabalho longo.",
        dica: "Descreva a cena inteira como ela deve ficar, e não só a mudança, de preferência em inglês.",
        pecas: &[("--diffusion-model", &WAN21_VACE_14B), ("--t5xxl", &UMT5_XXL), ("--vae", &VAE_WAN21)],
        extras: &[],
        modos: &[Modo::TrocarPessoa, Modo::Editar],
        negativo: true,
        passos: 25,
        passos_fixos: false,
        guia: 5.0,
        largura: 832,
        altura: 480,
        multiplo: 16,
        area_max: 1280 * 720,
        quadros: 81,
        quadros_max: 81,
        passo_quadros: 4,
        fps: 16,
        licencas: &[Licenca { de: "Wan2.1 VACE 14B (Alibaba)", nome: "Apache 2.0", url: "https://huggingface.co/Wan-AI/Wan2.1-VACE-14B" }, UMT5],
        resumo_licenca: LIVRE,
        aceite: "",
        uso: uso(10400, 21000),
        vram_minima: 8 * GB,
    },
    ModeloVideo {
        // o mesmo id da aba Imagem: os arquivos são os mesmos
        id: "ltx-2.3",
        nome: "LTX-2.3",
        descricao: "Vídeo de um texto ou de imagens em 8 passos. É o mesmo da aba Imagem: baixar ou remover vale para os dois. Aqui ele sai sem som.",
        dica: "Descreva em inglês, em frases, como a cena de um filme.",
        pecas: &[("--diffusion-model", &LTX_23), ("--llm", &GEMMA3_12B), ("--embeddings-connectors", &LTX_23_LIGACAO), ("--vae", &VAE_LTX_23)],
        extras: &["--sampling-method", "euler"],
        modos: &[Modo::Texto, Modo::Imagem, Modo::Continuar],
        negativo: false,
        passos: 8,
        passos_fixos: false,
        guia: 1.0,
        largura: 832,
        altura: 480,
        multiplo: 32,
        area_max: 1280 * 704,
        quadros: 97,
        quadros_max: 121,
        passo_quadros: 8,
        fps: 24,
        licencas: &[
            Licenca { de: "LTX-2.3 (Lightricks)", nome: "LTX-2 Community License", url: "https://github.com/Lightricks/LTX-2/blob/main/LICENSE-2" },
            Licenca { de: "Gemma 3 12B (Google), que lê o texto", nome: "Gemma Terms of Use", url: "https://ai.google.dev/gemma/terms" },
        ],
        resumo_licenca: "livre para quem fatura menos de US$ 10 milhões por ano",
        aceite: ACEITE_LTX,
        uso: uso(10400, 22000),
        vram_minima: 8 * GB,
    },
    ModeloVideo {
        id: "rife-4.26",
        nome: "RIFE 4.26",
        descricao: "Aumenta os quadros por segundo de um vídeo pronto: cria os que faltam entre dois quadros, e o movimento fica liso.",
        dica: "A duração e a cena não mudam. Onde a cena corta ou algo passa rápido demais, os quadros novos podem sair borrados.",
        pecas: &[],
        extras: &[],
        modos: &[Modo::AumentarQuadros],
        negativo: false,
        passos: 1,
        passos_fixos: true,
        guia: 1.0,
        largura: 1280,
        altura: 720,
        multiplo: 2,
        area_max: midia::MAX_LADO * midia::MAX_LADO,
        quadros: 1,
        quadros_max: 1,
        passo_quadros: 1,
        fps: 60,
        licencas: &[
            Licenca { de: "RIFE (hzwer)", nome: "MIT", url: "https://github.com/hzwer/Practical-RIFE/blob/main/LICENSE" },
            Licenca { de: "rife-ncnn-vulkan (nihui e TNTwise), que roda o RIFE", nome: "MIT", url: "https://github.com/TNTwise/rife-ncnn-vulkan/blob/master/LICENSE" },
        ],
        resumo_licenca: LIVRE,
        aceite: "",
        uso: uso(2 * 1024, 2 * 1024),
        vram_minima: 2 * GB,
    },
];

pub fn achar(id: &str) -> Option<&'static ModeloVideo> {
    MODELOS.iter().find(|m| m.id == id)
}

/// O nome serve como padrão da função? Um modelo, ou um nível.
pub fn conferir_nome(nome: &str) -> Result<(), String> {
    if crate::nivel::por_nivel(nome) {
        return crate::nivel::ler(nome).map(|_| ());
    }
    // o que só aumenta os quadros não gera nada: não serve de padrão
    achar(nome).filter(|m| !m.aumenta()).map(|_| ()).ok_or_else(|| format!("modelo de vídeo desconhecido: \"{nome}\" (use {})", MODELOS.iter().filter(|m| !m.aumenta()).map(|m| m.id).collect::<Vec<_>>().join(", ")))
}

impl ModeloVideo {
    pub fn faz(&self, modo: Modo) -> bool {
        self.modos.contains(&modo)
    }
    /// É o RIFE: tem programa e pasta próprios, e não divide nada com as imagens.
    pub fn aumenta(&self) -> bool {
        self.faz(Modo::AumentarQuadros)
    }
    pub fn bytes(&self) -> u64 {
        if self.aumenta() {
            return DO_RIFE.iter().map(|p| p.comprimido).sum();
        }
        self.pecas.iter().map(|p| p.1.bytes).sum::<u64>() + PROGRAMA.bytes
    }
    pub fn arquivo(&self, opcao: &str) -> &'static str {
        self.pecas.iter().find(|p| p.0 == opcao).map_or("", |p| p.1.nome)
    }
    /// A quantidade de quadros que o modelo aceita, igual ou logo acima de `n`.
    pub fn quadros_validos(&self, n: u32) -> u32 {
        let p = self.passo_quadros;
        (n.saturating_sub(1).div_ceil(p) * p + 1).clamp(p + 1, self.quadros_max)
    }
}

/// Os pesos deste modelo estão todos na pasta?
fn no_disco(pasta: &Path, m: &ModeloVideo) -> bool {
    !m.aumenta() && m.pecas.iter().all(|(_, a)| do_tamanho(&pasta.join(a.nome), a.bytes))
}

/// Algum modelo de vídeo baixado, fora o `fora`, usa este arquivo? Quem remove um modelo de imagem pergunta antes.
pub(crate) fn usa(pasta: &Path, nome: &str, fora: &str) -> bool {
    usa_com(nome, fora, &|m| no_disco(pasta, m))
}

pub(super) fn usa_com(nome: &str, fora: &str, baixado: &dyn Fn(&ModeloVideo) -> bool) -> bool {
    MODELOS.iter().any(|m| m.id != fora && m.pecas.iter().any(|(_, a)| a.nome == nome) && baixado(m))
}

pub(crate) fn algum_no_disco(pasta: &Path) -> bool {
    MODELOS.iter().any(|m| no_disco(pasta, m))
}

/// O arquivo de um pedaço do zip que começa no cabeçalho dele.
pub(super) fn abrir_pedaco(b: &[u8], p: &Pedaco) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let ruim = |e: &dyn std::fmt::Display| format!("{} não abre: {e}", p.nome);
    let mut b = b;
    let f = zip::read::read_zipfile_from_stream(&mut b).map_err(|e| ruim(&e))?.ok_or_else(|| ruim(&"não há um arquivo ali"))?;
    if !f.name().is_ok_and(|n| n.ends_with(p.nome)) {
        return Err(ruim(&"é outro arquivo"));
    }
    let mut v = Vec::new();
    f.take(p.bytes + 1).read_to_end(&mut v).map_err(|e| ruim(&e))?;
    Ok(v)
}

#[derive(Default, Clone)]
pub(super) struct Baixando {
    feitos: u64,
    total: u64,
    etapa: String,
    erro: String,
    andando: bool,
    sinal: Arc<AtomicBool>,
}

impl Video {
    /// `dados\video\quadros`: o RIFE e o programa dele.
    pub(super) fn pasta_rife(&self) -> PathBuf {
        self.pasta.join("quadros")
    }

    fn partes(&self, m: &'static ModeloVideo) -> Vec<(&'static Arquivo, PathBuf)> {
        let i = &self.imagens;
        std::iter::once((&PROGRAMA, i.pasta_programa().join(PROGRAMA.nome))).chain(m.pecas.iter().map(|(_, a)| (*a, i.pasta_modelos().join(a.nome)))).collect()
    }

    fn tem(&self, a: &Arquivo, lugar: &Path) -> bool {
        if a.nome == PROGRAMA.nome { self.imagens.tem_programa() } else { do_tamanho(lugar, a.bytes) }
    }

    fn falta(&self, m: &'static ModeloVideo) -> u64 {
        if m.aumenta() {
            return DO_RIFE.iter().filter(|p| !do_tamanho(&self.pasta_rife().join(p.nome), p.bytes)).map(|p| p.comprimido).sum();
        }
        self.partes(m).iter().filter(|(a, p)| !self.tem(a, p)).map(|(a, _)| a.bytes).sum()
    }

    pub fn modelo_baixado(&self, m: &'static ModeloVideo) -> bool {
        self.falta(m) == 0
    }

    pub(super) fn candidatos(&self, modo: Option<Modo>) -> Vec<crate::nivel::Candidato> {
        MODELOS
            .iter()
            .filter(|m| modo.map_or(!m.aumenta(), |x| m.faz(x)))
            .zip((0..MODELOS.len() as u32).rev())
            .map(|(m, preferencia)| {
                let carregado = self.imagens.residente().tem("video", m.id);
                let cabe = if carregado { Cabe::Agora } else { Self::cabe(m) };
                crate::nivel::Candidato { nome: m.id.into(), uso: m.uso, cabe, pronto: self.modelo_baixado(m), carregado, preferencia }
            })
            .collect()
    }

    pub fn andamento_do_download(&self, m: &'static ModeloVideo) -> crate::baixaveis::Andamento {
        let d = self.baixando.lock().unwrap().get(m.id).cloned().unwrap_or_default();
        crate::baixaveis::Andamento { andando: d.andando, feitos: d.feitos, total: d.total, etapa: d.etapa, erro: d.erro }
    }

    /// O que a tela mostra de cada modelo.
    pub fn modelos(&self) -> Vec<Value> {
        use crate::sistema::humano;
        let vram = crate::sistema::placas().iter().map(|p| p.vram_total).max().unwrap_or(0);
        let ram = crate::sistema::memoria().total;
        MODELOS
            .iter()
            .map(|m| {
                let motivo = if vram == 0 {
                    "precisa de uma placa de vídeo NVIDIA".into()
                } else if vram < m.vram_minima {
                    format!("a placa tem {}; o mínimo é {}", humano(vram), humano(m.vram_minima))
                } else if ram / 8 * 7 < m.uso.ram {
                    format!("a máquina tem {} de RAM; o uso estimado é {}", humano(ram), humano(m.uso.ram))
                } else if !tem_tudo_do_windows() {
                    FALTA_VISUAL_C.into()
                } else {
                    String::new()
                };
                let licencas: Vec<Licenca> = m.licencas.iter().copied().chain((!m.aumenta()).then_some(LICENCA_PROGRAMA)).collect();
                json!({
                    "id": m.id, "nome": m.nome, "descricao": m.descricao, "dica": m.dica, "modos": m.modos,
                    "nivel": m.uso.nivel().map(crate::nivel::Nivel::nome), "vram": m.uso.vram, "ram": m.uso.ram, "medido": m.uso.medido,
                    "negativo": m.negativo, "passos": m.passos, "passos_fixos": m.passos_fixos, "guia": m.guia,
                    "largura": m.largura, "altura": m.altura, "multiplo": m.multiplo, "area_max": m.area_max,
                    "quadros": m.quadros, "quadros_max": m.quadros_max, "fps": m.fps, "forca_padrao": FORCA_PADRAO,
                    "licencas": licencas, "resumo_licenca": m.resumo_licenca,
                    "cabe": motivo.is_empty(), "motivo": motivo, "baixado": self.modelo_baixado(m),
                })
            })
            .collect()
    }

    // ─── baixar ──────────────────────────────────────────────────────────────────────────────────

    /// Começa (ou continua) em segundo plano. O aceite já foi conferido por `Nucleo::baixar_modelo_de`.
    pub fn baixar_modelo(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let m = achar(id).ok_or("modelo de vídeo desconhecido")?;
        if self.modelo_baixado(m) {
            return Ok(());
        }
        let pasta = self.imagens.pasta_modelos();
        std::fs::create_dir_all(&pasta).map_err(|e| format!("não deu para criar {}: {e}", pasta.display()))?;
        let ja: u64 = if m.aumenta() { Vec::new() } else { self.partes(m) }.iter().filter(|(a, p)| !self.tem(a, p)).flat_map(|(_, p)| [parcial(p), novo(p)]).map(|p| p.metadata().map_or(0, |x| x.len())).sum();
        let precisa = self.falta(m).saturating_sub(ja) + GB;
        if let Some(livre) = espaco_livre(&pasta)
            && livre < precisa
        {
            return Err(format!("falta espaço no disco: precisa de {} livres e há {}", crate::sistema::humano(precisa), crate::sistema::humano(livre)));
        }
        let sinal = Arc::new(AtomicBool::new(false));
        {
            let mut b = self.baixando.lock().unwrap();
            // os modelos dividem arquivos: um download por vez
            if b.values().any(|d| d.andando) {
                return if b.get(id).is_some_and(|d| d.andando) { Ok(()) } else { Err("outro modelo de vídeo está baixando: espere ou cancele".into()) };
            }
            b.insert(m.id, Baixando { andando: true, total: m.bytes(), sinal: sinal.clone(), ..Default::default() });
        }
        let eu = self.clone();
        std::thread::spawn(move || {
            let r = if m.aumenta() { eu.baixar_rife(m, &sinal) } else { eu.baixar_partes(m, &sinal) };
            let mut b = eu.baixando.lock().unwrap();
            let d = b.entry(m.id).or_default();
            d.andando = false;
            d.etapa.clear();
            d.erro = match r {
                Ok(()) => String::new(),
                _ if sinal.load(Ordering::Relaxed) => "cancelado: baixar de novo continua daqui".into(),
                Err(e) => e,
            };
            eu.registro.publicar(json!({ "tipo": "video", "acao": "download", "modelo": m.id, "erro": d.erro }));
        });
        Ok(())
    }

    pub fn cancelar_download(&self, id: &str) {
        if let Some(d) = self.baixando.lock().unwrap().get(id) {
            d.sinal.store(true, Ordering::Relaxed);
        }
    }

    fn baixar_partes(&self, m: &'static ModeloVideo, sinal: &AtomicBool) -> Result<(), String> {
        let andar = |feitos: u64, etapa: &str| {
            if let Some(d) = self.baixando.lock().unwrap().get_mut(m.id) {
                (d.feitos, d.etapa) = (feitos, etapa.into());
            }
        };
        let mut base = 0;
        for (a, lugar) in self.partes(m) {
            if !self.tem(a, &lugar) {
                let etapa = format!("baixando {}", a.nome);
                std::fs::create_dir_all(lugar.parent().unwrap_or(&self.pasta)).map_err(|e| format!("disco: {e}"))?;
                let novo = novo(&lugar);
                // já inteiro: parou na conferência
                if !do_tamanho(&novo, a.bytes) {
                    crate::baixar::baixar_arquivo(a.url, None, &novo, a.bytes, sinal, |f| andar(base + f, &etapa))?;
                }
                andar(base + a.bytes, &format!("conferindo {}", a.nome));
                let achado = hash_de(&novo, sinal)?;
                if sinal.load(Ordering::Relaxed) {
                    return Err("cancelado".into());
                }
                if achado != a.sha256 {
                    let _ = std::fs::remove_file(&novo);
                    return Err(format!("{} não confere com o original: baixe de novo", a.nome));
                }
                if a.nome == PROGRAMA.nome {
                    abrir_programa(&novo, &self.imagens.pasta_programa())?;
                    std::fs::remove_file(&novo).map_err(|e| format!("disco: {e}"))?;
                } else {
                    std::fs::rename(&novo, &lugar).map_err(|e| format!("disco: {e}"))?;
                }
            }
            base += a.bytes;
            andar(base, "");
        }
        Ok(())
    }

    /// Só os arquivos usados, tirados de dentro do pacote; cada um é conferido depois de aberto.
    fn baixar_rife(&self, m: &'static ModeloVideo, sinal: &AtomicBool) -> Result<(), String> {
        let andar = |feitos: u64, etapa: &str| {
            if let Some(d) = self.baixando.lock().unwrap().get_mut(m.id) {
                (d.feitos, d.etapa) = (feitos, etapa.into());
            }
        };
        let disco = |e: std::io::Error| format!("disco: {e}");
        let mut base = 0;
        for p in DO_RIFE {
            let lugar = self.pasta_rife().join(p.nome);
            if !do_tamanho(&lugar, p.bytes) {
                let etapa = format!("baixando {}", p.nome);
                andar(base, &etapa);
                // antes dos dados vem o cabeçalho, com o nome: 512 bytes sobram
                let b = crate::baixar::baixar_faixa(PACOTE_RIFE, p.de, p.comprimido + 512, sinal, |f| andar(base + f.min(p.comprimido), &etapa))?;
                std::fs::create_dir_all(lugar.parent().unwrap_or(&self.pasta)).map_err(disco)?;
                let novo = novo(&lugar);
                std::fs::write(&novo, abrir_pedaco(&b, p)?).map_err(disco)?;
                if hash_de(&novo, sinal)? != p.sha256 {
                    let _ = std::fs::remove_file(&novo);
                    return Err(if sinal.load(Ordering::Relaxed) { "cancelado".into() } else { format!("{} não confere com o original: baixe de novo", p.nome) });
                }
                std::fs::rename(&novo, &lugar).map_err(disco)?;
            }
            base += p.comprimido;
            andar(base, "");
        }
        Ok(())
    }

    /// O programa do RIFE, conferido antes de abrir.
    pub(super) fn conferir_rife(&self) -> Result<PathBuf, String> {
        let (pasta, nunca) = (self.pasta_rife(), AtomicBool::new(false));
        for p in DO_RIFE {
            if hash_de(&pasta.join(p.nome), &nunca).ok().as_deref() != Some(p.sha256) {
                return Err(format!("o RIFE foi alterado ou está incompleto ({}): remova o modelo e baixe de novo", p.nome));
            }
        }
        Ok(pasta.join(PROGRAMA_RIFE))
    }

    // ─── remover ─────────────────────────────────────────────────────────────────────────────────

    /// Os arquivos que são só deste modelo. O de mesmo id nas imagens é o mesmo modelo: não segura os arquivos.
    fn o_que_apaga(&self, m: &'static ModeloVideo) -> Vec<PathBuf> {
        let pasta = self.imagens.pasta_modelos();
        let das_imagens = |nome: &str| {
            crate::imagens::modelos::todos().iter().any(|o| o.id != m.id && self.imagens.modelo_baixado(o) && o.pecas().iter().any(|p| p.arquivo.nome == nome))
        };
        m.pecas
            .iter()
            .filter(|(_, a)| !usa(&pasta, a.nome, m.id) && !das_imagens(a.nome))
            .map(|(_, a)| pasta.join(a.nome))
            .flat_map(|p| [novo(&p), parcial(&p), p])
            .filter(|p| p.exists())
            .collect()
    }

    /// Apaga os arquivos que são só deste modelo; nunca com um deles baixando ou gerando. Os vídeos feitos ficam.
    pub fn remover_modelo(&self, id: &str) -> Result<(), String> {
        let m = achar(id).ok_or("modelo de vídeo desconhecido")?;
        // a trava fica até o fim: nenhum download começa no meio
        let mut b = self.baixando.lock().unwrap();
        if b.values().any(|d| d.andando) {
            return Err("há um modelo de vídeo baixando: cancele antes de remover".into());
        }
        if self.imagens.gerando() {
            return Err("há uma imagem sendo gerada: espere terminar ou cancele".into());
        }
        if self.ocupado.swap(true, Ordering::SeqCst) {
            return Err("há um vídeo sendo gerado: espere terminar ou cancele".into());
        }
        let r = (|| {
            if m.aumenta() {
                return if self.pasta_rife().exists() { crate::cadastro::apagar_pasta(&self.pasta_rife()) } else { Ok(()) };
            }
            self.imagens.residente().soltar_se_parado();
            for p in self.o_que_apaga(m) {
                crate::cadastro::apagar_arquivo(&p)?;
            }
            let i = &self.imagens;
            if !algum_no_disco(&i.pasta_modelos()) && !crate::imagens::modelos::todos().iter().any(|o| i.modelo_baixado(o)) {
                crate::cadastro::apagar_pasta(&i.pasta_programa())?;
            }
            Ok(())
        })();
        self.ocupado.store(false, Ordering::SeqCst);
        b.remove(m.id);
        r
    }

    // ─── onde roda ───────────────────────────────────────────────────────────────────────────────

    /// Cabe agora, só fechando programas, ou nunca nesta máquina?
    pub fn cabe(m: &ModeloVideo) -> Cabe {
        let vram = crate::sistema::placas().iter().map(|p| p.vram_total).max().unwrap_or(0);
        match () {
            _ if vram < m.vram_minima || crate::sistema::memoria().total / 8 * 7 < m.uso.ram => Cabe::Nao,
            _ if Self::escolher_placa(m).is_ok() => Cabe::Agora,
            _ => Cabe::SeLiberar,
        }
    }

    /// A placa com mais memória livre e quanto dá para usar dela; ou o que falta. A mesma conta das imagens.
    pub(super) fn escolher_placa(m: &ModeloVideo) -> Result<(crate::sistema::Placa, u64), Falha> {
        let h = crate::sistema::humano;
        let falta = |o_que: &str, precisa: u64, livre: u64| {
            Falha::nova(
                ex::CodigoErro::ModeloIndisponivel,
                format!("falta {o_que}: o {} precisa de {} e dá para usar {} agora sem travar o computador. Feche programas ou tire o modelo de conversa da memória (tela Modelos) e tente de novo", m.nome, h(precisa), h(livre)),
            )
            .com_motivo("sem_memoria")
        };
        let (placa, vram, margem) = crate::sistema::placas()
            .into_iter()
            .map(|p| {
                let c = Conta::agora(&format!("gpu:{}", p.indice), &Uso::default(), &Uso::default());
                (p, c.vram.livre.saturating_sub(c.vram.margem), c.ram.margem)
            })
            .max_by_key(|(_, vram, _)| *vram)
            .ok_or_else(|| Falha::nova(ex::CodigoErro::ModeloIndisponivel, "gerar vídeo precisa de uma placa de vídeo NVIDIA").com_motivo("sem_placa"))?;
        if vram < m.vram_minima {
            return Err(falta("memória na placa de vídeo", m.vram_minima, vram));
        }
        if let Some((o_que, precisa, livre)) = falta_no_computador(&m.uso, &crate::nivel::memoria(), margem) {
            return Err(falta(o_que, precisa, livre));
        }
        Ok((placa, vram))
    }
}
