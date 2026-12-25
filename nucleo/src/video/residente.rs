//! O vídeo no modelo que ficou carregado (`imagens/residente.rs`): os mesmos pedidos que o `sd-cli` recebe, e os quadros nos
//! mesmos arquivos que ele deixaria.

use super::gerar::{OBRA, gravar_png, numero, roteiro_em};
use super::processo::interno;
use super::*;
use crate::imagens::residente::{Andado, FOLGA_VIDEO, MODELOS, Pesos, de_base64, em_base64};
use image::AnimationDecoder;

/// Da pasta em que o programa roda (`dados\imagens\residente`) para as tarefas de vídeo.
const TAREFAS: &str = "../../video/tarefas";

/// O que pedir ao modelo.
pub(super) enum Pedir<'a> {
    /// de um texto ou de imagens: a tarefa (ou a parte dela)
    Direto(&'a TarefaVideo),
    /// de um vídeo, pelo roteiro, com quantos quadros
    Roteiro(u32),
}

/// Os que só mudam um vídeo rodam por roteiro.
fn por_roteiro(m: &ModeloVideo) -> bool {
    m.modos.iter().all(|x| matches!(x, Modo::Editar | Modo::TrocarPessoa))
}

/// Lê as partes do modelo como o roteiro de edição lê: iguais, ele as reaproveita.
pub(super) fn aquecer(m: &ModeloVideo) -> String {
    let c = |opcao: &str| json!(crate::cadastro::argumento(MODELOS, m.arquivo(opcao)));
    let texto = c("--t5xxl");
    format!(
        "fn main() {{\n    modelo = load_dit({}, family = \"wan2\", params_backend = \"cpu\")\n    texto = load_text_encoder({texto}, family = \"wan2\", params_backend = \"cpu\", t5_path = {texto})\n    vae = load_vae({}, family = \"wan2\", params_backend = \"cpu\")\n    return {{pronto = tensor::arange(0, 1)}}\n}}\n",
        c("--diffusion-model"),
        c("--vae")
    )
}

/// O mesmo que `argumentos` diz ao `sd-cli`; os `extras` do modelo já foram ditos ao abrir.
pub(super) fn corpo(t: &TarefaVideo, m: &ModeloVideo, entradas: &[Vec<u8>]) -> Value {
    let q = &t.pedido;
    let mut v = json!({
        "prompt": q.positivo, "width": q.largura, "height": q.altura, "seed": q.semente.unwrap_or(1), "video_frames": t.quadros, "fps": q.fps,
        // a 100, a única perda é a cor em meia resolução, que o MP4 do fim também tem
        "output_format": "webp", "output_compression": 100,
        "vae_tiling_params": { "enabled": true, "tile_size_w": 256, "tile_size_h": 256 },
        "sample_params": { "sample_steps": q.passos, "guidance": { "txt_cfg": q.guia } },
    });
    if m.negativo {
        v["negative_prompt"] = json!(if q.negativo.trim().is_empty() { modelos::NEGATIVO_WAN } else { &q.negativo });
    }
    if q.modo == Modo::Imagem {
        for (campo, b) in ["init_image", "end_image"].iter().zip(entradas) {
            v[*campo] = json!(em_base64(b));
        }
    }
    v
}

fn andamento(x: &Andado) -> (String, f32) {
    match x.etapa {
        "sampling" => match x.passo {
            Some((p, de)) if de > 0 => (format!("gerando · passo {p} de {de}"), 0.12 + 0.76 * (p as f32 / de as f32).min(1.0)),
            _ => ("gerando".into(), 0.12),
        },
        "vae_decode" | "encoding" => ("montando os quadros".into(), 0.88),
        _ => ("lendo o pedido".into(), 0.02),
    }
}

/// Grava os quadros de um WebP animado, um PNG por quadro.
fn separar(webp: &[u8], para: &Path) -> Result<(), Falha> {
    let ruim = |e: image::ImageError| interno(format!("os quadros do modelo carregado não abrem: {e}"));
    let d = image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(webp)).map_err(ruim)?;
    for (i, q) in d.into_frames().enumerate() {
        let img = image::DynamicImage::ImageRgba8(q.map_err(ruim)?.into_buffer()).to_rgb8();
        gravar_png(&para.join(numero(i as u32)), &img)?;
    }
    Ok(())
}

