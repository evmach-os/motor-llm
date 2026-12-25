//! Os modelos de imagem deste computador: o que são, o que aceitam, as licenças, baixar, conferir e remover.
//!
//! ```text
//! dados\imagens\modelos\<arquivo>   os pesos; o mesmo arquivo serve a mais de um modelo e só sai com o último
//! dados\imagens\programa\           o stable-diffusion.cpp; sai com o último modelo
//! dados\aceites.json                as licenças que a pessoa já aceitou, de todas as funções (`baixaveis.rs`)
//! ```

use super::arquivos::*;
use super::*;
use crate::cadastro;
use crate::nivel::{Cabe, Conta, Uso};
use crate::tresd::modelos::{FALTA_VISUAL_C, Licenca, do_tamanho, espaco_livre, hash_de, novo, parcial, tem_visual_c};

const GB: u64 = 1 << 30;
const MB: u64 = 1 << 20;

/// O lugar de um arquivo na linha de comando do `sd-cli`.
#[derive(Clone, Copy)]
pub struct Peca {
    pub opcao: &'static str,
    pub arquivo: &'static Arquivo,
    /// só vai quando há imagem de referência (a parte que enxerga)
    pub so_referencia: bool,
}

const fn peca(opcao: &'static str, arquivo: &'static Arquivo) -> Peca {
    Peca { opcao, arquivo, so_referencia: false }
}
const fn visao(arquivo: &'static Arquivo) -> Peca {
    Peca { opcao: "--llm_vision", arquivo, so_referencia: true }
}

#[derive(Clone, Copy)]
pub struct ModeloImagem {
    pub id: &'static str,
    pub nome: &'static str,
    pub descricao: &'static str,
    pecas: &'static [Peca],
    /// argumentos que valem sempre
    pub extras: &'static [&'static str],
    /// gera só de texto
    pub texto: bool,
    /// parte de uma imagem, com força (img2img)
    pub forca: bool,
    /// a força de partida: a partir de quando este modelo muda de fato a imagem (0 = não usa)
    pub forca_padrao: f32,
    /// quantas imagens de referência aceita junto do texto (0 = nenhuma)
    pub referencias: usize,
    /// usa o prompt negativo. Os modelos destilados rodam com guia 1, em que ele não tem efeito
    pub negativo: bool,
    pub passos: u32,
    /// o número de passos é do modelo: não muda
    pub passos_fixos: bool,
    pub guia: f32,
    /// largura e altura são múltiplos disto
    pub multiplo: u32,
    pub largura: u32,
    pub altura: u32,
    pub positivo_sugerido: &'static str,
    pub negativo_sugerido: &'static str,
    pub dica: &'static str,
    pub licencas: &'static [Licenca],
    /// a licença em uma linha, para a tela
    pub resumo_licenca: &'static str,
    /// O que a pessoa precisa aceitar antes de baixar (vazio = licença livre).
    pub aceite: &'static str,
    /// O maior uso com a placa livre (1024×1024; medido em 22/12/2026, contando lote e edição)
    pub uso: Uso,
    /// com menos placa livre que isto, nem dividindo o modelo em partes
    pub vram_minima: u64,
}

const fn uso(vram_mb: u64, ram_mb: u64, medido: bool) -> Uso {
    Uso { vram: vram_mb * MB, ram: ram_mb * MB, medido }
}

const APACHE_QWEN3_4B: Licenca = Licenca { de: "Qwen3 4B (Alibaba), que lê o texto", nome: "Apache 2.0", url: "https://huggingface.co/Qwen/Qwen3-4B-GGUF" };
const APACHE_QWEN25_VL: Licenca = Licenca { de: "Qwen2.5-VL 7B (Alibaba), que lê o texto", nome: "Apache 2.0", url: "https://huggingface.co/Qwen/Qwen2.5-VL-7B-Instruct" };
const APACHE_QWEN3_VL: Licenca = Licenca { de: "Qwen3-VL 8B (Alibaba), que lê o texto", nome: "Apache 2.0", url: "https://huggingface.co/Qwen/Qwen3-VL-8B-Instruct-GGUF" };

