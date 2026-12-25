//! Os modelos 3D que rodam neste computador: o que são, quanto pedem, baixar, conferir e remover.
//!
//! ```text
//! dados\3d\modelos\triposr\             model.ckpt
//! dados\3d\modelos\trellis2-512\        pesos do nível médio (birefnet.gguf é um hard link para comum\)
//! dados\3d\modelos\trellis2-1024\       pesos do nível alto
//! dados\3d\modelos\trellis2-comum\      o programa (trellis.cpp) e o recorte de fundo (BiRefNet), um download próprio: o TRELLIS.2 o
//!                                       usa e o traz se faltar, mas removê-lo não o leva junto
//! ```
//!
//! Tudo vem de uma versão fixa com o SHA-256 escrito aqui. Um arquivo só ganha o nome final depois de conferido, e os
//! programas são conferidos de novo a cada execução.

use super::*;
use crate::cadastro;
use sha2::{Digest, Sha256};
use std::io::Read;

pub const TRIPOSR: &str = "triposr";
pub const TRELLIS_512: &str = "trellis2-512";
pub const TRELLIS_1024: &str = "trellis2-1024";
/// O recorte de fundo sozinho: das imagens, da troca de pessoa em vídeo e do TRELLIS.2.
pub const RECORTADOR: &str = "birefnet";
const COMUM: &str = "trellis2-comum";
const RECORTE: &str = "birefnet.gguf";
const GB: u64 = 1 << 30;

/// Quanto um modelo pode ocupar no pico, de VRAM e de RAM. (A voz tem um tipo igual em `nivel.rs`.)
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Nivel {
    /// < 2,5 GB
    Baixo,
    /// < 5 GB
    Medio,
    /// < 16 GB
    Alto,
}

impl Nivel {
    pub fn limite(self) -> u64 {
        match self {
            Nivel::Baixo => 5 * GB / 2,
            Nivel::Medio => 5 * GB,
            Nivel::Alto => 16 * GB,
        }
    }

    /// O menor nível em que o pico medido cabe.
    pub fn de(pico: Pico) -> Option<Nivel> {
        [Nivel::Baixo, Nivel::Medio, Nivel::Alto].into_iter().find(|n| pico.vram.max(pico.ram) < n.limite())
    }
}

/// O maior uso medido (`docs/3D.md`), do processo inteiro.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Pico {
    pub vram: u64,
    pub ram: u64,
}

struct Arquivo {
    nome: &'static str,
    url: &'static str,
    bytes: u64,
    sha256: &'static str,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Licenca {
    pub de: &'static str,
    pub nome: &'static str,
    pub url: &'static str,
}

#[derive(Clone, Copy)]
pub struct ModeloLocal {
    pub id: &'static str,
    /// o do catálogo de que este é uma versão (o próprio, nos do catálogo)
    pub base: &'static str,
    pub nome: &'static str,
    pub descricao: &'static str,
    /// lado da grade: 256 (TripoSR), 512 ou 1024
    pub resolucao: u32,
    pub pico: Pico,
    pub textura: bool,
    /// roda também sem placa NVIDIA
    pub cpu: bool,
    pub licencas: &'static [Licenca],
    /// O que a pessoa precisa aceitar antes de baixar (vazio = nada).
    pub aceite: &'static str,
    arquivos: &'static [Arquivo],
}

macro_rules! trellis {
    ($pasta:literal, $nome:literal, $bytes:literal, $sha:literal) => {
        Arquivo {
            nome: concat!($nome, ".gguf"),
            url: concat!("https://huggingface.co/ilintar/trellis2-gguf/resolve/b351a711f70feb136c98297c501a69b28586e594/", $pasta, $nome, ".gguf"),
            bytes: $bytes,
            sha256: $sha,
        }
    };
}

const LICENCAS_TRELLIS: &[Licenca] = &[
    Licenca { de: "TRELLIS.2 (Microsoft)", nome: "MIT", url: "https://huggingface.co/microsoft/TRELLIS.2-4B" },
    Licenca { de: "trellis.cpp e ggml", nome: "MIT", url: "https://github.com/pwilkin/trellis.cpp/blob/main/LICENSE" },
    Licenca { de: "DINOv3 (Meta)", nome: "DINOv3 License", url: "https://github.com/facebookresearch/dinov3/blob/main/LICENSE.md" },
    Licenca { de: "BiRefNet", nome: "MIT", url: "https://huggingface.co/ZhengPeng7/BiRefNet" },
    Licenca { de: "bibliotecas CUDA (NVIDIA)", nome: "NVIDIA CUDA EULA", url: "https://docs.nvidia.com/cuda/eula/index.html" },
];
const ACEITE_DINOV3: &str = "Este modelo usa o DINOv3, da Meta, que tem licença própria. Ela permite uso comercial, mas proíbe usar o DINOv3 em atividades militares ou de guerra, nucleares, de espionagem, no desenvolvimento ou uso de armas de fogo ou armas ilegais, e por quem está sob sanções; também proíbe engenharia reversa. Ao baixar, você aceita a DINOv3 License.";

