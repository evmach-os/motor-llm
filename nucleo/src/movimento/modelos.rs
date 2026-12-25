//! O catálogo do vídeo para animação, o download e a memória. Tudo vem de uma revisão fixa, com o SHA-256 conferido.
//!
//! O padrão é o BlazePose, livre do código aos pesos (Apache-2.0), que roda dentro do motor, no processador. O GEM-X é opcional:
//! os modelos e o `movimento.exe` (ferramentas/movimento) têm partes sob licenças com restrições da NVIDIA e da Meta, então nada
//! dele vai com o motor. O programa vem num pacote à parte, junto dos pesos e só depois do aceite.
//!
//! As duas entradas do GEM-X dividem três arquivos. A completa traz também o SAM 3D Body, que lê o corpo inteiro em cada
//! quadro: sem ele o GEM-X trabalha só com os pontos, e a profundidade, a trajetória e o contato dos pés saem piores.

use super::*;
use crate::nivel::{Cabe, Conta, Uso};
use crate::tresd::modelos::Licenca;
use crate::voz::pacote::{self, Arquivo};

const MB: u64 = 1 << 20;

pub const BLAZEPOSE: Arquivo = Arquivo {
    nome: "pose_landmarker_heavy.task",
    url: "https://huggingface.co/litert-community/MediaPipe-PoseLandmarker-Heavy/resolve/8a9deee6a176119dbaf22006b4a1db71fd889d82/pose_landmarker_heavy.task",
    bytes: 30_664_242,
    sha256: "64437af838a65d18e5ba7a0d39b465540069bc8aae8308de3e318aad31fcbc7b",
};
pub const GEMX: Arquivo = Arquivo {
    nome: "gem-x-contact-f32.gguf",
    url: "https://huggingface.co/LocalAI-io/GEM-X-GGUF/resolve/b36180fd4c0d7c6a7fb2269348f632d3ed279868/gem-x-contact-f32.gguf",
    bytes: 177_334_400,
    sha256: "175857b8453b65d028f3703d813c3186b31b66ea65fbdb94e64308c39e083f78",
};
pub const VITPOSE: Arquivo = Arquivo {
    nome: "vitpose-f32.gguf",
    url: "https://huggingface.co/LocalAI-io/GEM-X-GGUF/resolve/b36180fd4c0d7c6a7fb2269348f632d3ed279868/vitpose-f32.gguf",
    bytes: 3_387_861_248,
    sha256: "272c75d4c3a6a740f1eb3f3222832de206150fa035c134af17e66ca9f8386d11",
};
pub const YOLOX: Arquivo = Arquivo {
    nome: "yolox-f32.gguf",
    url: "https://huggingface.co/LocalAI-io/GEM-X-GGUF/resolve/b36180fd4c0d7c6a7fb2269348f632d3ed279868/yolox-f32.gguf",
    bytes: 396_106_720,
    sha256: "2be3d28e0dd8a171f4ad980b3dfbddaa1ecb88e478c612bc11379913908e7b78",
};
pub const CORPO_IMAGEM: Arquivo = Arquivo {
    nome: "body-dinov3-f32.gguf",
    url: "https://huggingface.co/LocalAI-io/sam-3d-body-dinov3-GGUF/resolve/1f6abedb270651a10340a968f999019e5f6acc2b/body-dinov3-f32.gguf",
    bytes: 3_363_058_592,
    sha256: "9228c12b5b34cdb3627fce731a3e3d5890c54dc78ca7eb357d66056893f5bf1f",
};
pub const CORPO_POSE: Arquivo = Arquivo {
    nome: "body-pose-branch-f32.gguf",
    url: "https://huggingface.co/LocalAI-io/sam-3d-body-dinov3-GGUF/resolve/1f6abedb270651a10340a968f999019e5f6acc2b/body-pose-branch-f32.gguf",
    bytes: 231_353_792,
    sha256: "eebd51ac66bab764b52c7c51a47671bfa6152980a5bc7da6ea7fe20f6ae61431",
};
pub const CORPO_MHR: Arquivo = Arquivo {
    nome: "mhr-lod1-f32.gguf",
    url: "https://huggingface.co/LocalAI-io/sam-3d-body-dinov3-GGUF/resolve/1f6abedb270651a10340a968f999019e5f6acc2b/mhr-lod1-f32.gguf",
    bytes: 693_111_264,
    sha256: "d52ab772628fb6d851550381b428185a32da6398793f0ff70299bad1999ba8f8",
};