const ACEITE_QWEN_21: &str = "O Qwen-Image 2.1 não é livre. A licença dele (Qwen Research License) só permite uso NÃO COMERCIAL e define isso como pesquisa ou avaliação. Ou seja: serve para experimentar e estudar, não para produto, jogo à venda, cliente ou serviço. Para uso comercial é preciso pedir outra licença à Alibaba. Se você quer liberdade de uso, prefira o Qwen-Image 2512 ou o Z-Image-Turbo, que são Apache 2.0.";
const ACEITE_PONY: &str = "O Pony Diffusion V6 XL usa a Fair AI Public License 1.0-SD com mudanças do autor. Você pode usar no seu computador; quem distribuir uma versão modificada precisa publicá-la com a mesma licença; e é proibido rodar o modelo em site ou programa que cobre de algum jeito por isso (geração paga, fila mais rápida paga etc.). Ele foi treinado também com imagens adultas: o motor já sugere rating_safe no prompt.";
const ACEITE_MINIMAX: &str = "A licença do MiniMax-H3-Image não vale na União Europeia, no Reino Unido, na Coreia do Sul e nos Estados Unidos: lá não se pode usar o modelo nem as imagens feitas com ele. No Brasil pode. Uso comercial é permitido até US$ 1 milhão de receita por ano, mostrando o nome MiniMax-H3-Image no produto; acima disso, ou para oferecer como serviço, é preciso autorização. As imagens não podem servir para treinar outras IAs. O leitor de texto (P-H3-Image, da Pruna AI) segue a licença do MiniMax-H3, com as mesmas regiões de fora.";
pub(crate) const ACEITE_LTX: &str = "O LTX-2.3 usa a LTX-2 Community License: uso livre, inclusive comercial, para pessoas e empresas com receita abaixo de US$ 10 milhões por ano; acima disso, é preciso comprar licença. Há uma lista de usos proibidos. O leitor de texto é o Gemma 3, da Google, com os termos próprios dele (Gemma Terms of Use), que também proíbem alguns usos.";