/// Do mais leve ao mais pesado.
pub const MODELOS: &[ModeloLocal] = &[
    ModeloLocal {
        id: TRIPOSR,
        base: TRIPOSR,
        nome: "TripoSR",
        descricao: "Rápido: segundos por peça. Malha com cor por vértice, sem textura; serve para peça vista de longe.",
        resolucao: 256,
        pico: Pico { vram: 450 << 20, ram: 250 << 20 },
        textura: false,
        cpu: true,
        licencas: &[Licenca { de: "TripoSR (Tripo AI e Stability AI)", nome: "MIT", url: "https://huggingface.co/stabilityai/TripoSR" }],
        aceite: "",
        arquivos: &[Arquivo {
            nome: "model.ckpt",
            url: "https://huggingface.co/stabilityai/TripoSR/resolve/5b521936b01fbe1890f6f9baed0254ab6351c04a/model.ckpt",
            bytes: 1_677_246_742,
            sha256: "429e2c6b22a0923967459de24d67f05962b235f79cde6b032aa7ed2ffcd970ee",
        }],
    },
    ModeloLocal {
        id: TRELLIS_512,
        base: TRELLIS_512,
        nome: "TRELLIS.2 512",
        descricao: "Forma fiel e textura PBR (cor, metal e rugosidade). Pesos comprimidos em 4 bits.",
        resolucao: 512,
        pico: Pico { vram: 4300 << 20, ram: 3900 << 20 },
        textura: true,
        cpu: false,
        licencas: LICENCAS_TRELLIS,
        aceite: ACEITE_DINOV3,
        arquivos: &[
            trellis!("q4/", "dinov3", 172662976, "6473cf96fd275bf84f5cc0556975a2abaa10b641e4a07101dcad561df1917ef2"),
            trellis!("q4/", "ss_flow", 730496672, "a43c6393ee4a763a03e382de750d4f62752bacf969940442fd856230e62b88c2"),
            trellis!("q4/", "ss_dec", 147379392, "2790b5eecb261cc877d9bf175ce2bd6dd48cd65be8c042c5f5bc023dfca01cf7"),
            trellis!("q4/", "shape_flow_512", 730520576, "de7b87a92280035258c94314258e3b8314de39e5f001eac1ada0b4087785fb63"),
            trellis!("q4/", "shape_dec", 845423552, "79a52ddfed3454f724683940c11cfbfcf76c427ab3b7fdeb4c3cfc6d26647de4"),
            trellis!("q4/", "tex_flow_512", 730548224, "fff7bca6418ad607b8b9ff24034ff63f591d0a9b72f308960bffd6f5cd17390b"),
            trellis!("q4/", "tex_dec", 845414272, "20b208e402db907c6800dd4ad486a0d6e927e4511a6ff87fb51049794988927b"),
            trellis!("", "shape_enc", 709034016, "12537fb8dfb976a557d7b07cd4be3d058af6b9bdf9f89a363d01a771e50bb528"),
        ],
    },
    ModeloLocal {
        id: TRELLIS_1024,
        base: TRELLIS_1024,
        nome: "TRELLIS.2 1024",
        descricao: "A melhor qualidade: detalhe fino e textura de 2048. Pesos em 8 bits; leva vários minutos.",
        resolucao: 1024,
        pico: Pico { vram: 15 * GB / 2, ram: 11 * GB + GB / 8 },
        textura: true,
        cpu: false,
        licencas: LICENCAS_TRELLIS,
        aceite: ACEITE_DINOV3,
        arquivos: &[
            trellis!("q8/", "dinov3", 323657920, "0dd4ffd4b46a248f5b7d49c35275d68461fbf73f57ddb4c1fa8afb4f7bb45a0d"),
            trellis!("q8/", "ss_flow", 1376059040, "ea6d8a42b20661a5c6a52e5ffbdc1df7aca9b212792193873b418c69f871422c"),
            trellis!("q8/", "ss_dec", 147379392, "2790b5eecb261cc877d9bf175ce2bd6dd48cd65be8c042c5f5bc023dfca01cf7"),
            trellis!("q8/", "shape_flow_512", 1376125952, "29b639f4ff22ded8f91b619376a835f64b9874b0ebcadb9ac6c305195bf5d1f9"),
            trellis!("q8/", "shape_flow_1024", 1376125952, "997e9fc10ab95fda11c4cd1cbaf425101980ac36a2ef80e9c83e0b9c4bfc9680"),
            trellis!("q8/", "shape_dec", 881361568, "0de7c7a675022dd8696d526a9279e5a50b2a35c8a79452f434a72dc53d40f169"),
            trellis!("q8/", "tex_flow_512", 1376178176, "389a2cbdda59d53b21e5989650d9d36b7ac603266eaef06712cd07a9fc377210"),
            trellis!("q8/", "tex_flow_1024", 1376178176, "cb2cb3aee74ba09c018f918ed8c146bc7e4f96335b61fa0d1fc1ff1a7811e6da"),
            trellis!("q8/", "tex_dec", 881344576, "88b4fced46455e02f316664d5c43584a311921dd9a1cdc1b7b7d981cca9214d4"),
            trellis!("", "shape_enc", 709034016, "12537fb8dfb976a557d7b07cd4be3d058af6b9bdf9f89a363d01a771e50bb528"),
        ],
    },
];