pub struct ModeloMovimento {
    pub id: &'static str,
    pub nome: &'static str,
    pub descricao: &'static str,
    /// o que ele não faz, ou faz pior que os outros: a tela mostra
    pub limites: &'static str,
    pub tipo: Tipo,
    pub arquivos: &'static [&'static Arquivo],
    pub licencas: &'static [Licenca],
    pub resumo_licenca: &'static str,
    /// o que a pessoa lê e aceita antes de baixar
    pub aceite: &'static str,
    /// O pico, ESTIMADO pelo tamanho do maior arquivo (um modelo por vez na placa): ainda não foi medido aqui.
    pub uso: Uso,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    /// só código e pesos livres; roda aqui dentro, no processador
    Livre,
    /// GEM-X só com os pontos do corpo
    Leve,
    /// GEM-X com o SAM 3D Body: trajetória melhor e pés presos no chão
    Completo,
}

impl ModeloMovimento {
    pub fn livre(&self) -> bool {
        self.tipo == Tipo::Livre
    }
}

const fn estimado(vram_mb: u64, ram_mb: u64) -> Uso {
    Uso { vram: vram_mb * MB, ram: ram_mb * MB, medido: false }
}

const L_NVIDIA: Licenca = Licenca {
    de: "GEM-X e SOMA (NVIDIA)",
    nome: "NVIDIA Open Model License",
    url: "https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-open-model-license/",
};
const L_DINO: Licenca = Licenca {
    de: "DINOv3, dentro do leitor de pontos e do SAM 3D Body (Meta)",
    nome: "DINOv3 License",
    url: "https://ai.meta.com/resources/models-and-libraries/dinov3-license",
};
const L_SAM: Licenca = Licenca {
    de: "SAM 3D Body (Meta)",
    nome: "SAM License",
    url: "https://github.com/facebookresearch/sam-3d-body/blob/main/LICENSE",
};
const L_MHR: Licenca = Licenca { de: "MHR, as medidas do corpo (Meta)", nome: "Apache-2.0", url: "https://github.com/facebookresearch/MHR" };
const L_YOLOX: Licenca = Licenca { de: "YOLOX, que acha a pessoa (Megvii)", nome: "Apache-2.0", url: "https://github.com/Megvii-BaseDetection/YOLOX" };
const L_PROGRAMA: Licenca =
    Licenca { de: "gem-x.cpp e sam3d.cpp, que rodam os modelos (LocalAI)", nome: "Apache-2.0", url: "https://github.com/localai-org/gem-x.cpp" };

const L_BLAZEPOSE: Licenca = Licenca {
    de: "MediaPipe Pose Landmarker, BlazePose GHUM 3D (Google)",
    nome: "Apache-2.0",
    url: "https://huggingface.co/litert-community/MediaPipe-PoseLandmarker-Heavy",
};

