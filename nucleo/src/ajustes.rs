//! Os ajustes dos modelos que não são de texto (tela Modelos): pré-carregar ao abrir o app e onde ficar carregado. E o que
//! é igual ao carregar cada um. Ficam em `Config::outros`, com a chave `funcao:id`.

use crate::Nucleo;
use crate::imagens::Imagens;
use crate::saida::Falha;
use crate::video::Video;
use protocolo::externo as ex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Onde um modelo de imagem ou vídeo fica enquanto está carregado.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fica {
    /// na placa, se couber com folga para gerar; senão, na RAM
    #[default]
    Auto,
    Vram,
    Ram,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AjusteModelo {
    /// carrega ao abrir o app e não sai por ficar parado
    pub pre_carregar: bool,
    /// só imagem e vídeo
    pub fica: Fica,
}

pub fn chave(funcao: &str, id: &str) -> String {
    format!("{funcao}:{id}")
}

/// As funções que dividem a mesma vaga na memória: só um modelo delas fica carregado.
fn mesma_vaga(funcao: &str) -> &'static [&'static str] {
    match funcao {
        "imagem" | "video" => &["imagem", "video"],
        "voz" => &["voz"],
        "transcricao" => &["transcricao"],
        _ => &[],
    }
}

fn invalido(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::PedidoInvalido, m)
}

impl Nucleo {
    fn conferir_ajuste(&self, funcao: &str, id: &str, a: &AjusteModelo) -> Result<(), Falha> {
        let b = self.baixavel(funcao, id)?;
        let fica = match funcao {
            "voz" | "transcricao" => true,
            "imagem" => crate::imagens::modelos::achar(id).is_some_and(Imagens::da_para_carregar),
            "video" => crate::video::modelos::achar(id).is_some_and(Video::da_para_carregar),
            _ => false,
        };
        if !fica {
            return Err(invalido(format!("o {} não fica na memória: o programa dele abre e fecha a cada pedido", b.nome)));
        }
        let escolhe = match funcao {
            "imagem" => true,
            "video" => crate::video::modelos::achar(id).is_some_and(Video::escolhe_onde_fica),
            _ => false,
        };
        if a.fica != Fica::Auto && !escolhe {
            return Err(invalido(format!("o {} fica sempre no mesmo lugar", b.nome)));
        }
        Ok(())
    }

    /// Grava os ajustes de um modelo. Só um da mesma vaga pode ser pré-carregado: marcar este desmarca o outro. Se ele está
    /// carregado noutro lugar e parado, é lido de novo (bloqueia).
    pub fn ajustar_modelo(&self, funcao: &str, id: &str, novo: AjusteModelo) -> Result<(), Falha> {
        self.conferir_ajuste(funcao, id, &novo)?;
        let este = chave(funcao, id);
        let antes = {
            let _um_por_vez = self.trocando_config.lock().unwrap();
            let mut c = self.config();
            let antes = c.outros.get(&este).copied().unwrap_or_default();
            if novo.pre_carregar {
                for (k, a) in &mut c.outros {
                    if k.split_once(':').is_some_and(|(f, _)| mesma_vaga(funcao).contains(&f)) {
                        a.pre_carregar = false;
                    }
                }
            }
            c.outros.insert(este, novo);
            c.outros.retain(|_, a| *a != AjusteModelo::default());
            self.alterar_config(c).map_err(invalido)?;
            antes
        };
        let r = self.comp.imagens.residente();
        if antes.fica != novo.fica && r.tem(funcao, id) && r.soltar_se_parado() {
            self.carregar_modelo(funcao, id, &|| false)?;
        }
        Ok(())
    }

    /// Esquece os ajustes de um modelo removido.
    pub(crate) fn esquecer_ajuste(&self, funcao: &str, id: &str) -> Result<(), String> {
        let _um_por_vez = self.trocando_config.lock().unwrap();
        let mut c = self.config();
        if c.outros.remove(&chave(funcao, id)).is_none() {
            return Ok(());
        }
        self.alterar_config(c)
    }

    /// Leva os ajustes a quem os usa.
    pub(crate) fn aplicar_ajustes(&self) {
        let outros = self.config().outros;
        let fixo = |funcao: &str, id: &str| outros.get(&chave(funcao, id)).is_some_and(|a| a.pre_carregar);
        self.comp.voz.locais().iter().for_each(|m| m.fixar(fixo("voz", crate::voz::MotorDeVoz::nome(m.as_ref()))));
        self.comp.fala.fixar(outros.iter().filter(|(_, a)| a.pre_carregar).find_map(|(k, _)| k.strip_prefix("transcricao:")).unwrap_or_default());
        self.comp.imagens.residente().ajustar(outros);
    }

    /// Deixa um modelo na memória, sem gerar nada (bloqueia).
    pub fn carregar_modelo(&self, funcao: &str, id: &str, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let c = &self.comp;
        match funcao {
            "imagem" if c.video.gerando() => Err(invalido("há um vídeo sendo gerado: espere terminar ou cancele")),
            "imagem" => c.imagens.carregar(id, parar),
            "video" => c.video.carregar(id, parar),
            "voz" => c.voz.carregar(id),
            "transcricao" => c.fala.carregar(id),
            _ => Err(invalido("esta função não tem modelo que fique carregado")),
        }
    }

    /// Ao abrir o app: os marcados, um de cada vez, depois dos de texto (a conta da memória de um precisa ver o outro).
    pub(crate) fn pre_carregar_outros(self: &Arc<Self>, textos: Vec<tokio::sync::oneshot::Receiver<Result<(), Falha>>>) {
        let lista: Vec<String> = self.config().outros.into_iter().filter(|(_, a)| a.pre_carregar).map(|(k, _)| k).collect();
        if lista.is_empty() {
            return;
        }
        let fraco = Arc::downgrade(self);
        let _ = std::thread::Builder::new().name("pré-carga".into()).spawn(move || {
            for t in textos {
                let _ = t.blocking_recv();
            }
            for k in lista {
                let Some(n) = fraco.upgrade() else { return };
                let Some((funcao, id)) = k.split_once(':') else { continue };
                if let Err(f) = n.carregar_modelo(funcao, id, &|| false) {
                    n.avisos.lock().unwrap().push(format!("{id} não foi pré-carregado: {}", f.mensagem));
                }
            }
        });
    }
}