/// Na ordem da tela.
pub const MODELOS: &[ModeloImagem] = &[
    ModeloImagem {
        id: "z-image-turbo",
        nome: "Z-Image-Turbo",
        descricao: "O melhor para começar: rápido (9 passos), realista e de uso livre. Entende português. Uso geral, sem bloqueio de conteúdo adulto.",
        pecas: &[peca("--diffusion-model", &Z_IMAGE), peca("--llm", &QWEN3_4B), peca("--vae", &VAE_FLUX)],
        extras: &[],
        texto: true,
        forca: true,
        forca_padrao: 0.85,
        referencias: 0,
        negativo: false,
        passos: 9,
        passos_fixos: false,
        guia: 1.0,
        multiplo: 16,
        largura: 1024,
        altura: 1024,
        positivo_sugerido: "",
        negativo_sugerido: "",
        dica: "Descreva a cena em frases: o que aparece, onde, a luz e o estilo.",
        licencas: &[Licenca { de: "Z-Image-Turbo (Alibaba Tongyi)", nome: "Apache 2.0", url: "https://huggingface.co/Tongyi-MAI/Z-Image-Turbo" }, APACHE_QWEN3_4B],
        resumo_licenca: "livre, inclusive para uso comercial",
        aceite: "",
        uso: uso(6500, 7800, true),
        vram_minima: 3 * GB,
    },
    ModeloImagem {
        id: "pony-v6-xl",
        nome: "Pony Diffusion V6 XL",
        descricao: "Desenho, anime e personagens, com prompt negativo. Funciona por etiquetas em inglês separadas por vírgula.",
        pecas: &[peca("-m", &PONY_V6), peca("--vae", &VAE_SDXL)],
        extras: &["--clip-skip", "2", "--sampling-method", "euler_a"],
        texto: true,
        forca: true,
        forca_padrao: 0.6,
        referencias: 0,
        negativo: true,
        passos: 25,
        passos_fixos: false,
        guia: 7.0,
        multiplo: 64,
        largura: 1024,
        altura: 1024,
        positivo_sugerido: "score_9, score_8_up, score_7_up, score_6_up, score_5_up, score_4_up, rating_safe, ",
        negativo_sugerido: "rating_explicit, rating_questionable, nsfw, nude, blurry, lowres, watermark, signature",
        dica: "Deixe as etiquetas score_… e rating_safe no começo e escreva depois o que você quer, em inglês. source_anime, source_cartoon ou source_furry mudam o estilo.",
        licencas: &[Licenca { de: "Pony Diffusion V6 XL (PurpleSmartAI)", nome: "Fair AI Public License 1.0-SD, modificada", url: "https://civitai.com/models/257749" }],
        resumo_licenca: "uso no seu computador; proibido em site ou programa que cobre pela geração",
        aceite: ACEITE_PONY,
        uso: uso(6000, 6700, true),
        vram_minima: 3 * GB,
    },
    ModeloImagem {
        id: "qwen-image-2512",
        nome: "Qwen-Image 2512",
        descricao: "O Qwen de uso livre: segue bem pedidos longos e escreve texto dentro da imagem. Pesado e lento.",
        pecas: &[peca("--diffusion-model", &QWEN_2512), peca("--llm", &QWEN25_VL_7B), peca("--vae", &VAE_QWEN)],
        extras: &["--sampling-method", "euler", "--flow-shift", "3"],
        texto: true,
        forca: true,
        forca_padrao: 0.8,
        referencias: 0,
        negativo: true,
        passos: 20,
        passos_fixos: false,
        guia: 2.5,
        multiplo: 16,
        largura: 1024,
        altura: 1024,
        positivo_sugerido: "",
        negativo_sugerido: "",
        dica: "Descreva em frases. Para texto na imagem, ponha as palavras entre aspas.",
        licencas: &[Licenca { de: "Qwen-Image-2512 (Alibaba)", nome: "Apache 2.0", url: "https://huggingface.co/Qwen/Qwen-Image-2512" }, APACHE_QWEN25_VL],
        resumo_licenca: "livre, inclusive para uso comercial",
        aceite: "",
        uso: uso(10900, 15200, true),
        vram_minima: 4 * GB,
    },
    ModeloImagem {
        id: "qwen-image-edit-2511",
        nome: "Qwen-Image Edit 2511",
        descricao: "O Qwen livre para editar: muda uma imagem sua, ou junta até três, pelo que você escreve. Pesado e lento.",
        pecas: &[peca("--diffusion-model", &QWEN_EDIT_2511), peca("--llm", &QWEN25_VL_7B), visao(&VISAO_QWEN25_VL_7B), peca("--vae", &VAE_QWEN)],
        extras: &["--sampling-method", "euler", "--flow-shift", "3", "--model-args", "qwen_image_zero_cond_t=true"],
        texto: false,
        forca: false,
        forca_padrao: 0.0,
        referencias: 3,
        negativo: true,
        passos: 20,
        passos_fixos: false,
        guia: 2.5,
        multiplo: 16,
        largura: 1024,
        altura: 1024,
        positivo_sugerido: "",
        negativo_sugerido: "",
        dica: "Diga o que mudar e o que manter: \"troque o fundo por uma praia e mantenha a pessoa igual\".",
        licencas: &[Licenca { de: "Qwen-Image-Edit-2511 (Alibaba)", nome: "Apache 2.0", url: "https://huggingface.co/Qwen/Qwen-Image-Edit-2511" }, APACHE_QWEN25_VL],
        resumo_licenca: "livre, inclusive para uso comercial",
        aceite: "",
        uso: uso(10900, 12400, true),
        vram_minima: 4 * GB,
    },
    ModeloImagem {
        id: "qwen-image-2.1",
        nome: "Qwen-Image 2.1",
        descricao: "O Qwen novo: menor e melhor que o 2512, gera e edita com até três imagens. Só para pesquisa e avaliação.",
        pecas: &[peca("--diffusion-model", &QWEN_21), peca("--llm", &QWEN3_VL_8B), visao(&VISAO_QWEN3_VL_8B), peca("--vae", &VAE_QWEN_21)],
        extras: &["--sampling-method", "euler"],
        texto: true,
        forca: false,
        forca_padrao: 0.0,
        referencias: 3,
        negativo: true,
        passos: 25,
        passos_fixos: false,
        guia: 6.0,
        multiplo: 32,
        largura: 1024,
        altura: 1024,
        positivo_sugerido: "",
        negativo_sugerido: "",
        dica: "Descreva em frases. Com uma imagem sua, diga o que mudar nela. Se sair contrastada demais, baixe a guia para 3,5.",
        licencas: &[Licenca { de: "Qwen-Image-2.1 (Alibaba)", nome: "Qwen Research License", url: "https://huggingface.co/Qwen/Qwen-Image-2.1/blob/main/LICENSE" }, APACHE_QWEN3_VL],
        resumo_licenca: "só pesquisa e avaliação, sem uso comercial",
        aceite: ACEITE_QWEN_21,
        uso: uso(10400, 10300, true),
        vram_minima: 4 * GB,
    },
    ModeloImagem {
        id: "qwen-image-2.1-turbo",
        nome: "Qwen-Image 2.1 Turbo",
        descricao: "O Qwen novo em 8 passos: bem mais rápido, sem prompt negativo. Só para pesquisa e avaliação.",
        pecas: &[peca("--diffusion-model", &QWEN_21_TURBO), peca("--llm", &QWEN3_VL_8B), visao(&VISAO_QWEN3_VL_8B), peca("--vae", &VAE_QWEN_21)],
        extras: &["--sampling-method", "euler", "--sigmas", "qwen-image-2.1-turbo"],
        texto: true,
        forca: false,
        forca_padrao: 0.0,
        referencias: 3,
        negativo: false,
        passos: 8,
        passos_fixos: true,
        guia: 1.0,
        multiplo: 32,
        largura: 1024,
        altura: 1024,
        positivo_sugerido: "",
        negativo_sugerido: "",
        dica: "Descreva em frases. Com uma imagem sua, diga o que mudar nela.",
        licencas: &[Licenca { de: "Qwen-Image-2.1-Turbo (Alibaba)", nome: "Qwen Research License", url: "https://huggingface.co/Qwen/Qwen-Image-2.1/blob/main/LICENSE" }, APACHE_QWEN3_VL],
        resumo_licenca: "só pesquisa e avaliação, sem uso comercial",
        aceite: ACEITE_QWEN_21,
        uso: uso(10400, 10300, true),
        vram_minima: 4 * GB,
    },
    ModeloImagem {
        id: "minimax-h3-image",
        nome: "MiniMax-H3-Image",
        descricao: "33 bilhões de parâmetros em 6 passos: gera e edita com até três imagens. O mais pesado da lista.",
        pecas: &[peca("--diffusion-model", &MINIMAX_H3), peca("--llm", &TEXTO_P_H3), peca("--vae", &VAE_MINIMAX_H3)],
        extras: &["--sampling-method", "euler", "--sigmas", "minimax-h3-image", "--rng", "cpu", "--vae-tiling"],
        texto: true,
        forca: false,
        forca_padrao: 0.0,
        referencias: 3,
        negativo: false,
        passos: 6,
        passos_fixos: true,
        guia: 1.0,
        multiplo: 32,
        largura: 1024,
        altura: 1024,
        positivo_sugerido: "",
        negativo_sugerido: "",
        dica: "Para criar uma cena, escreva em inglês: em português ele pode escrever o seu pedido dentro da imagem. Para editar, português funcionou.",
        licencas: &[
            Licenca { de: "MiniMax-H3-Image (MiniMax)", nome: "MiniMax-H3-Image Community License", url: "https://huggingface.co/MiniMaxAI/MiniMax-H3-Image/blob/main/LICENSE" },
            Licenca { de: "leitor de texto P-H3-Image (Pruna AI)", nome: "MiniMax-H3 Community License", url: "https://huggingface.co/PrunaAI/P-H3-Image-Comfy/blob/main/LICENSE" },
        ],
        resumo_licenca: "permitida no Brasil; não vale na UE, Reino Unido, Coreia do Sul e EUA",
        aceite: ACEITE_MINIMAX,
        uso: uso(10400, 14700, true),
        vram_minima: 5 * GB,
    },
    ModeloImagem {
        id: "ltx-2.3",
        nome: "LTX-2.3 (um quadro)",
        descricao: "É um modelo de VÍDEO: aqui ele gera um quadro só. Para imagem parada, os outros são melhores.",
        pecas: &[peca("--diffusion-model", &LTX_23), peca("--llm", &GEMMA3_12B), peca("--embeddings-connectors", &LTX_23_LIGACAO), peca("--vae", &VAE_LTX_23)],
        extras: &["-M", "vid_gen", "--video-frames", "1", "--sampling-method", "euler"],
        texto: true,
        forca: false,
        forca_padrao: 0.0,
        referencias: 0,
        negativo: false,
        passos: 8,
        passos_fixos: false,
        guia: 1.0,
        multiplo: 32,
        largura: 1024,
        altura: 576,
        positivo_sugerido: "",
        negativo_sugerido: "",
        dica: "Descreva em inglês, em frases, como a cena de um filme.",
        licencas: &[
            Licenca { de: "LTX-2.3 (Lightricks)", nome: "LTX-2 Community License", url: "https://github.com/Lightricks/LTX-2/blob/main/LICENSE-2" },
            Licenca { de: "Gemma 3 12B (Google), que lê o texto", nome: "Gemma Terms of Use", url: "https://ai.google.dev/gemma/terms" },
        ],
        resumo_licenca: "livre para quem fatura menos de US$ 10 milhões por ano",
        aceite: ACEITE_LTX,
        uso: uso(10400, 20200, true),
        vram_minima: 5 * GB,
    },
];