/// Na ordem da tela; o primeiro é o recomendado, e o que se usa sem escolher.
pub const MODELOS: &[ModeloMovimento] = &[
    ModeloMovimento {
        id: "blazepose",
        nome: "BlazePose (MediaPipe)",
        descricao: "Segue uma pessoa por 33 pontos do corpo e monta o esqueleto animado. É livre, leve e roda no processador, sem placa de vídeo.",
        limites: "Menos preciso que o GEM-X: não acompanha os dedos; a profundidade e o caminho da pessoa são estimados e erram mais, sobretudo quando ela anda para perto ou para longe da câmera; perde qualidade com o corpo cortado, escondido, de costas, deitado ou a mais de 4 metros. Os pés são presos ao chão por uma regra simples, que falha em escadas e em passos arrastados.",
        tipo: Tipo::Livre,
        arquivos: &[&BLAZEPOSE],
        licencas: &[L_BLAZEPOSE],
        resumo_licenca: "livre, inclusive para uso comercial",
        aceite: "",
        uso: estimado(0, 600),
    },
    ModeloMovimento {
        id: "gem-x",
        nome: "GEM-X completo",
        descricao: "Segue uma pessoa e devolve o corpo inteiro animado, com os dedos, o caminho que ela faz e os pés firmes no chão. Lê o corpo em cada quadro com o SAM 3D Body.",
        limites: "",
        tipo: Tipo::Completo,
        arquivos: &[&GEMX, &VITPOSE, &YOLOX, &CORPO_IMAGEM, &CORPO_POSE, &CORPO_MHR],
        licencas: &[L_NVIDIA, L_SAM, L_DINO, L_MHR, L_YOLOX, L_PROGRAMA],
        resumo_licenca: "uso comercial permitido, com restrições da SAM License e da DINOv3 License",
        aceite: "Licensed by NVIDIA Corporation under the NVIDIA Open Model License. O SAM 3D Body segue a SAM License e o DINOv3 a DINOv3 License, da Meta: as duas permitem uso comercial e proíbem usos militares, bélicos, nucleares e de espionagem, uso por quem está sob sanções e engenharia reversa; quem redistribuir os pesos precisa entregar junto uma cópia das licenças. Use só vídeos que você pode usar, com a autorização de quem aparece.",
        uso: estimado(4900, 4500),
    },
    ModeloMovimento {
        id: "gem-x-leve",
        nome: "GEM-X leve",
        descricao: "O mesmo GEM-X, só com os pontos do corpo: metade do download e mais rápido.",
        limites: "A profundidade e o caminho são menos precisos que no completo, e ele não corrige pés que escorregam.",
        tipo: Tipo::Leve,
        arquivos: &[&GEMX, &VITPOSE, &YOLOX],
        licencas: &[L_NVIDIA, L_DINO, L_MHR, L_YOLOX, L_PROGRAMA],
        resumo_licenca: "uso comercial permitido, com restrições da DINOv3 License",
        aceite: "Licensed by NVIDIA Corporation under the NVIDIA Open Model License. O DINOv3 segue a DINOv3 License, da Meta: permite uso comercial e proíbe usos militares, bélicos, nucleares e de espionagem, uso por quem está sob sanções e engenharia reversa; quem redistribuir os pesos precisa entregar junto uma cópia da licença. Use só vídeos que você pode usar, com a autorização de quem aparece.",
        uso: estimado(4700, 2500),
    },
];

pub fn achar(id: &str) -> Option<&'static ModeloMovimento> {
    MODELOS.iter().find(|m| m.id == id)
}

/// Um padrão gravado na configuração existe?
pub fn conferir_nome(nome: &str) -> Result<(), String> {
    if crate::nivel::por_nivel(nome) {
        return crate::nivel::ler(nome).map(|_| ());
    }
    if achar(nome).is_some() {
        return Ok(());
    }
    Err(format!("modelo de movimento desconhecido: \"{nome}\" (use {})", MODELOS.iter().map(|m| m.id).collect::<Vec<_>>().join(", ")))
}

/// O programa do GEM-X, compilado por `ferramentas/compilar-movimento.ps1` de um commit fixo do gem-x.cpp. O script mostra os
/// números novos: é preciso trocá-los aqui, em `PROGRAMA` e em `ENDERECO` quando o pacote mudar.
///
/// Sem endereço enquanto não houver uma versão publicada do motor-llm com ele: aí só vale o arquivo ao lado do motor.
const ENDERECO: &str = "";
const PACOTE: Arquivo = Arquivo {
    nome: "movimento.zip",
    url: ENDERECO,
    bytes: 18_285_969,
    sha256: "9e9546a6601e994ee318a76e8002920dbd356638c82ced8e3356d86e0ef11372",
};
/// O que há dentro dele: nome, tamanho e SHA-256. As licenças ficam ao lado do programa.
const PROGRAMA: [(&str, u64, &str); 2] = [
    ("LICENCAS.txt", 131_740, "348511d6f63e74c3ea45dce2c6dfd0a4870c81fdf03043c1c68500018948ad5f"),
    ("movimento.exe", 57_879_552, "516cc35447d32d6d22e1d08f56bd131046bd50b9a6ec0e59a59d77a40e7a75a4"),
];
pub const SEM_PACOTE: &str = "Falta o movimento.zip, que vem com o motor. Ponha o arquivo .zip desta versão, sem extrair, na mesma pasta do EvMachMotorLLM.exe.";

#[derive(Default, Clone)]
pub(super) struct Baixando {
    pub feitos: u64,
    pub total: u64,
    pub etapa: String,
    pub erro: String,
    pub andando: bool,
    sinal: Arc<AtomicBool>,
}

impl Movimento {
    pub(super) fn pasta_modelos(&self) -> PathBuf {
        self.pasta.join("modelos")
    }

    pub(super) fn pesos(&self, a: &Arquivo) -> PathBuf {
        self.pasta_modelos().join(a.nome)
    }

    fn pasta_do_programa(&self) -> PathBuf {
        self.pasta.join("programa")
    }

    fn programa_instalado(&self) -> bool {
        PROGRAMA.iter().all(|(nome, bytes, _)| pacote::do_tamanho(&self.pasta_do_programa().join(nome), *bytes))
    }

