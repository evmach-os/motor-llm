//! O trabalho de UMA tarefa. De texto ou imagem, o `sd-cli` faz tudo. A partir de um vídeo, o motor lê os quadros, prepara o
//! que o VACE espera, roda um roteiro `.dgl` por trecho e junta o resultado.
//!
//! Continuar é imagem → vídeo a partir do último quadro, tantas vezes quantas forem precisas. Aumentar os quadros é do RIFE, em
//! blocos, para o vídeo nunca ficar inteiro no disco.
//!
//! ```text
//! <tarefa>\obra\original\   os quadros do vídeo, no tamanho do resultado
//! <tarefa>\obra\pronto\     os quadros do resultado, na ordem
//! <tarefa>\obra\…           o que cada chamada lê e grava; a pasta inteira sai no fim, com erro ou sem
//! ```

use super::mascara::{self, Caixa, Mascara};
use super::residente::Pedir;
use super::processo::{Passos, cancelada, explicar, interno, seguir};
use super::*;
use crate::imagens::gerar::{PLACA_DO_RECORTE, limite, lisa, placa_do_programa};
use crate::midia::{self, EscritorMp4, MarcaDeIa};
use image::{RgbImage, RgbaImage, imageops};
use std::process::Command;

pub(super) const OBRA: &str = "obra";
/// Quadros repetidos entre dois trechos: o seguinte começa vendo como o anterior acabou.
pub(super) const SOBRA: u32 = 13;
/// A pessoa é procurada de tantos em tantos quadros: um por quadro latente.
const PASSO: u32 = 4;
/// O programa do recorte lê até 12 imagens por vez, com o modelo carregado uma vez só.
const LOTE: usize = 12;
const CINZA: u8 = 128;
/// Quantos quadros o RIFE lê por vez, no máximo; com quadros grandes, menos: eles esperam no disco.
const BLOCO: u32 = 64;
const PONTOS_POR_BLOCO: u32 = 130_000_000;
/// O máximo que a cor da continuação é corrigida, em cada canal (0 a 255).
const CORRECAO: f32 = 12.0;

const ROTEIRO_TROCAR: &str = include_str!("trocar_pessoa.dgl");
const ROTEIRO_EDITAR: &str = include_str!("editar.dgl");
/// Quando a pessoa não descreve a cena.
const SEM_TEXTO: &str = "The person from the reference image, with the same face, hair and clothes, moves naturally in the scene. Realistic light and shadows that match the background, sharp details.";

/// `dados\video\local.json`: no lugar dos programas, outro com os mesmos argumentos (só pelo arquivo, para os testes).
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ConfigLocal {
    pub comando: Vec<String>,
}

/// (primeiro quadro, quantos quadros o modelo faz) de cada trecho. O último pode passar do fim: o último quadro se repete.
pub(super) fn trechos(total: u32, m: &ModeloVideo) -> Vec<(u32, u32)> {
    let (max, mut v, mut inicio) = (m.quadros_max, Vec::new(), 0);
    loop {
        let falta = total - inicio;
        if falta <= max {
            // um trecho curto demais sai ruim: começa antes, vendo mais do que já está pronto
            let n = m.quadros_validos(falta.max(33.min(total)));
            v.push((total.saturating_sub(n).min(inicio), n));
            return v;
        }
        v.push((inicio, max));
        inicio += max - SOBRA;
    }
}

/// Quantos quadros novos cada chamada faz ao continuar, em partes parecidas: uma curta demais sai ruim. O modelo faz um a mais,
/// o primeiro, que repete o último do vídeo.
pub(super) fn partes_da_continuacao(novos: u32, m: &ModeloVideo) -> Vec<u32> {
    let k = novos.div_ceil(m.quadros_max - 1).max(1);
    (0..k).map(|i| novos / k + u32::from(i < novos % k)).collect()
}

/// (quadros lidos por bloco, quadros repetidos entre dois blocos) para ir de `tem` a `quer` por segundo. O RIFE põe o quadro
/// `i` de `n` no instante `i × lidos ÷ n`: para nada sair do lugar, os dois são múltiplos do menor passo que dá um número inteiro.
pub(super) fn blocos(tem: u32, quer: u32, pontos: u32) -> (u32, u32) {
    let (mut a, mut b) = (tem, quer);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let passo = tem / a;
    let cabem = (PONTOS_POR_BLOCO / pontos.max(1)).clamp(8, BLOCO);
    (passo * cabem.div_ceil(passo).max(2), passo)
}

/// Quanto a cor média de `novo` precisa mudar, em cada canal, para ser a de `antes`.
pub(super) fn desvio(antes: &RgbImage, novo: &RgbImage) -> [f32; 3] {
    let media = |i: &RgbImage| {
        let s = i.pixels().fold([0u64; 3], |s, p| [0, 1, 2].map(|k| s[k] + u64::from(p[k])));
        s.map(|s| s as f32 / (i.width() * i.height()).max(1) as f32)
    };
    let (a, n) = (media(antes), media(novo));
    [0, 1, 2].map(|k| (a[k] - n[k]).clamp(-CORRECAO, CORRECAO))
}

/// Como o vídeo de entrada cabe no tamanho do resultado: preenche tudo, cortando no centro o que sobra.
#[derive(Clone, Copy, Debug)]
pub(super) struct Enquadre {
    pub largura: u32,
    pub altura: u32,
}

impl Enquadre {
    fn aplicar(self, q: RgbImage) -> RgbImage {
        if q.dimensions() == (self.largura, self.altura) {
            return q;
        }
        image::DynamicImage::ImageRgb8(q).resize_to_fill(self.largura, self.altura, imageops::FilterType::Triangle).to_rgb8()
    }

    /// Um ponto (0..1) do vídeo de entrada, de `l`×`a`, no resultado.
    pub fn ponto(self, p: Ponto, l: u32, a: u32) -> (f32, f32) {
        let (l, a, sl, sa) = (l as f32, a as f32, self.largura as f32, self.altura as f32);
        let escala = (sl / l).max(sa / a);
        let eixo = |v: f32, de: f32, para: f32| ((v * de * escala - (de * escala - para) / 2.0) / para).clamp(0.0, 1.0);
        (eixo(p.x, l, sl), eixo(p.y, a, sa))
    }
}

