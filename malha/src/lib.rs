//! Otimizar um modelo 3D para jogo. Ver docs/OTIMIZAR-3D.md.
//!
//! ```text
//! .glb ─ cena.rs ─► reduzir.rs (menos triângulos, textura reaberta) ─► assar.rs (o detalhe vai para a textura) ─► .glb
//!                          ▲                                                        │
//!                          └──────── comparar.rs: ficou parecido? ◄─────────────────┘
//! ```

use assar::assar;
use bvh::Bvh;
use cena::Cena;
use comparar::{Camera, Foto, Nota, angulos, comparar, desvio, fotografar};
use pintada::Pintada;
use reduzir::{Casca, abrir_textura};

pub mod assar;
pub mod bvh;
pub mod cena;
pub mod comparar;
pub mod conta;
pub mod pintada;
pub mod reduzir;
#[cfg(test)]
mod testes;

/// De que distância o objeto será visto: decide o tamanho na tela em que se compara e o da textura.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Uso {
    /// na mão, ou a câmera colada
    Perto,
    #[default]
    Normal,
    /// muitos, ao fundo
    Longe,
}

impl Uso {
    pub fn nome(self) -> &'static str {
        match self {
            Uso::Perto => "perto",
            Uso::Normal => "normal",
            Uso::Longe => "longe",
        }
    }

    /// Quantos pontos da tela o maior lado do objeto ocupa.
    pub fn tela(self) -> usize {
        match self {
            Uso::Perto => FOTO,
            Uso::Normal => 480,
            Uso::Longe => 120,
        }
    }

    pub fn textura(self) -> usize {
        match self {
            Uso::Perto => 2048,
            Uso::Normal => 1024,
            Uso::Longe => 512,
        }
    }
}

/// A foto da original, da qual saem as menores.
const FOTO: usize = 960;
/// Quinas mais fechadas que isto continuam vivas.
const QUINA: f32 = 30.0;
const MINIMO: usize = 60;
/// Acima disto a peça já não é leve para jogo, e abri-la na textura leva minutos.
pub const MAXIMO: usize = 60_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tamanho {
    pub triangulos: usize,
    pub vertices: usize,
    /// o maior lado das texturas
    pub textura: usize,
}

pub struct Otimizado {
    pub glb: Vec<u8>,
    pub antes: Tamanho,
    pub depois: Tamanho,
    pub nota: Nota,
    /// a semelhança pedida foi alcançada
    pub alcancou: bool,
}