    /// O pacote que a pessoa pôs ao lado do motor.
    fn pacote_ao_lado() -> Option<PathBuf> {
        std::env::current_exe().ok()?.parent().map(|p| p.join(PACOTE.nome)).filter(|p| pacote::do_tamanho(p, PACOTE.bytes))
    }

    /// Dá para instalar o que este modelo precisa? O livre não precisa de programa.
    pub fn tem_programa(&self, m: &ModeloMovimento) -> bool {
        m.livre() || self.programa_instalado() || (cfg!(windows) && (!PACOTE.url.is_empty() || Self::pacote_ao_lado().is_some()))
    }

    /// O programa do GEM-X, conferido a cada uso: um arquivo trocado no disco não roda.
    pub(super) fn programa(&self) -> Result<PathBuf, String> {
        let exe = self.pasta_do_programa().join(PROGRAMA[1].0);
        if pacote::hash_de(&exe, &AtomicBool::new(false)).ok().as_deref() != Some(PROGRAMA[1].2) {
            return Err("o programa do GEM-X não está instalado ou foi alterado: remova o modelo em Modelos e baixe de novo".into());
        }
        Ok(exe)
    }

    /// Só é chamado pelo download, que já exigiu o aceite.
    fn instalar_programa(&self, sinal: &AtomicBool, andar: &mut dyn FnMut(u64, &str)) -> Result<(), String> {
        use std::io::Read;
        let ruim = |e: &dyn std::fmt::Display| format!("o programa do GEM-X não abre: {e}");
        let baixado = self.pasta_modelos().join(format!("{}.novo", PACOTE.nome));
        let zip = match Self::pacote_ao_lado() {
            Some(p) => {
                andar(0, "conferindo");
                if pacote::hash_de(&p, sinal)? != PACOTE.sha256 {
                    return Err(format!("{} não é o pacote esperado por esta versão do motor", p.display()));
                }
                p
            }
            None if PACOTE.url.is_empty() => return Err(SEM_PACOTE.into()),
            None => {
                pacote::baixar_conferido(&PACOTE, &baixado, sinal, andar)?;
                baixado.clone()
            }
        };
        let mut z = zip::ZipArchive::new(std::fs::File::open(&zip).map_err(|e| ruim(&e))?).map_err(|e| ruim(&e))?;
        let pasta = self.pasta_do_programa();
        std::fs::create_dir_all(&pasta).map_err(|e| ruim(&e))?;
        for (nome, bytes, sha256) in PROGRAMA {
            let (destino, novo) = (pasta.join(nome), pasta.join(format!("{nome}.novo")));
            let mut f = std::fs::File::create(&novo).map_err(|e| ruim(&e))?;
            std::io::copy(&mut z.by_name(nome).map_err(|e| ruim(&e))?.take(bytes + 1), &mut f).map_err(|e| ruim(&e))?;
            drop(f);
            if pacote::hash_de(&novo, sinal)? != sha256 {
                let _ = std::fs::remove_file(&novo);
                return Err(ruim(&format!("{nome} não confere")));
            }
            std::fs::rename(&novo, &destino).map_err(|e| format!("não deu para gravar {}: {e}", destino.display()))?;
        }
        drop(z);
        let _ = std::fs::remove_file(&baixado);
        Ok(())
    }