/// Só o programa e o BiRefNet, sem nenhum peso do DINOv3: com `--bg-only`, o programa abre `birefnet.gguf` e para antes do resto.
/// Fica fora do catálogo: não faz peças 3D.
pub static RECORTE_DE_FUNDO: ModeloLocal = ModeloLocal {
    id: RECORTADOR,
    base: RECORTADOR,
    nome: "Recorte de fundo (BiRefNet)",
    descricao: "Tira o fundo das imagens e acha a pessoa ao trocá-la num vídeo. O TRELLIS.2 usa os mesmos arquivos: quem já tem um não baixa de novo.",
    resolucao: 0,
    // estimado: ~0,45 GB de pesos e ~0,9 GB de contas, pelo código do programa; não medido
    pico: Pico { vram: 1400 << 20, ram: 1500 << 20 },
    textura: false,
    cpu: false,
    licencas: &[
        Licenca { de: "BiRefNet", nome: "MIT", url: "https://huggingface.co/ZhengPeng7/BiRefNet" },
        Licenca { de: "trellis.cpp e ggml", nome: "MIT", url: "https://github.com/pwilkin/trellis.cpp/blob/main/LICENSE" },
        Licenca { de: "bibliotecas CUDA (NVIDIA)", nome: "NVIDIA CUDA EULA", url: "https://docs.nvidia.com/cuda/eula/index.html" },
    ],
    aceite: "",
    arquivos: &[],
};

const PACOTE: Arquivo = Arquivo {
    nome: "trellis-cuda-windows-x64.zip",
    url: "https://github.com/pwilkin/trellis.cpp/releases/download/v0.8.1/trellis-cuda-windows-x64.zip",
    bytes: 715_040_905,
    sha256: "d2ea7b57174d3bff438064faf0b5fbcc55c29c31e6bba5f41030936fa366ed48",
};
const FUNDO: Arquivo = trellis!("", "birefnet", 882749024, "10c5dd4dcac904cf81c9a16180eb66f167dd52ab55867f54a44567b0b2babbc1");

/// O que sai do pacote (o `trellis-cli.exe` dele fica: o motor leva o seu). Conferidos a cada execução.
const DLLS: &[(&str, u64, &str)] = &[
    ("cublas64_13.dll", 51_569_776, "101ae2b98be62704ec96e90a3c49373b76122fc6b502497a7b6fae9ab0f01564"),
    ("cublasLt64_13.dll", 480_693_360, "517b6a69ac9faa7354cffcbd92179aec0cc18a8f6237d36b28d9adfe8c912d8d"),
    ("cudart64_13.dll", 540_784, "352ba4ebe61e9a3b171f357a3daf5dd15b6af4a9857673ff893bd6fd2964c075"),
    ("ggml-base.dll", 670_720, "2631d4f7218f1b4e17b6052295b318270f4073e1accf6f12c83faa51b5e92705"),
    ("ggml-cpu.dll", 857_600, "a7b5b39d35146006c18acd266aad5af86aa1abd5ae72d86380afa94f215fb6cd"),
    ("ggml-cuda.dll", 325_486_080, "5305f9d43ac68c0675802a21a1c40aebf3bc3e7d80fa7ac13f25c863049b5103"),
    ("ggml.dll", 61_952, "c0813d97873d9d5a3dec617bdd1c5034ace62985b6cc9962597b51be9d15b853"),
];
/// Compilado por `ferramentas/compilar-trellis.ps1` de um commit fixo do trellis.cpp (MIT).
#[cfg(windows)]
static PROGRAMA: &[u8] = include_bytes!("../../recursos/trellis-cli.exe");
#[cfg(not(windows))]
static PROGRAMA: &[u8] = &[];