/// A menor malha cuja imagem fica `semelhanca` (0 a 1) igual à original, no uso pedido. `andar` recebe de 0 a 1.
pub fn otimizar(glb: &[u8], uso: Uso, semelhanca: f32, andar: &mut dyn FnMut(f32, &str), parar: &(dyn Fn() -> bool + Sync)) -> Result<Otimizado, String> {
    let seguir = || if parar() { Err("cancelada".to_string()) } else { Ok(()) };
    andar(0.0, "lendo o modelo");
    let cena = Cena::ler(glb)?;
    let alta = Pintada::nova(&cena);
    let casca = Casca::da_cena(&cena);
    let total = casca.faces.len();
    if total < MINIMO * 2 {
        return Err(format!("este modelo só tem {total} triângulos: já está leve"));
    }
    let arvore = Bvh::nova(&cena.pos, &cena.faces);
    let grande = Camera::de(cena.caixa(), FOTO);
    let cam = Camera { tamanho: uso.tela(), ..grande };
    let mut fotos: Vec<Foto> = Vec::new();
    for d in angulos() {
        seguir()?;
        andar(0.02 + 0.1 * fotos.len() as f32 / 26.0, "fotografando a original");
        fotos.push(fotografar(&alta, &grande, d, true).menor(FOTO / cam.tamanho));
    }
    // a textura não passa da original; sem nenhuma (cor por vértice), vale a do uso
    let lado = match alta.maior_textura() {
        0 => uso.textura(),
        n => uso.textura().min(n.next_power_of_two()).max(256),
    };

    struct Tentativa {
        cena: Cena,
        oclusao: bool,
        nota: Nota,
    }
    let tentar = |alvo: usize, salto: usize| -> Result<Tentativa, String> {
        seguir()?;
        let c = casca.reduzir(alvo);
        if c.faces.is_empty() {
            return Err("a malha sumiu na redução: o modelo tem só pedaços soltos muito pequenos".into());
        }
        let (pior, _) = desvio(&casca.pos, &arvore, &c.pos, &Bvh::nova(&c.pos, &c.faces), c.faces.len());
        seguir()?;
        let mut b = abrir_textura(&c, QUINA)?;
        let oclusao = assar(&alta, &arvore, &mut b, lado, (pior * 2.0).max(cam.maior * 0.005), parar)?;
        seguir()?;
        let (imagem, contorno) = comparar(&fotos, &Pintada::nova(&b), &cam, salto);
        Ok(Tentativa { cena: b, oclusao, nota: Nota { imagem, contorno, desvio: pior / cam.maior } })
    };

    // procura, em passos de proporção, a passagem entre "não parece" e "parece"; com menos ângulos, para ir rápido
    const PASSO: f32 = 2.5;
    let teto = (total * 3 / 4).min(MAXIMO);
    let mut alvo = (total / 40).clamp(MINIMO, 6_000).min(teto);
    let (mut baixo, mut alto): (Option<usize>, Option<usize>) = (None, None);
    let mut feitas = 0;
    loop {
        // são umas 7 tentativas; o andamento nunca chega ao fim antes da hora
        andar(0.12 + 0.68 * (1.0 - 0.75f32.powi(feitas)), &format!("testando {} triângulos", milhar(alvo)));
        feitas += 1;
        let t = tentar(alvo, 3)?;
        if t.nota.imagem >= semelhanca { alto = Some(alvo) } else { baixo = Some(alvo) }
        alvo = match (baixo, alto) {
            (None, Some(a)) if a <= MINIMO => break,
            (None, Some(a)) => ((a as f32 / PASSO) as usize).max(MINIMO),
            (Some(b), None) if b >= teto => break,
            (Some(b), None) => ((b as f32 * PASSO) as usize).min(teto),
            // a redução nem sempre melhora a cada passo: a passagem pode já ter ficado para trás
            (Some(b), Some(a)) if a <= b || a as f32 / (b as f32) < 1.15 => break,
            (Some(b), Some(a)) => ((a as f32 * b as f32).sqrt()) as usize,
            (None, None) => break,
        };
    }
    // agora com todos os ângulos; se reprovar, sobe cada vez mais, até o teto
    let mut alvo = alto.unwrap_or(teto);
    let mut t;
    let mut vez = 0;
    loop {
        andar(0.82 + 0.03 * vez.min(4) as f32, "conferindo de todos os ângulos");
        t = tentar(alvo, 1)?;
        vez += 1;
        if t.nota.imagem >= semelhanca || alvo >= teto {
            break;
        }
        alvo = ((alvo as f32 * 1.2f32.powi(vez)) as usize).min(teto);
    }
    andar(0.97, "gravando");
    let png = t.cena.imagens.iter().map(gravar_png).collect::<Result<Vec<_>, _>>()?;
    Ok(Otimizado {
        glb: t.cena.gravar(&png, t.oclusao),
        antes: Tamanho { triangulos: cena.faces.len(), vertices: cena.pos.len(), textura: alta.maior_textura() },
        depois: Tamanho { triangulos: t.cena.faces.len(), vertices: t.cena.pos.len(), textura: lado },
        alcancou: t.nota.imagem >= semelhanca,
        nota: t.nota,
    })
}

fn gravar_png(im: &cena::Imagem) -> Result<Vec<u8>, String> {
    // sem o canal de transparência, que é sempre cheio
    let rgb: Vec<u8> = im.px.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut s = std::io::Cursor::new(Vec::new());
    image::write_buffer_with_format(&mut s, &rgb, im.largura as u32, im.altura as u32, image::ExtendedColorType::Rgb8, image::ImageFormat::Png)
        .map_err(|e| format!("não deu para gravar a textura: {e}"))?;
    Ok(s.into_inner())
}

/// 12345 → "12.345"
fn milhar(n: usize) -> String {
    let s = n.to_string();
    s.as_bytes().rchunks(3).rev().map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join(".")
}