    fn faltam(&self, m: &'static ModeloMovimento) -> Vec<&'static Arquivo> {
        m.arquivos.iter().copied().filter(|a| !pacote::do_tamanho(&self.pesos(a), a.bytes)).collect()
    }

    pub fn modelo_baixado(&self, m: &'static ModeloMovimento) -> bool {
        self.faltam(m).is_empty() && (m.livre() || self.programa_instalado())
    }

    pub fn bytes(m: &ModeloMovimento) -> u64 {
        m.arquivos.iter().map(|a| a.bytes).sum::<u64>() + if m.livre() { 0 } else { PACOTE.bytes }
    }

    pub(super) fn baixando(&self, m: &ModeloMovimento) -> Baixando {
        self.baixando.lock().unwrap().get(m.id).cloned().unwrap_or_default()
    }

    pub fn modelos(&self) -> Vec<Value> {
        let placas = crate::sistema::placas();
        MODELOS
            .iter()
            .map(|m| {
                let h = crate::sistema::humano;
                let motivo = if placas.is_empty() && !m.livre() {
                    "precisa de uma placa de vídeo NVIDIA".to_string()
                } else if Self::cabe(m) == Cabe::Nao {
                    format!("o uso estimado é de {} de VRAM e {} de RAM: não cabe nesta máquina", h(m.uso.vram), h(m.uso.ram))
                } else {
                    String::new()
                };
                json!({
                    "id": m.id, "nome": m.nome, "descricao": m.descricao, "limites": m.limites, "prende_pes": m.tipo != Tipo::Leve, "segundos_max": SEGUNDOS_MAX,
                    "nivel": m.uso.nivel().map(crate::nivel::Nivel::nome), "vram": m.uso.vram, "ram": m.uso.ram, "medido": m.uso.medido,
                    "resumo_licenca": m.resumo_licenca, "cabe": motivo.is_empty(), "motivo": motivo,
                    "bytes": Self::bytes(m), "baixado": self.modelo_baixado(m), "baixando": self.baixando(m).andando,
                })
            })
            .collect()
    }

    // ─── baixar ──────────────────────────────────────────────────────────────────────────────────

    /// Começa, ou continua de onde parou, em segundo plano. O aceite já foi conferido por quem chama (`baixaveis`).
    pub fn baixar_modelo(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let m = achar(id).ok_or("modelo de movimento desconhecido")?;
        if self.modelo_baixado(m) {
            return Ok(());
        }
        if !self.tem_programa(m) {
            return Err(SEM_PACOTE.into());
        }
        let faltam = self.faltam(m);
        let pasta = self.pasta_modelos();
        std::fs::create_dir_all(&pasta).map_err(|e| format!("não deu para criar {}: {e}", pasta.display()))?;
        let programa = if m.livre() || self.programa_instalado() { 0 } else { PACOTE.bytes };
        let total = faltam.iter().map(|a| a.bytes).sum::<u64>() + programa;
        let ja: u64 = faltam.iter().map(|a| pacote::ja_veio(&pasta.join(format!("{}.novo", a.nome)))).sum();
        let precisa = total.saturating_sub(ja) + 512 * MB;
        if let Some(livre) = pacote::espaco_livre(&pasta)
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
            // as duas entradas do GEM-X dividem arquivos: uma por vez
            if b.values().any(|d| d.andando) {
                return Err("outro modelo de movimento está baixando: espere terminar".into());
            }
            b.insert(m.id, Baixando { andando: true, total, sinal: sinal.clone(), ..Default::default() });
        }
        let eu = self.clone();
        std::thread::spawn(move || {
            let r = eu.baixar_partes(m, &faltam, &sinal);
            let mut b = eu.baixando.lock().unwrap();
            let d = b.entry(m.id).or_default();
            d.andando = false;
            d.etapa.clear();
            d.erro = match r {
                Ok(()) => String::new(),
                _ if sinal.load(Ordering::Relaxed) => "cancelado: baixar de novo continua daqui".into(),
                Err(e) => e,
            };
            eu.registro.publicar(json!({ "tipo": "movimento", "acao": "download", "modelo": m.id, "erro": d.erro }));
        });
        Ok(())
    }