/// Os que a pessoa adicionou, das mesmas famílias.
static ADICIONADOS: cadastro::Extras<ModeloLocal> = cadastro::Extras::novo();

/// Os adicionados e o catálogo, do mais leve ao mais pesado (o último baixado é o que se usa sem escolha: um do catálogo).
pub fn todos() -> Vec<&'static ModeloLocal> {
    ADICIONADOS.lista().into_iter().chain(MODELOS).collect()
}

pub fn achar(id: &str) -> Option<&'static ModeloLocal> {
    todos().into_iter().find(|m| m.id == id)
}

/// Os que fazem peças e o recorte de fundo: o que se baixa e remove.
fn achar_para_baixar(id: &str) -> Option<&'static ModeloLocal> {
    if id == RECORTADOR { Some(&RECORTE_DE_FUNDO) } else { achar(id) }
}

/// Este modelo é um TripoSR?
pub fn e_triposr(id: &str) -> bool {
    achar(id).is_some_and(|m| !m.trellis())
}

pub fn trocar_adicionados(l: &[cadastro::Adicionado]) {
    ADICIONADOS.trocar(l.iter().filter_map(do_cadastro).collect());
}

fn do_cadastro(a: &cadastro::Adicionado) -> Option<ModeloLocal> {
    use cadastro::preso;
    let b = MODELOS.iter().find(|m| m.id == a.base)?;
    // o TripoSR apontado é aberto onde está; o TRELLIS.2 pede os arquivos juntos, por links na pasta do motor
    let nome = |p: &cadastro::Parte| if a.local() && !b.trellis() { p.caminho.clone() } else { p.nome.clone() };
    let arquivos: Vec<Arquivo> = a.partes.iter().map(|p| Arquivo { nome: preso(&nome(p)), url: preso(&p.url), bytes: p.bytes, sha256: preso(&p.sha256) }).collect();
    let url = if a.licenca_url.is_empty() { b.licencas[0].url } else { preso(&a.licenca_url) };
    let licencas: Vec<Licenca> = std::iter::once(Licenca { de: preso(&a.nome), nome: preso(a.nome_da_licenca()), url }).chain(b.licencas.iter().copied()).collect();
    Some(ModeloLocal {
        id: preso(&a.id),
        nome: preso(&a.nome),
        descricao: preso(&a.descricao()),
        pico: Pico { vram: a.vram, ram: a.ram },
        licencas: Box::leak(licencas.into_boxed_slice()),
        arquivos: Box::leak(arquivos.into_boxed_slice()),
        ..*b
    })
}

impl ModeloLocal {
    pub fn trellis(&self) -> bool {
        self.base != TRIPOSR && !self.recorte()
    }

    fn recorte(&self) -> bool {
        self.base == RECORTADOR
    }

    /// Os nomes que o programa espera na pasta.
    pub fn nomes(&self) -> Vec<&'static str> {
        self.arquivos.iter().map(|a| a.nome).collect()
    }

    pub fn bytes_dos_pesos(&self) -> u64 {
        self.arquivos.iter().map(|a| a.bytes).sum()
    }

    pub fn nivel(&self) -> Option<Nivel> {
        Nivel::de(self.pico)
    }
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

pub(crate) fn hash_de(caminho: &Path, sinal: &AtomicBool) -> Result<String, String> {
    let mut f = std::fs::File::open(caminho).map_err(|e| format!("{}: {e}", caminho.display()))?;
    let (mut h, mut buf) = (Sha256::new(), vec![0u8; 4 << 20]);
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 || sinal.load(Ordering::Relaxed) {
            return Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect());
        }
        h.update(&buf[..n]);
    }
}

pub(crate) fn do_tamanho(p: &Path, bytes: u64) -> bool {
    p.metadata().is_ok_and(|m| m.is_file() && m.len() == bytes)
}