/// Modelos de uso geral em que nada bloqueia conteúdo adulto, além da recusa de `conteudo.rs` (menores de idade). Um deles, de
/// licença livre, está sempre entre os recomendados.
pub const SEM_BLOQUEIO: &[&str] = &["z-image-turbo"];

/// A licença do programa que gera; aparece junto das dos modelos.
pub const LICENCA_PROGRAMA: Licenca = Licenca { de: "stable-diffusion.cpp e ggml, que geram a imagem", nome: "MIT", url: "https://github.com/leejet/stable-diffusion.cpp/blob/master/LICENSE" };

/// O programa que gera vem com o primeiro modelo.
pub const BYTES_DO_PROGRAMA: u64 = PROGRAMA.bytes;

/// Os que a pessoa adicionou, das mesmas famílias.
static ADICIONADOS: cadastro::Extras<ModeloImagem> = cadastro::Extras::novo();

/// O catálogo e os adicionados.
pub fn todos() -> Vec<&'static ModeloImagem> {
    MODELOS.iter().chain(ADICIONADOS.lista()).collect()
}

pub fn achar(id: &str) -> Option<&'static ModeloImagem> {
    todos().into_iter().find(|m| m.id == id)
}

pub fn trocar_adicionados(l: &[cadastro::Adicionado]) {
    ADICIONADOS.trocar(l.iter().filter_map(do_cadastro).collect());
}

