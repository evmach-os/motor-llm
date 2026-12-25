//! Um motor de voz FALSO para os testes: "fala" um tom, no ritmo que o teste pedir. Nunca é encaixado pelo motor.

use super::{Fala, MotorDeVoz, Pedaco};
use crate::nivel::Uso;
use crate::saida::Falha;
use protocolo::externo as ex;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

pub struct MotorFalso {
    pub nome: &'static str,
    pub pronto: AtomicBool,
    pub pedacos: usize,
    pub pausa: Duration,
    /// falha depois de entregar tantos pedaços
    pub falha_em: Option<usize>,
    pub chamadas: AtomicUsize,
    pub entregues: AtomicUsize,
    pub uso: Uso,
    /// (texto, emoção, intensidade, quantas referências)
    pub recebidos: Mutex<Vec<(String, &'static str, f32, usize)>>,
}

impl MotorFalso {
    pub fn novo(nome: &'static str) -> Self {
        Self {
            nome,
            pronto: AtomicBool::new(true),
            pedacos: 4,
            pausa: Duration::ZERO,
            falha_em: None,
            chamadas: AtomicUsize::new(0),
            entregues: AtomicUsize::new(0),
            uso: Uso { vram: 0, ram: 1 << 20, medido: true },
            recebidos: Mutex::default(),
        }
    }
}

impl MotorDeVoz for MotorFalso {
    fn nome(&self) -> &str {
        self.nome
    }

    fn descricao(&self) -> &str {
        "motor falso, só para testes"
    }

    fn pronto(&self) -> Result<(), String> {
        if self.pronto.load(Ordering::Relaxed) { Ok(()) } else { Err("não foi baixado".into()) }
    }

    fn emocoes(&self) -> bool {
        true
    }

    fn uso(&self) -> Uso {
        self.uso
    }

    fn dispositivo(&self) -> String {
        "cpu".into()
    }

    fn carregado(&self) -> bool {
        false
    }

    fn falar(&self, f: &Fala, cancelado: &dyn Fn() -> bool, entregar: &mut dyn FnMut(Pedaco)) -> Result<(), Falha> {
        self.chamadas.fetch_add(1, Ordering::Relaxed);
        self.recebidos.lock().unwrap().push((f.texto.into(), f.emocao.nome(), f.intensidade, f.referencias.len()));
        for i in 0..self.pedacos {
            if self.falha_em == Some(i) {
                return Err(Falha::nova(ex::CodigoErro::Interno, "o motor falso falhou"));
            }
            if cancelado() {
                return Err(Falha::nova(ex::CodigoErro::Cancelado, "cancelada"));
            }
            entregar(Pedaco { taxa_hz: 16_000, pcm: vec![i as u8 + 1; 3200] });
            self.entregues.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(self.pausa);
        }
        Ok(())
    }
}
