//! As imagens dos últimos pedidos, para a Depuração mostrar (miniatura que amplia). Só na memória, só as mais
//! recentes: nada disto vai para o disco nem para o registro, que leva apenas o identificador.

use crate::multimodal::Midia;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

const MAX: usize = 64;
/// O lado maior da cópia guardada: dá para ampliar na tela sem segurar a imagem inteira.
const LADO: u32 = 1024;

#[derive(Default)]
pub struct Miniaturas(Mutex<VecDeque<(u64, Arc<Vec<u8>>)>>);

impl Miniaturas {
    /// Codifica noutra thread: o pedido não espera.
    pub fn guardar(self: &Arc<Self>, imagens: Vec<Arc<Midia>>) {
        if imagens.is_empty() {
            return;
        }
        let eu = self.clone();
        let _ = std::thread::Builder::new().name("miniaturas".into()).spawn(move || {
            for m in imagens {
                if eu.abrir(m.hash).is_some() {
                    continue;
                }
                let Some(img) = image::RgbImage::from_raw(m.largura, m.altura, m.rgb.clone()) else { continue };
                let maior = m.largura.max(m.altura);
                let img = if maior > LADO {
                    let lado = |v: u32| ((u64::from(v) * u64::from(LADO) / u64::from(maior)) as u32).max(1);
                    image::imageops::resize(&img, lado(m.largura), lado(m.altura), image::imageops::FilterType::Triangle)
                } else {
                    img
                };
                let mut jpeg = Vec::new();
                if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85).encode_image(&img).is_err() {
                    continue;
                }
                let mut g = eu.0.lock().unwrap();
                g.push_back((m.hash, Arc::new(jpeg)));
                if g.len() > MAX {
                    g.pop_front();
                }
            }
        });
    }

    pub fn abrir(&self, hash: u64) -> Option<Arc<Vec<u8>>> {
        self.0.lock().unwrap().iter().find(|(h, _)| *h == hash).map(|(_, j)| j.clone())
    }

    pub fn limpar(&self) {
        self.0.lock().unwrap().clear();
    }
}