/// Os ajustes e as outras partes vêm do modelo do catálogo da mesma família.
fn do_cadastro(a: &cadastro::Adicionado) -> Option<ModeloImagem> {
    use cadastro::preso;
    let b = MODELOS.iter().find(|m| m.id == a.base)?;
    let p = a.partes.first()?;
    let arquivo = Arquivo { nome: preso(&a.lugar(p)), url: preso(&p.url), bytes: p.bytes, sha256: preso(&p.sha256) };
    let mut pecas = b.pecas.to_vec();
    pecas.first_mut()?.arquivo = Box::leak(Box::new(arquivo));
    // as etiquetas e a licença do Pony são só dele: outro SDXL tem as próprias
    let outro_sdxl = b.id == SDXL && !format!("{} {}", a.nome, p.nome).to_lowercase().contains("pony");
    let url = if a.licenca_url.is_empty() { b.licencas[0].url } else { preso(&a.licenca_url) };
    let licencas: Vec<Licenca> = std::iter::once(Licenca { de: preso(&a.nome), nome: preso(a.nome_da_licenca()), url }).chain(b.licencas.iter().copied().skip(usize::from(outro_sdxl))).collect();
    Some(ModeloImagem {
        id: preso(&a.id),
        nome: preso(&a.nome),
        descricao: preso(&a.descricao()),
        pecas: Box::leak(pecas.into_boxed_slice()),
        positivo_sugerido: if outro_sdxl { "" } else { b.positivo_sugerido },
        negativo_sugerido: if outro_sdxl { "" } else { b.negativo_sugerido },
        dica: if outro_sdxl { "Leia na página do modelo como ele espera o prompt: frases ou etiquetas, quase sempre em inglês." } else { b.dica },
        licencas: Box::leak(licencas.into_boxed_slice()),
        resumo_licenca: a.resumo_da_licenca(),
        aceite: if outro_sdxl { "" } else { b.aceite },
        uso: a.uso(),
        ..*b
    })
}

const SDXL: &str = "pony-v6-xl";

/// O nome serve como padrão da função? Um modelo, ou um nível.
pub fn conferir_nome(nome: &str) -> Result<(), String> {
    if crate::nivel::por_nivel(nome) {
        return crate::nivel::ler(nome).map(|_| ());
    }
    achar(nome).map(|_| ()).ok_or_else(|| format!("modelo de imagem desconhecido: \"{nome}\" (use {})", todos().iter().map(|m| m.id).collect::<Vec<_>>().join(", ")))
}