/// Soma dos arquivos de uma pasta. Links para o recorte comum contam no comum.
fn tamanho(pasta: &Path) -> u64 {
    let mut total = 0;
    for e in std::fs::read_dir(pasta).into_iter().flatten().flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() {
            total += tamanho(&e.path());
        } else if t.is_file() {
            total += e.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    total
}

use cadastro::apagar_pasta;

impl Tresd {
    fn pasta_modelos(&self) -> PathBuf {
        self.pasta.join("modelos")
    }

    pub fn pasta_do_modelo(&self, m: &ModeloLocal) -> PathBuf {
        self.pasta_modelos().join(if m.recorte() { COMUM } else { m.id })
    }

    /// O `model.ckpt` de um TripoSR.
    pub(super) fn checkpoint(&self, m: &ModeloLocal) -> PathBuf {
        self.pasta_do_modelo(m).join(m.arquivos.first().map_or("model.ckpt", |a| a.nome))
    }

    /// Junta na pasta do motor, por links, os arquivos de um TRELLIS.2 que a pessoa apontou: o programa quer todos numa pasta só, e
    /// um link não ocupa nada nem mexe nos dela.
    pub(crate) fn ligar_apontado(&self, a: &cadastro::Adicionado) -> Result<(), String> {
        let pasta = self.pasta_modelos().join(&a.id);
        std::fs::create_dir_all(&pasta).map_err(|e| format!("não deu para criar {}: {e}", pasta.display()))?;
        for p in &a.partes {
            if let Err(e) = std::fs::hard_link(&p.caminho, pasta.join(&p.nome)) {
                let _ = apagar_pasta(&pasta);
                return Err(format!("o TRELLIS.2 precisa ficar no mesmo disco do motor ({}), e num disco NTFS: mova a pasta para lá e tente de novo ({e})", self.pasta.display()));
            }
        }
        Ok(())
    }

    pub(super) fn pasta_programa(&self) -> PathBuf {
        self.pasta_modelos().join(COMUM).join("programa")
    }

    /// Cada arquivo do modelo com o lugar final dele (e, no pacote, o que prova que já foi aberto).
    fn partes(&self, m: &'static ModeloLocal) -> Vec<(&'static Arquivo, PathBuf)> {
        let pasta = self.pasta_do_modelo(m);
        let mut v: Vec<_> = m.arquivos.iter().map(|a| (a, pasta.join(a.nome))).collect();
        if m.trellis() || m.recorte() {
            let comum = self.pasta_modelos().join(COMUM);
            v.push((&PACOTE, comum.join(PACOTE.nome)));
            v.push((&FUNDO, comum.join(FUNDO.nome)));
        }
        v
    }

    fn tem(&self, a: &Arquivo, lugar: &Path) -> bool {
        if a.nome == PACOTE.nome { DLLS.iter().all(|(n, b, _)| do_tamanho(&self.pasta_programa().join(n), *b)) } else { do_tamanho(lugar, a.bytes) }
    }

    /// O programa e o modelo que tiram o fundo estão aqui, baixados sozinhos ou com um TRELLIS.2?
    pub(crate) fn recorte_pronto(&self) -> bool {
        self.modelo_baixado(&RECORTE_DE_FUNDO)
    }

    /// Quanto falta baixar.
    fn falta(&self, m: &'static ModeloLocal) -> u64 {
        self.partes(m).iter().filter(|(a, p)| !self.tem(a, p)).map(|(a, _)| a.bytes).sum()
    }

    pub fn modelo_baixado(&self, m: &'static ModeloLocal) -> bool {
        self.falta(m) == 0 && (!m.trellis() || do_tamanho(&self.pasta_do_modelo(m).join(RECORTE), FUNDO.bytes))
    }

    /// O que a tela e o contrato mostram de cada modelo.
    pub fn modelos_locais(&self) -> Vec<Value> {
        let (placas, ram) = (crate::sistema::placas(), crate::sistema::memoria().total);
        let vram = placas.iter().map(|p| p.vram_total).max().unwrap_or(0);
        let baixando = self.baixando.lock().unwrap().clone();
        todos()
            .into_iter()
            .map(|m| {
                let d = baixando.get(m.id).cloned().unwrap_or_default();
                let na_placa = vram >= m.pico.vram;
                let motivo = if !na_placa && !m.cpu {
                    if vram == 0 { "precisa de uma placa NVIDIA RTX".into() } else { format!("a placa tem {}; o pico é {}", crate::sistema::humano(vram), crate::sistema::humano(m.pico.vram)) }
                } else if m.trellis() && !tem_visual_c() {
                    FALTA_VISUAL_C.into()
                } else if ram < m.pico.ram {
                    format!("a máquina tem {} de RAM; o pico é {}", crate::sistema::humano(ram), crate::sistema::humano(m.pico.ram))
                } else {
                    String::new()
                };
                json!({
                    "id": m.id, "nome": m.nome, "descricao": m.descricao, "nivel": m.nivel(), "pico": m.pico,
                    "resolucao": m.resolucao, "textura": m.textura, "cpu": m.cpu, "licencas": m.licencas, "aceite": m.aceite,
                    "cabe": motivo.is_empty(), "motivo": motivo,
                    "bytes": self.partes(m).iter().map(|(a, _)| a.bytes).sum::<u64>(), "falta": self.falta(m),
                    "baixado": self.modelo_baixado(m), "remover": self.o_que_apaga(m),
                    "baixando": d.andando, "feitos": d.feitos, "total": d.total, "etapa": d.etapa, "erro": d.erro,
                })
            })
            .collect()
    }

    // ─── baixar ──────────────────────────────────────────────────────────────────────────────────

    /// Começa (ou continua) em segundo plano. `aceito` = a pessoa viu e aceitou o que `aceite` diz.
    pub fn baixar_modelo(self: &Arc<Self>, id: &str, aceito: bool) -> Result<(), String> {
        let m = achar_para_baixar(id).ok_or("modelo 3D desconhecido")?;
        if self.modelo_baixado(m) {
            return Ok(());
        }
        if !m.aceite.is_empty() && !aceito {
            return Err(format!("para baixar o {}, aceite antes a licença do DINOv3", m.nome));
        }
        std::fs::create_dir_all(self.pasta_do_modelo(m)).map_err(|e| format!("não deu para criar {}: {e}", self.pasta_do_modelo(m).display()))?;
        // o pacote ocupa o zip e os arquivos dele ao mesmo tempo, por um instante
        let aberto = if self.partes(m).iter().any(|(a, p)| a.nome == PACOTE.nome && !self.tem(a, p)) { DLLS.iter().map(|d| d.1).sum() } else { 0 };
        let ja: u64 = self.partes(m).iter().flat_map(|(_, p)| [parcial(p), novo(p)]).map(|p| p.metadata().map(|x| x.len()).unwrap_or(0)).sum();
        let precisa = self.falta(m).saturating_sub(ja) + aberto + GB / 2;
        if let Some(livre) = espaco_livre(&self.pasta_do_modelo(m))
            && livre < precisa
        {
            return Err(format!("falta espaço no disco: precisa de {} livres e há {}", crate::sistema::humano(precisa), crate::sistema::humano(livre)));
        }
        let sinal = Arc::new(AtomicBool::new(false));
        {
            let mut b = self.baixando.lock().unwrap();
            // os dois TRELLIS.2 dividem arquivos: um download por vez
            if b.values().any(|d| d.andando) {
                return if b.get(id).is_some_and(|d| d.andando) { Ok(()) } else { Err("um modelo 3D ou o recorte de fundo está baixando: espere ou cancele".into()) };
            }
            b.insert(m.id, Baixando { andando: true, total: self.partes(m).iter().map(|(a, _)| a.bytes).sum(), sinal: sinal.clone(), ..Default::default() });
        }
        let eu = self.clone();
        std::thread::spawn(move || {
            let r = eu.baixar_partes(m, &sinal);
            let mut b = eu.baixando.lock().unwrap();
            let d = b.entry(m.id).or_default();
            d.andando = false;
            d.etapa.clear();
            d.erro = match r {
                Ok(()) => String::new(),
                _ if sinal.load(Ordering::Relaxed) => "cancelado: baixar de novo continua daqui".into(),
                Err(e) => e,
            };
            eu.registro.publicar(json!({ "tipo": "3d", "acao": "download", "modelo": m.id, "erro": d.erro }));
        });
        Ok(())
    }

    pub fn andamento_do_download(&self, m: &'static ModeloLocal) -> crate::baixaveis::Andamento {
        let d = self.baixando.lock().unwrap().get(m.id).cloned().unwrap_or_default();
        crate::baixaveis::Andamento { andando: d.andando, feitos: d.feitos, total: d.total, etapa: d.etapa, erro: d.erro }
    }

    pub fn bytes_do_download(&self, m: &'static ModeloLocal) -> u64 {
        self.partes(m).iter().map(|(a, _)| a.bytes).sum()
    }

    pub fn cancelar_download_modelo(&self, id: &str) {
        if let Some(d) = self.baixando.lock().unwrap().get(id) {
            d.sinal.store(true, Ordering::Relaxed);
        }
    }

    fn baixar_partes(&self, m: &'static ModeloLocal, sinal: &AtomicBool) -> Result<(), String> {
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
                if !a.sha256.is_empty() && achado != a.sha256 {
                    let _ = std::fs::remove_file(&novo);
                    return Err(format!("{} não confere com o original: baixe de novo", a.nome));
                }
                if a.nome == PACOTE.nome {
                    andar(base + a.bytes, "abrindo o programa");
                    abrir_pacote(&novo, &self.pasta_programa())?;
                    std::fs::remove_file(&novo).map_err(|e| format!("disco: {e}"))?;
                } else {
                    std::fs::rename(&novo, &lugar).map_err(|e| format!("disco: {e}"))?;
                }
            }
            base += a.bytes;
            andar(base, "");
        }
        if m.trellis() {
            let (de, para) = (self.pasta_modelos().join(COMUM).join(RECORTE), self.pasta_do_modelo(m).join(RECORTE));
            let _ = std::fs::remove_file(&para);
            // o mesmo arquivo nas duas pastas sem ocupar duas vezes; fora do NTFS, uma cópia
            std::fs::hard_link(&de, &para).or_else(|_| std::fs::copy(&de, &para).map(|_| ())).map_err(|e| format!("disco: {e}"))?;
        }
        Ok(())
    }

    // ─── remover ─────────────────────────────────────────────────────────────────────────────────

    /// Algum TRELLIS.2, além de `m`, tem a pasta dele aqui?
    fn outro_trellis(&self, m: &ModeloLocal) -> bool {
        todos().iter().any(|o| o.trellis() && o.id != m.id && self.pasta_do_modelo(o).exists())
    }

    /// As pastas que saem ao remover `m`. A comum pronta é o recorte de fundo, que sai só quando se pede; pela metade, não serve a
    /// ninguém e sai com o último TRELLIS.2.
    fn pastas_de(&self, m: &'static ModeloLocal) -> Vec<PathBuf> {
        let mut v = vec![self.pasta_do_modelo(m)];
        if m.trellis() && !self.outro_trellis(m) && !self.recorte_pronto() {
            v.push(self.pasta_modelos().join(COMUM));
        }
        v.retain(|p| p.exists());
        v
    }

    fn o_que_apaga(&self, m: &'static ModeloLocal) -> Value {
        let pastas = self.pastas_de(m);
        let mut bytes: u64 = pastas.iter().map(|p| tamanho(p)).sum();
        // o recorte é um arquivo só em duas pastas: não conta na do modelo
        if m.trellis() && self.pasta_do_modelo(m).join(RECORTE).exists() {
            bytes = bytes.saturating_sub(FUNDO.bytes);
        }
        json!({ "pastas": pastas, "bytes": bytes })
    }

    /// Apaga só as pastas do próprio modelo; nunca com ele baixando ou gerando. As tarefas prontas ficam.
    pub fn remover_modelo(&self, id: &str) -> Result<(), String> {
        let m = achar_para_baixar(id).ok_or("modelo 3D desconhecido")?;
        if self.baixando.lock().unwrap().values().any(|d| d.andando) {
            return Err("há um modelo 3D ou o recorte de fundo baixando: cancele antes de remover".into());
        }
        if m.recorte() && self.outro_trellis(m) {
            return Err("o TRELLIS.2 usa o recorte de fundo e o programa dele: remova o TRELLIS.2 antes".into());
        }
        self.com_local_parado(|| {
            for p in self.pastas_de(m) {
                apagar_pasta(&p)?;
            }
            self.baixando.lock().unwrap().remove(m.id);
            Ok(())
        })
    }

    /// A instalação em Python das versões até a 0.5 (`dados\3d\triposr`), que não é mais usada.
    pub fn instalacao_antiga(&self) -> Option<Value> {
        let p = self.pasta.join("triposr");
        p.is_dir().then(|| json!({ "pasta": p, "bytes": tamanho(&p) }))
    }

    pub fn remover_instalacao_antiga(&self) -> Result<(), String> {
        apagar_pasta(&self.pasta.join("triposr"))
    }

    /// Roda `f` com a garantia de que nada está gerando neste computador (nem vai começar no meio).
    fn com_local_parado<T>(&self, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        if self.local_ocupado.swap(true, Ordering::SeqCst) {
            return Err("há um modelo 3D sendo gerado neste computador: espere terminar ou cancele".into());
        }
        let r = f();
        self.local_ocupado.store(false, Ordering::SeqCst);
        r
    }

    /// Deixa o programa pronto para rodar: os DLLs conferidos agora e o executável que veio no motor.
    pub(crate) fn preparar_programa(&self, parar: &dyn Fn() -> bool) -> Result<PathBuf, String> {
        if !tem_visual_c() {
            return Err(FALTA_VISUAL_C.into());
        }
        let pasta = self.pasta_programa();
        let sinal = AtomicBool::new(false);
        // em paralelo: são ~860 MB
        let ruins: Vec<&str> = std::thread::scope(|s| {
            let hs: Vec<_> = DLLS
                .iter()
                .map(|(n, _, h)| {
                    let (caminho, sinal) = (pasta.join(n), &sinal);
                    (n, h, s.spawn(move || hash_de(&caminho, sinal)))
                })
                .collect();
            while hs.iter().any(|(_, _, t)| !t.is_finished()) {
                if parar() {
                    sinal.store(true, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            hs.into_iter().filter_map(|(n, h, t)| (t.join().ok()?.ok().as_deref() != Some(*h)).then_some(*n)).collect()
        });
        if parar() {
            return Err("cancelada".into());
        }
        if !ruins.is_empty() {
            // sem eles, o modelo volta a aparecer como não baixado, e baixar de novo traz só o programa
            for n in &ruins {
                let _ = std::fs::remove_file(pasta.join(n));
            }
            return Err(format!("o programa do trellis.cpp foi alterado ou está incompleto ({}): baixe de novo na tela Modelos", ruins.join(", ")));
        }
        let exe = pasta.join("trellis-cli.exe");
        if std::fs::read(&exe).ok().as_deref() != Some(PROGRAMA) {
            std::fs::write(&exe, PROGRAMA).map_err(|e| format!("não deu para gravar {}: {e}", exe.display()))?;
        }
        Ok(exe)
    }
}

/// Os DLLs oficiais do trellis.cpp usam o runtime do Visual C++ (o motor, não). Quase todo jogo o instala.
pub(crate) const FALTA_VISUAL_C: &str = "falta o Visual C++ Redistributable da Microsoft: instale por https://aka.ms/vs/17/release/vc_redist.x64.exe";

#[cfg(windows)]
pub(crate) fn tem_visual_c() -> bool {
    let sistema = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join("System32");
    ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"].iter().all(|d| sistema.join(d).exists())
}

#[cfg(not(windows))]
pub(crate) fn tem_visual_c() -> bool {
    true
}

fn com_sufixo(p: &Path, s: &str) -> PathBuf {
    let mut n = p.as_os_str().to_owned();
    n.push(s);
    n.into()
}

/// O arquivo ainda não conferido.
pub(crate) fn novo(p: &Path) -> PathBuf {
    com_sufixo(p, ".novo")
}

/// O nome que `baixar_arquivo` dá ao que ainda está chegando.
pub(crate) fn parcial(p: &Path) -> PathBuf {
    com_sufixo(&novo(p), ".parcial")
}

/// Tira do zip só os DLLs conhecidos, cada um conferido.
fn abrir_pacote(zip: &Path, pasta: &Path) -> Result<(), String> {
    let ruim = |e: &dyn std::fmt::Display| format!("o pacote do trellis.cpp não abre: {e}");
    std::fs::create_dir_all(pasta).map_err(|e| ruim(&e))?;
    let mut z = zip::ZipArchive::new(std::fs::File::open(zip).map_err(|e| ruim(&e))?).map_err(|e| ruim(&e))?;
    for (nome, bytes, sha) in DLLS {
        let tmp = novo(&pasta.join(nome));
        let f = z.by_name(nome).map_err(|e| ruim(&e))?;
        let mut saida = std::fs::File::create(&tmp).map_err(|e| ruim(&e))?;
        std::io::copy(&mut f.take(bytes + 1), &mut saida).map_err(|e| ruim(&e))?;
        drop(saida);
        if hash_de(&tmp, &AtomicBool::new(false))? != *sha {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("{nome} não confere com o original"));
        }
        std::fs::rename(&tmp, pasta.join(nome)).map_err(|e| ruim(&e))?;
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn espaco_livre(p: &Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut livre = 0;
    // SAFETY: caminho terminado em zero e saída local.
    unsafe { GetDiskFreeSpaceExW(&windows::core::HSTRING::from(p), Some(&mut livre), None, None) }.ok().map(|()| livre)
}

#[cfg(not(windows))]
pub(crate) fn espaco_livre(_: &Path) -> Option<u64> {
    None
}