    fn baixar_partes(&self, m: &'static ModeloMovimento, faltam: &[&'static Arquivo], sinal: &AtomicBool) -> Result<(), String> {
        let mut base = 0;
        let andar = |feitos: u64, etapa: &str| {
            if let Some(d) = self.baixando.lock().unwrap().get_mut(m.id) {
                (d.feitos, d.etapa) = (feitos, etapa.into());
            }
        };
        // o programa vem antes: sem ele não adianta baixar gigabytes
        if !m.livre() && !self.programa_instalado() {
            self.instalar_programa(sinal, &mut |f, etapa| andar(f, etapa))?;
            base += PACOTE.bytes;
        }
        for a in faltam {
            let novo = self.pasta_modelos().join(format!("{}.novo", a.nome));
            pacote::baixar_conferido(a, &novo, sinal, &mut |f, etapa| andar(base + f, etapa))?;
            std::fs::rename(&novo, self.pesos(a)).map_err(|e| format!("disco: {e}"))?;
            base += a.bytes;
        }
        if self.modelo_baixado(m) { Ok(()) } else { Err("o download veio incompleto: baixe de novo".into()) }
    }

    pub fn andamento_do_download(&self, m: &ModeloMovimento) -> crate::baixaveis::Andamento {
        let d = self.baixando(m);
        crate::baixaveis::Andamento { andando: d.andando, feitos: d.feitos, total: d.total, etapa: d.etapa, erro: d.erro }
    }

    pub fn cancelar_download(&self, id: &str) {
        if let Some(d) = self.baixando.lock().unwrap().get(id) {
            d.sinal.store(true, Ordering::Relaxed);
        }
    }

    /// Remover o GEM-X completo tira só o que é dele: o leve continua. Remover o leve tira os arquivos comuns e o programa, e o
    /// completo volta a precisar deles. As animações feitas ficam.
    pub fn remover_modelo(&self, id: &str) -> Result<(), String> {
        let m = achar(id).ok_or("modelo de movimento desconhecido")?;
        // a trava fica até o fim: nenhum download começa no meio
        let mut b = self.baixando.lock().unwrap();
        if b.values().any(|d| d.andando) {
            return Err("há um modelo de movimento baixando: cancele antes de remover".into());
        }
        if self.ocupado.swap(true, Ordering::SeqCst) {
            return Err("há um movimento sendo extraído: espere terminar ou cancele".into());
        }
        let comuns = MODELOS.iter().find(|m| m.tipo == Tipo::Leve).map_or(&[][..], |m| m.arquivos);
        let so_dele = |a: &&&Arquivo| m.tipo != Tipo::Completo || !comuns.iter().any(|c| c.nome == a.nome);
        let r = m.arquivos.iter().filter(so_dele).try_for_each(|a| {
            let novo = self.pasta_modelos().join(format!("{}.novo", a.nome));
            [pacote::parcial(&novo), novo, self.pesos(a)].iter().try_for_each(|p| pacote::sumir(std::fs::remove_file(p), p))
        });
        let programa = self.pasta_do_programa();
        let r = r.and_then(|()| if m.tipo == Tipo::Leve && programa.exists() { pacote::sumir(std::fs::remove_dir_all(&programa), &programa) } else { Ok(()) });
        self.ocupado.store(false, Ordering::SeqCst);
        b.remove(m.id);
        r
    }

    // ─── a memória ───────────────────────────────────────────────────────────────────────────────

    pub fn cabe(m: &ModeloMovimento) -> Cabe {
        let vram = crate::sistema::placas().iter().map(|p| p.vram_total).max().unwrap_or(0);
        match () {
            _ if vram < m.uso.vram || crate::sistema::memoria().total < m.uso.ram => Cabe::Nao,
            _ if Self::escolher_lugar(m).is_ok() => Cabe::Agora,
            _ => Cabe::SeLiberar,
        }
    }

    /// O nome da placa com mais memória livre, ou `None` para o que roda no processador. Como nos sons, só a margem é descontada: o modelo sai em minutos.
    pub(super) fn escolher_lugar(m: &ModeloMovimento) -> Result<Option<String>, Falha> {
        let h = crate::sistema::humano;
        let falta = |o_que: &str, precisa: u64, livre: u64| {
            Falha::nova(
                ex::CodigoErro::ModeloIndisponivel,
                format!("falta {o_que}: o {} precisa de {} e dá para usar {} agora. Feche programas ou tire o modelo de conversa da memória (tela Modelos) e tente de novo", m.nome, h(precisa), h(livre)),
            )
            .com_motivo("sem_memoria")
        };
        if m.livre() {
            let c = Conta::agora("cpu", &Uso::default(), &Uso::default());
            let ram = c.ram.livre.saturating_sub(c.ram.margem);
            return if ram < m.uso.ram { Err(falta("memória RAM", m.uso.ram, ram)) } else { Ok(None) };
        }
        let (placa, vram, ram) = crate::nivel::placas()
            .into_iter()
            .map(|p| {
                let c = Conta::agora(&format!("gpu:{}", p.indice), &Uso::default(), &Uso::default());
                (p, c.vram.livre.saturating_sub(c.vram.margem), c.ram.livre.saturating_sub(c.ram.margem))
            })
            .max_by_key(|x| x.1)
            .ok_or_else(|| Falha::nova(ex::CodigoErro::ModeloIndisponivel, "o GEM-X precisa de uma placa de vídeo NVIDIA: sem ela, use o BlazePose").com_motivo("sem_placa"))?;
        if vram < m.uso.vram {
            return Err(falta("memória na placa de vídeo", m.uso.vram, vram));
        }
        if ram < m.uso.ram {
            return Err(falta("memória RAM", m.uso.ram, ram));
        }
        Ok(Some(placa.nome))
    }

    pub(super) fn candidatos(&self) -> Vec<crate::nivel::Candidato> {
        MODELOS
            .iter()
            .zip((0..MODELOS.len() as u32).rev())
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