impl Video {
    /// O RIFE não fica: ele abre em menos de um segundo.
    pub fn da_para_carregar(m: &ModeloVideo) -> bool {
        !m.aumenta()
    }

    /// Os que rodam por roteiro ficam sempre na RAM.
    pub fn escolhe_onde_fica(m: &ModeloVideo) -> bool {
        Self::da_para_carregar(m) && !por_roteiro(m)
    }

    /// Lê o modelo e o deixa na memória.
    pub fn carregar(&self, id: &str, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let m = modelos::achar(id).ok_or_else(|| invalido("modelo de vídeo desconhecido"))?;
        if !Self::da_para_carregar(m) {
            return Err(invalido(format!("o {} não fica na memória: ele abre na hora", m.nome)));
        }
        if !self.imagens.comando_de_teste() && !self.modelo_baixado(m) {
            return Err(invalido(format!("o {} não foi baixado", m.nome)));
        }
        if self.gerando() {
            return Err(invalido("há um vídeo sendo gerado: espere terminar ou cancele"));
        }
        let mut extras = m.extras.to_vec();
        extras.extend(["--vae-tiling", "--vae-tile-size", "256x256"]);
        let p = Pesos {
            funcao: "video",
            id: m.id,
            nome: m.nome,
            pecas: m.pecas.iter().map(|(opcao, a)| (*opcao, a.nome, a.bytes)).collect(),
            extras: if por_roteiro(m) { &[] } else { &extras },
            folga: FOLGA_VIDEO,
            aquecer: por_roteiro(m).then(|| aquecer(m)),
            pasta: Some(TAREFAS),
        };
        // o programa só aceita pastas que existem
        std::fs::create_dir_all(self.pasta.join("tarefas")).map_err(|e| interno(format!("disco: {e}")))?;
        self.imagens.carregar_pesos(p, || Self::escolher_placa(m), parar)
    }

    /// Faz os quadros no modelo carregado, em `obra\saida`. `false` = use o `sd-cli`.
    pub(super) fn no_residente(&self, t: &TarefaVideo, m: &ModeloVideo, o_que: &Pedir, (de, ate): (f32, f32), nome: &str, parar: &dyn Fn() -> bool) -> Result<bool, Falha> {
        let pasta = self.pasta_da_tarefa(&t.id);
        let saida = pasta.join(OBRA).join("saida");
        let feito = self.imagens.residente().usar("video", m.id, |a| {
            let mut ver = |x: Andado| {
                let (etapa, p) = andamento(&x);
                self.andar(&t.id, &format!("{nome}{etapa}"), de + (ate - de) * p);
            };
            match o_que {
                Pedir::Direto(parte) => {
                    let entradas = parte.entradas.iter().map(|e| std::fs::read(pasta.join(e))).collect::<Result<Vec<_>, _>>().map_err(|e| interno(format!("não deu para ler a imagem de entrada: {e}")))?;
                    let r = a.pedir("/sdcpp/v1/vid_gen", &corpo(parte, m, &entradas), parar, &mut ver)?;
                    separar(&de_base64(&r["b64_json"])?, &saida)
                }
                Pedir::Roteiro(n) => {
                    let r = roteiro_em(t, m, *n, MODELOS, &format!("{TAREFAS}/{}/{OBRA}", t.id));
                    a.pedir("/sdcpp/v1/dgl/jobs", &json!({ "source": r }), parar, &mut ver).map(drop)
                }
            }
        });
        if feito.is_none() {
            // uma tentativa pela metade não pode se misturar com a do sd-cli
            for p in std::fs::read_dir(&saida).into_iter().flatten().flatten() {
                let _ = std::fs::remove_file(p.path());
            }
        }
        feito.map_or(Ok(false), |r| r.map(|()| true))
    }
}