/// A pessoa da imagem inteira no quadro, sobre branco: o VACE oficial prepara a referência assim. `recorte` = a imagem já sem
/// o fundo, com a cor multiplicada pela transparência.
pub(super) fn referencia(imagem: &RgbImage, recorte: Option<&RgbaImage>, largura: u32, altura: u32) -> RgbImage {
    let pessoa = recorte.and_then(|r| {
        let m = Mascara { largura: r.width() as usize, altura: r.height() as usize, px: r.pixels().map(|p| p[3] > 127).collect() };
        let c = m.caixa().filter(|_| m.area() * 100 > m.px.len())?;
        let sobre_branco = RgbImage::from_fn(r.width(), r.height(), |x, y| {
            let p = r.get_pixel(x, y);
            image::Rgb([0, 1, 2].map(|k| p[k].saturating_add(255 - p[3])))
        });
        Some(imageops::crop_imm(&sobre_branco, c.x, c.y, c.largura, c.altura).to_image())
    });
    let img = pessoa.as_ref().unwrap_or(imagem);
    let escala = (largura as f32 / img.width() as f32).min(altura as f32 / img.height() as f32);
    let (l, a) = (((img.width() as f32 * escala) as u32).clamp(1, largura), ((img.height() as f32 * escala) as u32).clamp(1, altura));
    let mut tela = RgbImage::from_pixel(largura, altura, image::Rgb([255; 3]));
    imageops::replace(&mut tela, &imageops::resize(img, l, a, imageops::FilterType::Lanczos3), i64::from((largura - l) / 2), i64::from((altura - a) / 2));
    tela
}

/// O roteiro com os valores deste trecho. Os textos vão como literais JSON, que é o que o DGL lê.
pub(super) fn roteiro(t: &TarefaVideo, m: &ModeloVideo, quadros: u32) -> String {
    roteiro_em(t, m, quadros, MODELOS, OBRA)
}

/// `modelos` e `obra`: as pastas, a partir da pasta em que o programa roda.
pub(super) fn roteiro_em(t: &TarefaVideo, m: &ModeloVideo, quadros: u32, modelos: &str, obra: &str) -> String {
    let q = &t.pedido;
    let modelo = |opcao: &str| json!(format!("{modelos}{}", m.arquivo(opcao)));
    let positivo = if q.positivo.trim().is_empty() { SEM_TEXTO } else { &q.positivo };
    let troca = q.modo == Modo::TrocarPessoa;
    let mut v = vec![
        ("caminho_modelo", modelo("--diffusion-model")),
        ("caminho_texto", modelo("--t5xxl")),
        ("caminho_vae", modelo("--vae")),
        ("inativo", json!(format!("{obra}/inativo"))),
        ("reativo", json!(format!("{obra}/reativo"))),
        ("mascara", json!(format!("{obra}/mascara.npy"))),
        ("saida", json!(format!("{obra}/saida/%05d.png"))),
        ("positivo", json!(positivo)),
        ("negativo", json!(if q.negativo.trim().is_empty() { super::modelos::NEGATIVO_WAN } else { &q.negativo })),
        ("semente", json!(q.semente.unwrap_or(1))),
        ("largura", json!(q.largura)),
        ("altura", json!(q.altura)),
        ("quadros", json!(quadros)),
        ("fps", json!(q.fps)),
        ("passos", json!(q.passos)),
        ("guia", json!(f64::from(q.guia))),
    ];
    v.push(if troca { ("referencia", json!(format!("{obra}/referencia.png"))) } else { ("original", json!(format!("{obra}/base"))) });
    if !troca {
        v.push(("forca", json!(f64::from(q.forca))));
    }
    let linhas: Vec<String> = v.into_iter().map(|(n, v)| format!("    {n} = {v}")).collect();
    let molde = if troca { ROTEIRO_TROCAR } else { ROTEIRO_EDITAR };
    molde.replace("{{variaveis}}", &linhas.join("\n"))
}

/// Da pasta da tarefa (`dados\video\tarefas\<id>`) para os modelos: caminhos relativos, porque o programa pode não abrir nomes
/// com letras fora da página de código do Windows.
const MODELOS: &str = "../../../imagens/modelos/";
const MODELOS_DO_RECORTE: &str = "../../../3d/modelos/trellis2-comum";

/// Os argumentos de texto → vídeo e imagem → vídeo.
pub(super) fn argumentos(t: &TarefaVideo, m: &ModeloVideo) -> Vec<String> {
    let q = &t.pedido;
    let mut a: Vec<String> = Vec::new();
    let mut por = |v: &[&str]| a.extend(v.iter().map(|s| s.to_string()));
    por(&["-M", "vid_gen"]);
    for (opcao, arquivo) in m.pecas {
        por(&[opcao, &format!("{MODELOS}{}", arquivo.nome)]);
    }
    por(m.extras);
    por(&["--prompt-file", "obra/positivo.txt"]);
    if m.negativo {
        por(&["--negative-prompt-file", "obra/negativo.txt"]);
    }
    por(&["-W", &q.largura.to_string(), "-H", &q.altura.to_string(), "--video-frames", &t.quadros.to_string(), "--fps", &q.fps.to_string()]);
    por(&["--steps", &q.passos.to_string(), "--cfg-scale", &q.guia.to_string(), "-s", &q.semente.unwrap_or(1).to_string()]);
    if q.modo == Modo::Imagem {
        for (opcao, e) in ["--init-img", "--end-img"].iter().zip(&t.entradas) {
            por(&[opcao, e]);
        }
    }
    por(&["--vae-tiling", "--vae-tile-size", "256x256", "--attn-type", "off,diffusion=flash", "--disable-image-metadata", "-o", "obra/saida/%05d.png"]);
    a
}

pub(super) fn gravar_png(p: &Path, img: &RgbImage) -> Result<(), Falha> {
    use image::ImageEncoder;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    let disco = |e: String| interno(format!("não deu para gravar {}: {e}", p.display()));
    let f = std::io::BufWriter::new(std::fs::File::create(p).map_err(|e| disco(e.to_string()))?);
    PngEncoder::new_with_quality(f, CompressionType::Fast, FilterType::Up).write_image(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgb8).map_err(|e| disco(e.to_string()))
}