impl ModeloImagem {
    pub fn pecas(&self) -> &'static [Peca] {
        self.pecas
    }
    pub fn faz(&self, modo: Modo) -> bool {
        match modo {
            Modo::Texto => self.texto,
            Modo::Imagem => self.forca,
            Modo::Referencia => self.referencias > 0,
            // quem recorta é o BiRefNet, baixado à parte (`tresd::modelos::RECORTE_DE_FUNDO`)
            Modo::Recorte => false,
        }
    }
    pub fn bytes_dos_pesos(&self) -> u64 {
        self.pecas.first().map_or(0, |p| p.arquivo.bytes)
    }
    /// (papel, nome, tamanho) do que acompanha os pesos.
    pub fn outras_partes(&self) -> Vec<(&'static str, &'static str, u64)> {
        let papel = |p: &Peca| match p.opcao {
            "--llm" => "leitor de texto",
            "--llm_vision" => "leitor de imagem",
            "--vae" => "VAE",
            _ => "ligação",
        };
        self.pecas.iter().skip(1).map(|p| (papel(p), p.arquivo.nome, p.arquivo.bytes)).collect()
    }
    pub fn bytes(&self) -> u64 {
        self.pecas.iter().map(|p| p.arquivo.bytes).sum()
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

impl Imagens {
    pub(crate) fn pasta_modelos(&self) -> PathBuf {
        self.pasta.join("modelos")
    }

    pub(crate) fn pasta_programa(&self) -> PathBuf {
        self.pasta.join("programa")
    }

    pub(crate) fn tem_programa(&self) -> bool {
        DO_PROGRAMA.iter().all(|(n, b, _)| do_tamanho(&self.pasta_programa().join(n), *b))
    }

    /// O que baixar para este modelo, com o lugar final de cada arquivo. O programa vem antes: é pequeno.
    fn partes(&self, m: &'static ModeloImagem) -> Vec<(&'static Arquivo, PathBuf)> {
        std::iter::once((&PROGRAMA, self.pasta_programa().join(PROGRAMA.nome))).chain(m.pecas.iter().map(|p| (p.arquivo, self.pasta_modelos().join(p.arquivo.nome)))).collect()
    }

    fn tem(&self, a: &Arquivo, lugar: &Path) -> bool {
        if a.nome == PROGRAMA.nome { self.tem_programa() } else { do_tamanho(lugar, a.bytes) }
    }

    fn falta(&self, m: &'static ModeloImagem) -> u64 {
        self.partes(m).iter().filter(|(a, p)| !self.tem(a, p)).map(|(a, _)| a.bytes).sum()
    }

    pub fn modelo_baixado(&self, m: &'static ModeloImagem) -> bool {
        self.falta(m) == 0
    }

    pub(super) fn candidatos(&self, modo: Option<Modo>) -> Vec<crate::nivel::Candidato> {
        let todos = todos();
        let n = todos.len() as u32;
        todos
            .into_iter()
            .filter(|m| modo.is_none_or(|x| m.faz(x)))
            .zip((0..n).rev())
            .map(|(m, preferencia)| {
                let carregado = self.residente.tem("imagem", m.id);
                let cabe = if carregado { Cabe::Agora } else { Self::cabe(m) };
                crate::nivel::Candidato { nome: m.id.into(), uso: m.uso, cabe, pronto: self.modelo_baixado(m), carregado, preferencia }
            })
            .collect()
    }

    /// (andando, baixados, total, etapa, erro) do download deste modelo.
    pub fn andamento_do_download(&self, m: &'static ModeloImagem) -> crate::baixaveis::Andamento {
        let d = self.baixando.lock().unwrap().get(m.id).cloned().unwrap_or_default();
        crate::baixaveis::Andamento { andando: d.andando, feitos: d.feitos, total: d.total, etapa: d.etapa, erro: d.erro }
    }

    /// Os aceites guardados até o protocolo 7 (`dados\imagens\aceites.json`); os de agora são de `baixaveis`.
    pub fn aceites_antigos(&self) -> BTreeMap<String, u64> {
        std::fs::read(self.pasta.join("aceites.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// O que a tela e o contrato mostram de cada modelo.
    /// `aceito`: a licença de agora deste modelo já foi aceita?
    pub fn modelos(&self, aceito: &dyn Fn(&ModeloImagem) -> bool) -> Vec<Value> {
        use crate::sistema::humano;
        let placas = crate::sistema::placas();
        let vram = placas.iter().map(|p| p.vram_total).max().unwrap_or(0);
        let ram = crate::sistema::memoria().total;
        let baixando = self.baixando.lock().unwrap().clone();
        todos()
            .into_iter()
            .map(|m| {
                let d = baixando.get(m.id).cloned().unwrap_or_default();
                let motivo = if vram == 0 {
                    "precisa de uma placa de vídeo NVIDIA".into()
                } else if vram < m.vram_minima {
                    format!("a placa tem {}; o mínimo é {}", humano(vram), humano(m.vram_minima))
                } else if ram / 8 * 7 < m.uso.ram {
                    format!("a máquina tem {} de RAM; o uso é {}", humano(ram), humano(m.uso.ram))
                } else if !tem_tudo_do_windows() {
                    FALTA_VISUAL_C.into()
                } else {
                    String::new()
                };
                let licencas: Vec<Licenca> = m.licencas.iter().copied().chain([LICENCA_PROGRAMA]).collect();
                json!({
                    "id": m.id, "nome": m.nome, "descricao": m.descricao, "dica": m.dica,
                    "nivel": m.uso.nivel().map(crate::nivel::Nivel::nome), "vram": m.uso.vram, "ram": m.uso.ram, "medido": m.uso.medido, "vram_minima": m.vram_minima,
                    "texto": m.texto, "forca": m.forca, "forca_padrao": m.forca_padrao, "referencias": m.referencias, "negativo": m.negativo,
                    "passos": m.passos, "passos_fixos": m.passos_fixos, "guia": m.guia, "multiplo": m.multiplo, "largura": m.largura, "altura": m.altura,
                    "positivo_sugerido": m.positivo_sugerido, "negativo_sugerido": m.negativo_sugerido,
                    "licencas": licencas, "resumo_licenca": m.resumo_licenca, "aceite": m.aceite, "aceito": m.aceite.is_empty() || aceito(m),
                    "cabe": motivo.is_empty(), "motivo": motivo,
                    "bytes": m.bytes() + PROGRAMA.bytes, "falta": self.falta(m), "baixado": self.modelo_baixado(m), "remover": self.o_que_apaga(m).iter().map(|x| x.1).sum::<u64>(),
                    "baixando": d.andando, "feitos": d.feitos, "total": d.total, "etapa": d.etapa, "erro": d.erro,
                })
            })
            .collect()
    }

    // ─── baixar ──────────────────────────────────────────────────────────────────────────────────

    /// Começa (ou continua) em segundo plano. `aceito` = a pessoa viu e aceitou o que `aceite` diz.
    pub fn baixar_modelo(self: &Arc<Self>, id: &str, aceito: bool) -> Result<(), String> {
        let m = achar(id).ok_or("modelo de imagem desconhecido")?;
        // quem confere e guarda o aceite é `Nucleo::baixar_modelo_de`
        if !m.aceite.is_empty() && !aceito {
            return Err(format!("para baixar o {}, leia e aceite antes a licença dele", m.nome));
        }
        if self.modelo_baixado(m) {
            return Ok(());
        }
        std::fs::create_dir_all(self.pasta_modelos()).map_err(|e| format!("não deu para criar {}: {e}", self.pasta_modelos().display()))?;
        let ja: u64 = self.partes(m).iter().filter(|(a, p)| !self.tem(a, p)).flat_map(|(_, p)| [parcial(p), novo(p)]).map(|p| p.metadata().map(|x| x.len()).unwrap_or(0)).sum();
        let precisa = self.falta(m).saturating_sub(ja) + GB;
        if let Some(livre) = espaco_livre(&self.pasta_modelos())
            && livre < precisa
        {
            return Err(format!("falta espaço no disco: precisa de {} livres e há {}", crate::sistema::humano(precisa), crate::sistema::humano(livre)));
        }
        let sinal = Arc::new(AtomicBool::new(false));
        {
            let mut b = self.baixando.lock().unwrap();
            // os modelos dividem arquivos: um download por vez
            if b.values().any(|d| d.andando) {
                return if b.get(id).is_some_and(|d| d.andando) { Ok(()) } else { Err("outro modelo de imagem está baixando: espere ou cancele".into()) };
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
            eu.registro.publicar(json!({ "tipo": "imagens", "acao": "download", "modelo": m.id, "erro": d.erro }));
        });
        Ok(())
    }

    pub fn cancelar_download(&self, id: &str) {
        if let Some(d) = self.baixando.lock().unwrap().get(id) {
            d.sinal.store(true, Ordering::Relaxed);
        }
    }

    fn baixar_partes(&self, m: &'static ModeloImagem, sinal: &AtomicBool) -> Result<(), String> {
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
                if a.nome == PROGRAMA.nome {
                    abrir_programa(&novo, &self.pasta_programa())?;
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

    // ─── remover ─────────────────────────────────────────────────────────────────────────────────

    /// Um arquivo do disco que é deste modelo (inteiro ou pela metade) e que nenhum outro modelo baixado usa, de imagem ou de vídeo.
    fn o_que_apaga(&self, m: &'static ModeloImagem) -> Vec<(PathBuf, u64)> {
        let de_outro = |nome: &str| todos().iter().any(|o| o.id != m.id && self.modelo_baixado(o) && o.pecas.iter().any(|p| p.arquivo.nome == nome)) || crate::video::modelos::usa(&self.pasta_modelos(), nome, m.id);
        m.pecas
            .iter()
            // o apontado é da pessoa: nunca sai do disco
            .filter(|p| !Path::new(p.arquivo.nome).is_absolute() && !de_outro(p.arquivo.nome))
            .map(|p| self.pasta_modelos().join(p.arquivo.nome))
            .flat_map(|p| [novo(&p), parcial(&p), p])
            .filter_map(|p| p.metadata().ok().map(|x| (p, x.len())))
            .collect()
    }

    /// Apaga os arquivos que são só deste modelo; nunca com um deles baixando ou gerando. As imagens feitas ficam.
    pub fn remover_modelo(&self, id: &str) -> Result<(), String> {
        let m = achar(id).ok_or("modelo de imagem desconhecido")?;
        // a trava fica até o fim: nenhum download começa no meio
        let mut b = self.baixando.lock().unwrap();
        if b.values().any(|d| d.andando) {
            return Err("há um modelo de imagem baixando: cancele antes de remover".into());
        }
        if self.ocupado.swap(true, Ordering::SeqCst) {
            return Err("há uma imagem sendo gerada: espere terminar ou cancele".into());
        }
        let r = (|| {
            self.residente.soltar_se_parado();
            for (p, _) in self.o_que_apaga(m) {
                cadastro::apagar_arquivo(&p)?;
            }
            cadastro::apagar_se_vazia(&self.pasta_modelos().join(m.id));
            if !todos().iter().any(|o| self.modelo_baixado(o)) && !crate::video::modelos::algum_no_disco(&self.pasta_modelos()) {
                cadastro::apagar_pasta(&self.pasta_programa())?;
            }
            Ok(())
        })();
        self.ocupado.store(false, Ordering::SeqCst);
        b.remove(m.id);
        r
    }

    /// O programa conferido agora: nada alterado no disco chega a rodar.
    pub(crate) fn conferir_programa(&self) -> Result<PathBuf, String> {
        if !tem_tudo_do_windows() {
            return Err(FALTA_VISUAL_C.into());
        }
        let (pasta, nunca) = (self.pasta_programa(), AtomicBool::new(false));
        for (n, _, h) in DO_PROGRAMA {
            if hash_de(&pasta.join(n), &nunca).ok().as_deref() != Some(*h) {
                return Err(format!("o programa que gera as imagens foi alterado ou está incompleto ({n}): remova o modelo e baixe de novo"));
            }
        }
        Ok(pasta.join("sd-cli.exe"))
    }

    /// O programa que mantém um modelo carregado, conferido agora. Quem instalou antes dele baixa o pacote de novo (33 MB).
    pub(super) fn garantir_servidor(&self, andar: &dyn Fn(&str), parar: &dyn Fn() -> bool) -> Result<PathBuf, String> {
        let (nome, _, sha) = SERVIDOR;
        let (lugar, nunca) = (self.pasta_programa().join(nome), AtomicBool::new(false));
        let bom = || hash_de(&lugar, &nunca).ok().as_deref() == Some(sha);
        if bom() {
            return Ok(lugar);
        }
        andar("baixando o programa (33 MB, só na primeira vez)");
        let zip = self.pasta_programa().join("servidor.zip.novo");
        if !do_tamanho(&zip, PROGRAMA.bytes) {
            let sinal = AtomicBool::new(false);
            crate::baixar::baixar_arquivo(PROGRAMA.url, None, &zip, PROGRAMA.bytes, &sinal, |_| {
                if parar() {
                    sinal.store(true, Ordering::Relaxed);
                }
            })?;
        }
        let certo = hash_de(&zip, &nunca)? == PROGRAMA.sha256;
        let r = if certo { extrair(&zip, &self.pasta_programa(), &[SERVIDOR]) } else { Err("o programa baixado não confere com o original: tente de novo".into()) };
        let _ = std::fs::remove_file(&zip);
        r.map(|()| lugar)
    }

    /// Cabe agora, só fechando programas, ou nunca nesta máquina?
    pub fn cabe(m: &ModeloImagem) -> Cabe {
        let vram = crate::sistema::placas().iter().map(|p| p.vram_total).max().unwrap_or(0);
        match () {
            _ if vram < m.vram_minima || crate::sistema::memoria().total / 8 * 7 < m.uso.ram => Cabe::Nao,
            _ if Self::escolher_placa(m).is_ok() => Cabe::Agora,
            _ => Cabe::SeLiberar,
        }
    }

    /// A placa com mais memória livre e quanto dá para usar dela; ou o que falta. Só a margem é descontada: a reserva do jogo
    /// é para modelos que ficam na memória, e este sai em minutos (com o jogo aberto, o uso dele já não está no livre).
    pub(super) fn escolher_placa(m: &ModeloImagem) -> Result<(crate::sistema::Placa, u64), Falha> {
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
                (p, c)
            })
            .map(|(p, c)| (p, c.vram.livre.saturating_sub(c.vram.margem), c.ram.margem))
            .max_by_key(|(_, vram, _)| *vram)
            .ok_or_else(|| Falha::nova(ex::CodigoErro::ModeloIndisponivel, "gerar imagens precisa de uma placa de vídeo NVIDIA").com_motivo("sem_placa"))?;
        if vram < m.vram_minima {
            return Err(falta("memória na placa de vídeo", m.vram_minima, vram));
        }
        if let Some((o_que, precisa, livre)) = falta_no_computador(&m.uso, &crate::nivel::memoria(), margem) {
            return Err(falta(o_que, precisa, livre));
        }
        Ok((placa, vram))
    }
}

/// O que falta na memória do computador: (o quê, quanto precisa, quanto dá para usar). A folga é de 1/8 da RAM, ou a margem da
/// configuração se for maior. A memória reservada (RAM + paginação) também conta: o Windows reserva lá o que vai para a placa
/// (medido: a reserva fica perto de placa + RAM), e ela acaba antes da RAM.
pub(crate) fn falta_no_computador(uso: &Uso, m: &crate::sistema::Memoria, margem: u64) -> Option<(&'static str, u64, u64)> {
    let folga = margem.max(m.total / 8);
    let ram = m.livre.saturating_sub(folga);
    let reserva = m.commit_livre.saturating_sub(margem);
    if ram < uso.ram {
        return Some(("memória RAM", uso.ram, ram));
    }
    (reserva < uso.ram + uso.vram).then_some(("memória reservada do Windows (RAM + arquivo de paginação)", uso.ram + uso.vram, reserva))
}

/// O pacote oficial usa o runtime do Visual C++ e o OpenMP dele.
#[cfg(windows)]
pub(crate) fn tem_tudo_do_windows() -> bool {
    let sistema = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join("System32");
    tem_visual_c() && sistema.join("vcomp140.dll").exists()
}

#[cfg(not(windows))]
pub(crate) fn tem_tudo_do_windows() -> bool {
    tem_visual_c()
}

/// Tira do zip só os arquivos conhecidos, cada um conferido.
pub(crate) fn abrir_programa(zip: &Path, pasta: &Path) -> Result<(), String> {
    extrair(zip, pasta, &[DO_PROGRAMA, &[SERVIDOR]].concat())
}

fn extrair(zip: &Path, pasta: &Path, quais: &[(&str, u64, &str)]) -> Result<(), String> {
    use std::io::Read;
    let ruim = |e: &dyn std::fmt::Display| format!("o pacote do stable-diffusion.cpp não abre: {e}");
    std::fs::create_dir_all(pasta).map_err(|e| ruim(&e))?;
    let mut z = zip::ZipArchive::new(std::fs::File::open(zip).map_err(|e| ruim(&e))?).map_err(|e| ruim(&e))?;
    for (nome, bytes, sha) in quais {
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