fn ler_png(p: &Path) -> Result<RgbImage, Falha> {
    image::open(p).map(|i| i.to_rgb8()).map_err(|e| interno(format!("não deu para ler {}: {e}", p.display())))
}

pub(super) fn numero(i: u32) -> String {
    format!("{i:05}.png")
}

/// Os quadros que o programa gravou, na ordem.
fn gravados(pasta: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(pasta).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "png")).collect();
    v.sort();
    v
}

/// Quem procurar e o que já se sabe em cada quadro-chave.
struct Procura {
    quadros: Vec<u32>,
    vistas: Vec<Option<Mascara>>,
    refeito: Vec<bool>,
}

impl Video {
    fn config_local(&self) -> ConfigLocal {
        std::fs::read(self.pasta.join("local.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub(super) fn comando_de_teste(&self) -> bool {
        !self.config_local().comando.is_empty()
    }

    pub(super) fn gerar(&self, t: &TarefaVideo, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let m = modelos::achar(&t.pedido.modelo).ok_or_else(|| invalido("modelo de vídeo desconhecido"))?;
        let obra = self.pasta_da_tarefa(&t.id).join(OBRA);
        std::fs::create_dir_all(&obra).map_err(|e| interno(format!("não deu para gravar em {}: {e}", obra.display())))?;
        let r = match t.pedido.modo {
            Modo::Texto | Modo::Imagem => self.do_zero(t, m, parar),
            Modo::Editar | Modo::TrocarPessoa => self.do_video(t, m, parar),
            Modo::Continuar => self.continuar(t, m, parar),
            Modo::AumentarQuadros => self.aumentar(t, m, parar),
        };
        // os quadros e a cópia do vídeo de entrada podem ter gente de verdade: não ficam no disco
        let _ = std::fs::remove_dir_all(&obra);
        r
    }

    /// O `sd-cli` na placa escolhida, com os argumentos de memória, na pasta da tarefa.
    fn gerador(&self, t: &TarefaVideo, m: &'static ModeloVideo, parar: &dyn Fn() -> bool) -> Result<Command, Falha> {
        let comando = self.config_local().comando;
        let mut c = if let Some((programa, args)) = comando.split_first() {
            let mut c = Command::new(programa);
            c.args(args);
            c
        } else {
            let (placa, livre) = crate::nivel::esperar_memoria(parar, &|e| self.andar(&t.id, e, 0.0), || Self::escolher_placa(m))?;
            let exe = self.imagens.conferir_programa().map_err(interno)?;
            let dispositivo = placa_do_programa(&exe, &placa)?;
            self.mudar(&t.id, |t| t.placa = placa.nome.clone());
            let mut c = Command::new(exe);
            // se o modelo for maior que o limite, ele é dividido em partes
            c.args(["--backend", &dispositivo, "--max-vram", &format!("{:.2}", limite(livre) as f64 / (1u64 << 30) as f64), "--offload-to-cpu"]);
            c
        };
        c.current_dir(self.pasta_da_tarefa(&t.id));
        Ok(c)
    }

    /// Faz os quadros no modelo carregado ou numa chamada do `sd-cli`, com o andamento entre `de` e `ate`, e devolve os que
    /// saíram.
    #[allow(clippy::too_many_arguments)]
    fn chamar(&self, t: &TarefaVideo, m: &'static ModeloVideo, o_que: &Pedir, quadros: u32, (de, ate): (f32, f32), nome: &str, parar: &dyn Fn() -> bool) -> Result<Vec<PathBuf>, Falha> {
        let pasta = self.pasta_da_tarefa(&t.id);
        let log = if self.no_residente(t, m, o_que, (de, ate), nome, parar)? {
            String::new()
        } else {
            let mut cmd = self.gerador(t, m, parar)?;
            match o_que {
                Pedir::Direto(parte) => cmd.args(argumentos(parte, m)),
                Pedir::Roteiro(n) => {
                    std::fs::write(pasta.join(OBRA).join("roteiro.dgl"), roteiro(t, m, *n)).map_err(|e| interno(format!("disco: {e}")))?;
                    cmd.args(["-M", "dgl", "--script", "obra/roteiro.dgl", "--attn-type", "off,diffusion=flash", "--disable-image-metadata"])
                }
            };
            let mut passos = Passos::default();
            seguir(cmd, &pasta.join("executor.log"), parar, &mut |l| {
                if let Some((etapa, p)) = passos.linha(l) {
                    self.andar(&t.id, &format!("{nome}{etapa}"), de + (ate - de) * p);
                }
            })?
        };
        let saiu = gravados(&pasta.join(OBRA).join("saida"));
        if saiu.len() < quadros as usize {
            return Err(explicar(&log, None));
        }
        // conta com valores inválidos (placa sem precisão bastante) sai como um retângulo liso
        if lisa(&ler_png(&saiu[saiu.len() / 2])?) {
            return Err(interno("o vídeo saiu vazio (todo de uma cor só): tente outra semente ou outro tamanho"));
        }
        Ok(saiu)
    }

    fn do_zero(&self, t: &TarefaVideo, m: &'static ModeloVideo, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let obra = self.pasta_da_tarefa(&t.id).join(OBRA);
        self.gravar_textos(t, &obra)?;
        let quadros = self.chamar(t, m, &Pedir::Direto(t), t.quadros, (0.0, 0.96), "", parar)?;
        self.fechar(t, &quadros, None, MarcaDeIa::Gerado, parar)
    }

    fn gravar_textos(&self, t: &TarefaVideo, obra: &Path) -> Result<(), Falha> {
        let disco = |e: std::io::Error| interno(format!("não deu para gravar em {}: {e}", obra.display()));
        std::fs::create_dir_all(obra.join("saida")).map_err(disco)?;
        // os textos vão por arquivo: na linha de comando, qualquer programa do computador os leria
        std::fs::write(obra.join("positivo.txt"), &t.pedido.positivo).map_err(disco)?;
        let negativo = if t.pedido.negativo.trim().is_empty() { modelos::NEGATIVO_WAN } else { &t.pedido.negativo };
        std::fs::write(obra.join("negativo.txt"), negativo).map_err(disco)
    }

    /// O arquivo do vídeo de entrada.
    fn entrada(&self, t: &TarefaVideo) -> PathBuf {
        if t.pedido.video_caminho.is_empty() { self.pasta_da_tarefa(&t.id).join(&t.video) } else { PathBuf::from(&t.pedido.video_caminho) }
    }

    /// O vídeo de entrada e, depois dele, os quadros novos: cada chamada parte do último quadro que já existe.
    fn continuar(&self, t: &TarefaVideo, m: &'static ModeloVideo, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let q = &t.pedido;
        let obra = self.pasta_da_tarefa(&t.id).join(OBRA);
        let disco = |e: std::io::Error| interno(format!("não deu para gravar em {}: {e}", obra.display()));
        self.andar(&t.id, "lendo o vídeo", 0.0);
        let (original, pronto) = (obra.join("original"), obra.join("pronto"));
        let (ja, info) = self.ler(t, &self.entrada(t), Enquadre { largura: q.largura, altura: q.altura }, &original, parar)?;
        std::fs::create_dir_all(&pronto).map_err(disco)?;
        self.gravar_textos(t, &obra)?;
        let mut quadros: Vec<PathBuf> = (0..ja).map(|i| original.join(numero(i))).collect();
        let partes = partes_da_continuacao(quadros_a_mais(q), m);
        let fatia = 0.93 / partes.len() as f32;
        for (i, novos) in partes.iter().copied().enumerate() {
            let nome = if partes.len() > 1 { format!("parte {} de {} · ", i + 1, partes.len()) } else { String::new() };
            let ultimo = ler_png(&quadros[quadros.len() - 1])?;
            gravar_png(&obra.join("ultimo.png"), &ultimo)?;
            let _ = std::fs::remove_dir_all(obra.join("saida"));
            std::fs::create_dir_all(obra.join("saida")).map_err(disco)?;
            let mut parte = t.clone();
            parte.quadros = m.quadros_validos(novos + 1);
            parte.entradas = vec![format!("{OBRA}/ultimo.png")];
            parte.pedido.modo = Modo::Imagem;
            // a mesma semente em todas repetiria o mesmo movimento
            parte.pedido.semente = Some((q.semente.unwrap_or(1).wrapping_add(i as u32)) & i32::MAX as u32);
            let de = 0.03 + fatia * i as f32;
            let saiu = self.chamar(t, m, &Pedir::Direto(&parte), novos + 1, (de, de + fatia), &nome, parar)?;
            // o primeiro é o último do vídeo, refeito: serve só para medir quanto a cor mudou
            let muda = desvio(&ultimo, &ler_png(&saiu[0])?);
            for p in &saiu[1..=novos as usize] {
                let mut img = ler_png(p)?;
                if img.dimensions() != ultimo.dimensions() {
                    return Err(interno("o programa devolveu quadros de outro tamanho"));
                }
                img.pixels_mut().for_each(|p| *p = image::Rgb([0, 1, 2].map(|k| (f32::from(p[k]) + muda[k]).round().clamp(0.0, 255.0) as u8)));
                let lugar = pronto.join(numero(quadros.len() as u32));
                gravar_png(&lugar, &img)?;
                quadros.push(lugar);
            }
        }
        let som = if q.manter_som && info.tem_som { midia::som(&self.entrada(t), f64::from(q.inicio_s), f64::from(ja) / f64::from(q.fps)).map_err(ruim_no_video)? } else { None };
        self.fechar(t, &quadros, som, MarcaDeIa::Editado, parar)
    }

    /// O RIFE na placa com mais memória livre, na pasta da tarefa.
    fn interpolador(&self, t: &TarefaVideo, m: &'static ModeloVideo, parar: &dyn Fn() -> bool) -> Result<(PathBuf, Vec<String>), Falha> {
        if let Some((programa, args)) = self.config_local().comando.split_first() {
            return Ok((programa.into(), args.to_vec()));
        }
        let (placa, _) = crate::nivel::esperar_memoria(parar, &|e| self.andar(&t.id, e, 0.0), || Self::escolher_placa(m))?;
        let exe = self.conferir_rife().map_err(interno)?;
        let gemeas: Vec<u32> = crate::sistema::placas().iter().filter(|p| p.nome == placa.nome).map(|p| p.indice).collect();
        let vez = gemeas.iter().position(|i| *i == placa.indice).unwrap_or(0);
        // este programa escreve a lista na saída de erro
        let mut c = Command::new(&exe);
        crate::imagens::gerar::sem_janela(&mut c);
        let lista = c.arg("-l").stdin(std::process::Stdio::null()).output().map(|o| String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned()).unwrap_or_default();
        let gpu = placa_do_rife(&lista, &placa.nome, vez).ok_or_else(|| interno(format!("o RIFE não encontrou a placa {} (falta o Vulkan? atualize o driver)", placa.nome)))?;
        self.mudar(&t.id, |t| t.placa = placa.nome.clone());
        Ok((exe, vec!["-g".into(), gpu.to_string(), "-j".into(), "2:2:4".into()]))
    }

    /// Cria os quadros que faltam, em blocos: lê, interpola, grava no arquivo e apaga.
    fn aumentar(&self, t: &TarefaVideo, m: &'static ModeloVideo, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        use rayon::prelude::*;
        let q = &t.pedido;
        let (pasta, video) = (self.pasta_da_tarefa(&t.id), self.entrada(t));
        let (de, para) = (pasta.join(OBRA).join("original"), pasta.join(OBRA).join("pronto"));
        let disco = |e: std::io::Error| interno(format!("não deu para gravar em {}: {e}", pasta.display()));
        std::fs::create_dir_all(&de).map_err(disco)?;
        let (programa, args) = self.interpolador(t, m, parar)?;
        self.andar(&t.id, "lendo o vídeo", 0.0);
        let info = midia::informacoes(&video).map_err(ruim_no_video)?;
        let tem = cadencia_inteira(info.fps);
        let mut leitor = midia::abrir(&video, f64::from(q.inicio_s), f64::from(q.duracao_s), tem, 0).map_err(ruim_no_video)?;
        let som = if q.manter_som && info.tem_som { midia::som(&video, f64::from(q.inicio_s), f64::from(q.duracao_s)).map_err(ruim_no_video)? } else { None };
        let provisorio = pasta.join(OBRA).join("video.mp4");
        let mut escritor = EscritorMp4::criar(&provisorio, q.largura, q.altura, q.fps, som).map_err(interno)?;
        let (bloco, passo) = blocos(tem, q.fps, q.largura * q.altura);
        let (mut capa, mut feitos, mut lidos, meio) = (None, 0, 0, t.quadros / 2);
        loop {
            let mut acabou = false;
            while lidos < bloco && !acabou {
                if parar() {
                    return Err(cancelada());
                }
                match leitor.next() {
                    Some(img) => {
                        let img = img.map_err(ruim_no_video)?.imagem().ok_or_else(|| interno("um quadro do vídeo veio incompleto"))?;
                        gravar_png(&de.join(numero(lidos)), &imageops::crop_imm(&img, 0, 0, q.largura, q.altura).to_image())?;
                        lidos += 1;
                    }
                    None => acabou = true,
                }
            }
            if feitos == 0 && lidos < 2 {
                return Err(invalido("o trecho do vídeo é curto demais: ele precisa ter pelo menos 2 quadros"));
            }
            // o fim é completado com o último quadro; no meio, os repetidos ficam para o bloco seguinte
            let entram = if acabou { lidos.max(2).div_ceil(passo) * passo } else { bloco };
            for i in lidos..bloco {
                let p = de.join(numero(i));
                if i < entram { std::fs::copy(de.join(numero(lidos - 1)), p).map(|_| ()).map_err(disco)? } else { let _ = std::fs::remove_file(p); }
            }
            let saem = entram / passo * (q.fps * passo / tem);
            let valem = if acabou { (lidos * q.fps).div_ceil(tem) } else { (bloco - passo) / passo * (q.fps * passo / tem) };
            let _ = std::fs::remove_dir_all(&para);
            std::fs::create_dir_all(&para).map_err(disco)?;
            let mut cmd = Command::new(&programa);
            cmd.current_dir(&pasta).args(&args);
            cmd.args(["-i", "obra/original", "-o", "obra/pronto", "-m", &format!("../../quadros/{}", super::arquivos::PASTA_RIFE), "-n", &saem.to_string(), "-f", "%05d.png"]);
            seguir(cmd, &pasta.join("executor.log"), parar, &mut |_| {})?;
            let saiu = gravados(&para);
            if saiu.len() != saem as usize {
                return Err(interno("o programa que aumenta os quadros parou no meio: pode ter faltado memória na placa. Feche programas que a usam e tente de novo"));
            }
            // abrir o PNG é a parte lenta: alguns por vez
            for lote in saiu[..valem as usize].chunks(8) {
                if parar() {
                    return Err(cancelada());
                }
                for img in lote.par_iter().map(|p| ler_png(p)).collect::<Result<Vec<_>, _>>()? {
                    escritor.quadro(img.as_raw()).map_err(interno)?;
                    feitos += 1;
                    if capa.is_none() || feitos == meio {
                        capa = Some(img);
                    }
                }
            }
            self.andar(&t.id, "criando os quadros", 0.97 * (feitos as f32 / t.quadros.max(1) as f32).min(1.0));
            if acabou {
                break;
            }
            for i in 0..passo {
                std::fs::rename(de.join(numero(bloco - passo + i)), de.join(numero(i))).map_err(disco)?;
            }
            lidos = passo;
        }
        let capa = capa.ok_or_else(|| interno("o programa de vídeo não devolveu nenhum quadro"))?;
        self.entregar(t, escritor, &capa, feitos, MarcaDeIa::Editado)
    }

    // ─── a partir de um vídeo ────────────────────────────────────────────────────────────────────

    fn do_video(&self, t: &TarefaVideo, m: &'static ModeloVideo, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let q = &t.pedido;
        let pasta = self.pasta_da_tarefa(&t.id);
        let obra = pasta.join(OBRA);
        let video = self.entrada(t);
        self.andar(&t.id, "lendo o vídeo", 0.0);
        let enquadre = Enquadre { largura: q.largura, altura: q.altura };
        let (total, info) = self.ler(t, &video, enquadre, &obra.join("original"), parar)?;
        let mascaras = if q.modo == Modo::TrocarPessoa {
            let ponto = q.pessoa.map(|p| enquadre.ponto(p, info.largura, info.altura));
            Some(self.mascarar(t, total, ponto, parar)?)
        } else {
            None
        };
        let comeco = if mascaras.is_some() { 0.18 } else { 0.03 };
        std::fs::create_dir_all(obra.join("pronto")).map_err(|e| interno(format!("disco: {e}")))?;
        let trechos = trechos(total, m);
        let (mut feitos, fatia) = (0, (0.96 - comeco) / trechos.len() as f32);
        for (i, (inicio, n)) in trechos.iter().copied().enumerate() {
            let nome = if trechos.len() > 1 { format!("trecho {} de {} · ", i + 1, trechos.len()) } else { String::new() };
            let de = comeco + fatia * i as f32;
            self.andar(&t.id, &format!("{nome}preparando"), de);
            self.preparar_trecho(t, (inicio, n), (feitos, total), mascaras.as_ref())?;
            let saiu = self.chamar(t, m, &Pedir::Roteiro(n), n, (de, de + fatia), &nome, parar)?;
            feitos = self.juntar(&obra, &saiu, (inicio, n), (feitos, total), mascaras.as_ref())?;
        }
        let som = if q.manter_som && info.tem_som { midia::som(&video, f64::from(q.inicio_s), f64::from(total) / f64::from(q.fps)).map_err(ruim_no_video)? } else { None };
        let quadros: Vec<PathBuf> = (0..total).map(|i| obra.join("pronto").join(numero(i))).collect();
        self.fechar(t, &quadros, som, MarcaDeIa::Editado, parar)
    }

    /// Os quadros do trecho pedido, no tamanho do resultado, um arquivo por quadro.
    fn ler(&self, t: &TarefaVideo, video: &Path, enquadre: Enquadre, para: &Path, parar: &dyn Fn() -> bool) -> Result<(u32, midia::Informacoes), Falha> {
        let q = &t.pedido;
        std::fs::create_dir_all(para).map_err(|e| interno(format!("não deu para gravar em {}: {e}", para.display())))?;
        let leitor = midia::abrir(video, f64::from(q.inicio_s), f64::from(q.duracao_s), q.fps, 2 * q.largura.max(q.altura)).map_err(ruim_no_video)?;
        let (info, previstos) = (leitor.informacoes(), leitor.quadros_previstos().max(1));
        let max = q.modo.maximo_s() * q.fps;
        let mut n = 0;
        for quadro in leitor.take(max as usize) {
            if parar() {
                return Err(cancelada());
            }
            let img = quadro.map_err(ruim_no_video)?.imagem().ok_or_else(|| interno("um quadro do vídeo veio incompleto"))?;
            gravar_png(&para.join(numero(n)), &enquadre.aplicar(img))?;
            n += 1;
            self.andar(&t.id, "lendo o vídeo", 0.03 * n as f32 / previstos as f32);
        }
        if n < MINIMO_DE_QUADROS {
            return Err(invalido(format!("o trecho do vídeo é curto demais: ele precisa ter pelo menos {MINIMO_DE_QUADROS} quadros")));
        }
        self.mudar(&t.id, |t| (t.quadros, t.pedido.duracao_s) = (n + quadros_a_mais(&t.pedido), n as f32 / t.pedido.fps as f32));
        Ok((n, info))
    }

    /// As pastas que o roteiro lê: o que fica, o que muda e a máscara de cada quadro do trecho.
    fn preparar_trecho(&self, t: &TarefaVideo, (inicio, n): (u32, u32), (feitos, total): (u32, u32), mascaras: Option<&Mascaras>) -> Result<(), Falha> {
        let obra = self.pasta_da_tarefa(&t.id).join(OBRA);
        for p in ["inativo", "reativo", "base", "saida"] {
            let p = obra.join(p);
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).map_err(|e| interno(format!("não deu para gravar em {}: {e}", p.display())))?;
        }
        let (l, a) = (t.pedido.largura, t.pedido.altura);
        let neutro = RgbImage::from_pixel(l, a, image::Rgb([CINZA; 3]));
        let mut mudar = Vec::with_capacity(n as usize);
        for j in 0..n {
            // depois do fim, o último quadro se repete
            let i = (inicio + j).min(total - 1);
            let ja = inicio + j < feitos;
            let quadro = ler_png(&obra.join(if ja { "pronto" } else { "original" }).join(numero(i)))?;
            let (inativo, reativo, muda) = match mascaras {
                _ if ja => (quadro.clone(), neutro.clone(), vec![false; (l * a) as usize]),
                Some(m) => {
                    let dura = mascara::alargar(&m.no_quadro(i), m.folga);
                    let mut fica = quadro.clone();
                    fica.pixels_mut().zip(&dura.px).filter(|(_, d)| **d).for_each(|(p, _)| *p = image::Rgb([CINZA; 3]));
                    (fica, neutro.clone(), dura.px)
                }
                None => (neutro.clone(), image::DynamicImage::ImageLuma8(imageops::grayscale(&quadro)).to_rgb8(), vec![true; (l * a) as usize]),
            };
            gravar_png(&obra.join("inativo").join(numero(j)), &inativo)?;
            gravar_png(&obra.join("reativo").join(numero(j)), &reativo)?;
            if mascaras.is_none() {
                gravar_png(&obra.join("base").join(numero(j)), &quadro)?;
            }
            mudar.push(muda);
        }
        let (forma, dados) = mascara::latente(&mudar, l as usize, a as usize);
        std::fs::write(obra.join("mascara.npy"), mascara::npy(&forma, &dados)).map_err(|e| interno(format!("não deu para gravar a máscara: {e}")))
    }

    /// Junta o trecho ao que já está pronto: o fundo volta do original, e a emenda passa de um trecho ao outro aos poucos.
    fn juntar(&self, obra: &Path, saiu: &[PathBuf], (inicio, n): (u32, u32), (feitos, total): (u32, u32), mascaras: Option<&Mascaras>) -> Result<u32, Falha> {
        let fim = (inicio + n).min(total);
        for i in inicio..fim {
            let mut novo = ler_png(&saiu[(i - inicio) as usize])?;
            if let Some(m) = mascaras {
                let mut original = ler_png(&obra.join("original").join(numero(i)))?;
                if novo.dimensions() != original.dimensions() {
                    return Err(interno("o programa devolveu quadros de outro tamanho"));
                }
                mascara::misturar(&mut original, &novo, &mascara::suave(&m.no_quadro(i), m.folga));
                novo = original;
            }
            let lugar = obra.join("pronto").join(numero(i));
            if i < feitos {
                let mut antes = ler_png(&lugar)?;
                let peso = (255 * (i - inicio + 1) / (feitos - inicio + 1)) as u8;
                let pesos = vec![peso; (antes.width() * antes.height()) as usize];
                mascara::misturar(&mut antes, &novo, &pesos);
                novo = antes;
            }
            gravar_png(&lugar, &novo)?;
        }
        Ok(fim)
    }

    // ─── quem é trocado ──────────────────────────────────────────────────────────────────────────

    /// Acha a pessoa no primeiro quadro e a segue até o fim. Também prepara a imagem de referência.
    fn mascarar(&self, t: &TarefaVideo, total: u32, ponto: Option<(f32, f32)>, parar: &dyn Fn() -> bool) -> Result<Mascaras, Falha> {
        let obra = self.pasta_da_tarefa(&t.id).join(OBRA);
        let (l, a) = (t.pedido.largura, t.pedido.altura);
        let exe = self.recortador(t, parar)?;
        let de = |i: u32| ler_png(&obra.join("original").join(numero(i)));
        let inteiro = Caixa { x: 0, y: 0, largura: l, altura: a };
        let mut quadros: Vec<u32> = (0..total).step_by(PASSO as usize).collect();
        if quadros.last() != Some(&(total - 1)) {
            quadros.push(total - 1);
        }
        let n = quadros.len();
        let mut p = Procura { quadros, vistas: Vec::with_capacity(n), refeito: vec![false; n] };

        // a referência vai no primeiro lote: o modelo é carregado uma vez só
        let imagem = ler_png(&self.pasta_da_tarefa(&t.id).join(t.entradas.first().map_or("", String::as_str)))?;
        let mut sem_fundo = None;
        for (k, lote) in std::iter::once(None).chain(p.quadros.iter().copied().map(Some)).collect::<Vec<_>>().chunks(LOTE).enumerate() {
            self.andar(&t.id, "procurando a pessoa", 0.03 + 0.12 * (k * LOTE) as f32 / (n + 1) as f32);
            let imgs = lote.iter().map(|i| i.map_or_else(|| Ok(imagem.clone()), de)).collect::<Result<Vec<_>, _>>()?;
            for ((i, img), corte) in lote.iter().zip(&imgs).zip(self.recortar(t, &exe, &imgs, parar)?) {
                match i {
                    None => sem_fundo = corte,
                    Some(_) => p.vistas.push(corte.and_then(|c| mascara::do_recorte(img, &c, inteiro, l, a))),
                }
            }
        }
        gravar_png(&obra.join("referencia.png"), &referencia(&imagem, sem_fundo.as_ref(), l, a))?;

        // de novo só num pedaço do quadro: com menos coisas à vista, o recorte costuma separar quem interessa
        let de_perto = |p: &mut Procura, k: usize, caixa: Caixa| -> Result<(), Falha> {
            let quais: Vec<usize> = (k..n).filter(|j| !p.refeito[*j]).take(LOTE).collect();
            let imgs = quais.iter().map(|j| de(p.quadros[*j]).map(|q| imageops::crop_imm(&q, caixa.x, caixa.y, caixa.largura, caixa.altura).to_image())).collect::<Result<Vec<_>, _>>()?;
            for ((j, img), corte) in quais.iter().zip(&imgs).zip(self.recortar(t, &exe, &imgs, parar)?) {
                p.refeito[*j] = true;
                if let Some(m) = corte.and_then(|c| mascara::do_recorte(img, &c, caixa, l, a)) {
                    p.vistas[*j] = Some(m);
                }
            }
            Ok(())
        };
        let achar = |p: &Procura| p.vistas[0].as_ref().and_then(|m| mascara::escolher(m, ponto));
        let mut primeira = achar(&p);
        if let (None, Some((x, y))) = (&primeira, ponto) {
            // um retângulo em pé em volta do ponto
            let (cl, ca) = ((l / 2).min(a / 2).max(64), (a * 4 / 5).max(64));
            let (cx, cy) = (((x * l as f32) as u32).saturating_sub(cl / 2).min(l - cl), ((y * a as f32) as u32).saturating_sub(ca / 2).min(a - ca));
            de_perto(&mut p, 0, Caixa { x: cx, y: cy, largura: cl, altura: ca })?;
            primeira = achar(&p);
        }
        let mut atual = primeira.ok_or_else(|| {
            sem_pessoa(if ponto.is_some() {
                "não achei uma pessoa separada do fundo neste ponto: escolha outro ponto, ou um trecho que comece com ela inteira e bem visível".into()
            } else {
                "não achei uma pessoa separada do fundo no começo do vídeo: clique nela, ou escolha outro trecho".into()
            })
        })?;
        let mut m = Mascaras { quadros: p.quadros.clone(), chaves: vec![atual.clone()], folga: folga(l, a) };
        let (mut perdidos, mut seguidos) = (0, 0);
        for k in 1..n {
            if parar() {
                return Err(cancelada());
            }
            self.andar(&t.id, "seguindo a pessoa", 0.15 + 0.03 * k as f32 / n as f32);
            let ver = |p: &Procura| p.vistas[k].as_ref().and_then(|v| mascara::seguir(&atual, v));
            let mut achada = ver(&p);
            if achada.is_none()
                && !p.refeito[k]
                && let Some(c) = atual.caixa()
            {
                de_perto(&mut p, k, c.com_folga(0.35, l, a))?;
                achada = ver(&p);
            }
            match achada {
                Some(x) => (atual, seguidos) = (x, 0),
                None => (perdidos, seguidos) = (perdidos + 1, seguidos + 1),
            }
            if seguidos >= 3 || perdidos * 4 > n {
                let s = f64::from(p.quadros[k]) / f64::from(t.pedido.fps) + f64::from(t.pedido.inicio_s);
                return Err(sem_pessoa(format!("perdi a pessoa por volta de {s:.1} s do vídeo (ela saiu da cena, foi coberta ou encostou em outra): escolha um trecho em que ela apareça o tempo todo")));
            }
            m.chaves.push(atual.clone());
        }
        Ok(m)
    }

    /// O programa que tira o fundo, conferido uma vez por tarefa (são centenas de MB). `None` = o comando de teste.
    fn recortador(&self, t: &TarefaVideo, parar: &dyn Fn() -> bool) -> Result<Option<PathBuf>, Falha> {
        if self.comando_de_teste() {
            return Ok(None);
        }
        self.andar(&t.id, "conferindo o programa de recorte", 0.03);
        let tresd = self.imagens.tresd.as_ref().ok_or_else(|| interno("o recorte de fundo não está disponível"))?;
        tresd.preparar_programa(parar).map(Some).map_err(|e| if parar() { cancelada() } else { interno(e) })
    }

    /// Tira o fundo de até 12 imagens com o BiRefNet, pelo trellis-cli (que para antes de fazer o 3D e não abre nenhum peso dele).
    fn recortar(&self, t: &TarefaVideo, exe: &Option<PathBuf>, imgs: &[RgbImage], parar: &dyn Fn() -> bool) -> Result<Vec<Option<RgbaImage>>, Falha> {
        let pasta = self.pasta_da_tarefa(&t.id);
        let lugar = pasta.join(OBRA).join("recorte");
        let _ = std::fs::remove_dir_all(&lugar);
        std::fs::create_dir_all(&lugar).map_err(|e| interno(format!("não deu para gravar em {}: {e}", lugar.display())))?;
        let mut cmd = match exe {
            Some(exe) => {
                let mut c = Command::new(exe);
                match crate::nivel::placas().into_iter().max_by_key(|p| p.vram_livre).filter(|p| p.vram_livre >= PLACA_DO_RECORTE) {
                    Some(p) => c.env("CUDA_DEVICE_ORDER", "PCI_BUS_ID").env("CUDA_VISIBLE_DEVICES", p.indice.to_string()).args(["--gpu", "0"]),
                    None => c.args(["--gpu", "-1"]),
                };
                c
            }
            None => {
                let comando = self.config_local().comando;
                let (programa, args) = comando.split_first().ok_or_else(|| interno("sem programa de recorte"))?;
                let mut c = Command::new(programa);
                c.args(args);
                c
            }
        };
        for (i, img) in imgs.iter().enumerate() {
            gravar_png(&lugar.join(format!("e-{i}.png")), img)?;
            cmd.args([if i == 0 { "--image" } else { "--view" }, &format!("obra/recorte/e-{i}.png")]);
        }
        cmd.current_dir(&pasta).args(["--output", "obra/recorte/saida.glb", "--models", MODELOS_DO_RECORTE, "--bg-only", "--birefnet"]);
        let log = seguir(cmd, &pasta.join("recorte.log"), parar, &mut |_| {})?;
        (0..imgs.len())
            .map(|i| {
                let nome = if i == 0 { "saida_cutout.png".into() } else { format!("saida_cutout_v{i}.png") };
                image::open(lugar.join(nome)).map(|c| Some(c.to_rgba8())).map_err(|_| explicar(&log, None))
            })
            .collect()
    }

    // ─── o arquivo ───────────────────────────────────────────────────────────────────────────────

    /// Grava o MP4, com a marca de IA, e a capa.
    fn fechar(&self, t: &TarefaVideo, quadros: &[PathBuf], som: Option<midia::Som>, marca: MarcaDeIa, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let pasta = self.pasta_da_tarefa(&t.id);
        let provisorio = pasta.join(OBRA).join("video.mp4");
        self.andar(&t.id, "gravando o vídeo", 0.97);
        let (mut capa, meio) = (None, quadros.len() / 2);
        let mut escritor: Option<EscritorMp4> = None;
        let mut som = som;
        for (i, p) in quadros.iter().enumerate() {
            if parar() {
                return Err(cancelada());
            }
            let img = ler_png(p)?;
            if escritor.is_none() {
                escritor = Some(EscritorMp4::criar(&provisorio, img.width(), img.height(), t.pedido.fps, som.take()).map_err(interno)?);
            }
            if let Some(e) = &mut escritor {
                e.quadro(img.as_raw()).map_err(interno)?;
            }
            if i == meio {
                capa = Some(img);
            }
        }
        let (Some(escritor), Some(capa)) = (escritor, capa) else { return Err(interno("o programa de vídeo não devolveu nenhum quadro")) };
        self.entregar(t, escritor, &capa, quadros.len() as u32, marca)
    }

    /// Termina o MP4 provisório e o põe no lugar, com a capa.
    fn entregar(&self, t: &TarefaVideo, escritor: EscritorMp4, capa: &RgbImage, quadros: u32, marca: MarcaDeIa) -> Result<(), Falha> {
        let pasta = self.pasta_da_tarefa(&t.id);
        let provisorio = pasta.join(OBRA).join("video.mp4");
        escritor.fechar(marca).map_err(interno)?;
        let disco = |e: String| interno(format!("não deu para gravar em {}: {e}", pasta.display()));
        capa.save(pasta.join("capa.jpg")).map_err(|e| disco(e.to_string()))?;
        std::fs::rename(&provisorio, pasta.join("video.mp4")).map_err(|e| disco(e.to_string()))?;
        self.mudar(&t.id, |t| {
            t.arquivos = ["video.mp4", "capa.jpg"].map(String::from).to_vec();
            t.quadros = quadros;
            // ao continuar, a duração do pedido é a do trecho que já existia
            t.pedido.duracao_s = (quadros - quadros_a_mais(&t.pedido)) as f32 / t.pedido.fps as f32;
        });
        Ok(())
    }

    pub(super) fn andar(&self, id: &str, etapa: &str, p: f32) {
        if self.tarefa(id).is_some_and(|t| t.etapa != etapa || p - t.progresso >= 0.01) {
            self.mudar(id, |t| {
                t.etapa = etapa.into();
                t.progresso = p.max(t.progresso);
            });
        }
    }
}

/// Da lista do RIFE ("[0 NVIDIA GeForce RTX 5090]  queueC=2[8]…", várias linhas por placa), o número da placa escolhida.
pub(super) fn placa_do_rife(lista: &str, placa: &str, vez: usize) -> Option<u32> {
    let mut v: Vec<u32> = lista.lines().filter_map(|l| l.trim().strip_prefix('[')?.split_once(']')?.0.split_once(' ')).filter(|(_, n)| n.trim() == placa).filter_map(|(i, _)| i.parse().ok()).collect();
    v.dedup();
    v.get(vez).copied()
}

/// O quanto a máscara passa da pessoa: quem entra pode ter mais cabelo ou roupa mais larga.
fn folga(l: u32, a: u32) -> usize {
    (l.max(a) as usize * 3 / 100).max(8)
}

fn ruim_no_video(m: String) -> Falha {
    Falha::nova(ex::CodigoErro::MidiaInvalida, m)
}

fn sem_pessoa(m: String) -> Falha {
    Falha::nova(ex::CodigoErro::MidiaInvalida, m).com_motivo("pessoa_nao_encontrada")
}

/// A pessoa nos quadros-chave.
pub(super) struct Mascaras {
    pub quadros: Vec<u32>,
    pub chaves: Vec<Mascara>,
    /// quantos pontos a máscara passa da pessoa
    pub folga: usize,
}

impl Mascaras {
    /// Entre dois quadros-chave, a pessoa está em algum lugar das duas máscaras juntas.
    pub fn no_quadro(&self, i: u32) -> Mascara {
        let k = self.quadros.partition_point(|q| *q <= i).saturating_sub(1);
        let mut m = self.chaves[k].clone();
        if self.quadros[k] != i
            && let Some(seguinte) = self.chaves.get(k + 1)
        {
            m.unir(seguinte);
        }
        m
    }
}
