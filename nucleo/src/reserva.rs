//! A reserva de memória de um jogo ou programa (rpc `Reservar`): enquanto o fluxo dele estiver aberto, o motor não ocupa o que
//! foi pedido e tira da memória o que é dele, do mais parado ao mais ocupado. Quem está no meio de um pedido termina antes.
//!
//! A conta do que falta (o jogo vai ocupando o que reservou) mora em `nivel`; aqui fica só quem sai, e quando.

use crate::Nucleo;
use crate::config::Residencia;
use crate::instancia::{Instancia, Tarefa};
use crate::nivel::{self, Arrendamento};
use crate::saida::Falha;
use crate::sistema::{self, humano};
use protocolo::externo as ex;
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;
use tonic::Status;

/// Enquanto falta memória, confere a cada tanto; depois, só para manter.
const APERTADO: Duration = Duration::from_millis(250);
const FOLGADO: Duration = Duration::from_secs(1);
/// Uma mudança menor que isto na memória livre não vale uma mensagem.
const DEGRAU: u64 = 64 << 20;

/// Um pedido já conferido.
#[derive(Clone, Debug)]
pub struct Reserva {
    pub cliente: String,
    pub placa: Option<u32>,
    pub vram: u64,
    pub ram: u64,
}

/// A placa pedida pelo nome (sem diferenciar maiúsculas); vazio = a `primeira`.
fn achar_placa(nome: &str, placas: &[sistema::Placa], primeira: Option<u32>) -> Result<u32, Falha> {
    let achada = if nome.trim().is_empty() {
        placas.iter().find(|p| Some(p.indice) == primeira).or(placas.first())
    } else {
        placas.iter().find(|p| p.nome.eq_ignore_ascii_case(nome.trim()))
    };
    achada.map(|p| p.indice).ok_or_else(|| {
        let ha: Vec<&str> = placas.iter().map(|p| p.nome.as_str()).collect();
        let frase = if ha.is_empty() {
            "o motor não enxerga nenhuma placa NVIDIA nesta máquina: reserve só RAM".into()
        } else {
            format!("a placa \"{nome}\" não existe nesta máquina (há {})", ha.join(", "))
        };
        Falha::nova(ex::CodigoErro::PedidoInvalido, frase).com_motivo("sem_placa")
    })
}

impl Nucleo {
    pub fn conferir_reserva(&self, r: &ex::PedidoReserva) -> Result<Reserva, Falha> {
        let ruim = |m: String| Falha::nova(ex::CodigoErro::PedidoInvalido, m);
        let cliente = r.cliente.trim();
        if cliente.is_empty() {
            return Err(ruim("diga o nome do programa que está reservando".into()));
        }
        if r.bytes_vram == 0 && r.bytes_ram == 0 {
            return Err(ruim("diga quanta memória reservar: da placa, da RAM ou das duas".into()));
        }
        let placas = sistema::placas();
        let cfg = self.config();
        let primeira = cfg.modelo(&self.comp.modelo_padrao()).dispositivo.strip_prefix("gpu:").and_then(|n| n.parse().ok());
        let placa = if r.bytes_vram > 0 { Some(achar_placa(&r.placa, &placas, primeira)?) } else { None };
        let grande = |o_que: &str, pedido: u64, total: u64| {
            Falha::nova(
                ex::CodigoErro::SemMemoria,
                format!("não dá para reservar {} {o_que}: a máquina tem {}", humano(pedido), humano(total)),
            )
            .com_motivo("sem_memoria")
        };
        if let Some(p) = placas.iter().find(|p| Some(p.indice) == placa)
            && r.bytes_vram > p.vram_total
        {
            return Err(grande("de VRAM", r.bytes_vram, p.vram_total));
        }
        let ram = sistema::memoria().total;
        if ram > 0 && r.bytes_ram > ram {
            return Err(grande("de RAM", r.bytes_ram, ram));
        }
        Ok(Reserva { cliente: cliente.chars().take(80).collect(), placa, vram: r.bytes_vram, ram: r.bytes_ram })
    }

    /// Reserva e acompanha até `tx` fechar; ao sair, solta na hora.
    pub async fn reservar(self: Arc<Self>, r: Reserva, tx: UnboundedSender<Result<ex::EstadoReserva, Status>>) {
        let (a, q) = (Arc::new(AtomicBool::new(false)), r.clone());
        let Ok(guarda) = tokio::task::spawn_blocking(move || Arrendamento::novo(&q.cliente, q.placa, q.vram, q.ram)).await else { return };
        let guarda = Arc::new(guarda);
        self.comp
            .registro
            .publicar(json!({ "tipo": "reserva", "acao": "aberta", "cliente": r.cliente, "placa": r.placa, "vram": r.vram, "ram": r.ram }));
        let mut antes: Option<ex::EstadoReserva> = None;
        loop {
            let (n, q, g, saindo) = (self.clone(), r.clone(), guarda.clone(), a.clone());
            let passo = tokio::task::spawn_blocking(move || {
                let e = n.passo_da_reserva(&q, &saindo);
                g.anotar(e.atendida, &e.esperando);
                e
            });
            let Ok(e) = passo.await else { break };
            let longe = |a: u64, b: u64| a.abs_diff(b) >= DEGRAU;
            let mudou = antes.as_ref().is_none_or(|x| {
                x.atendida != e.atendida
                    || x.esperando != e.esperando
                    || longe(x.vram_livre, e.vram_livre)
                    || longe(x.ram_livre, e.ram_livre)
            });
            let espera = if e.atendida { FOLGADO } else { APERTADO };
            if mudou {
                if tx.send(Ok(e.clone())).is_err() {
                    break;
                }
                antes = Some(e);
            }
            tokio::select! {
                _ = tx.closed() => break,
                _ = tokio::time::sleep(espera) => {}
            }
        }
        drop(guarda);
        self.comp.registro.publicar(json!({ "tipo": "reserva", "acao": "solta", "cliente": r.cliente }));
        // os modelos que saíram voltam para a placa no próximo pedido (`fica_na_ram` confere de tempos em tempos)
        self.atualizar_niveis();
    }

    /// Mede e, se falta, tira UMA coisa do motor da memória. `saindo`: uma saída longa já está em andamento.
    fn passo_da_reserva(&self, r: &Reserva, saindo: &Arc<AtomicBool>) -> ex::EstadoReserva {
        let vram_livre = sistema::placas().iter().find(|p| Some(p.indice) == r.placa).map_or(0, |p| p.vram_livre);
        let ram_livre = sistema::memoria().livre;
        // o que o jogo já ocupou não falta mais
        let falta_vram = r.placa.map_or(0, |i| nivel::resta_vram(i).saturating_sub(vram_livre));
        let falta_ram = if ram_livre == 0 { 0 } else { nivel::resta_ram().saturating_sub(ram_livre) };
        let esperando = if falta_vram == 0 && falta_ram == 0 {
            String::new()
        } else {
            self.liberar(r.placa, falta_vram, falta_ram, saindo).unwrap_or_else(|| {
                let falta =
                    if falta_vram > 0 { format!("{} de VRAM", humano(falta_vram)) } else { format!("{} de RAM", humano(falta_ram)) };
                format!("outros programas ocupam a memória: faltam {falta}")
            })
        };
        ex::EstadoReserva { atendida: esperando.is_empty(), vram_livre, ram_livre, esperando }
    }

    /// O próximo a sair, do parado ao ocupado; devolve por quem se espera. `None` = o motor não tem mais nada ali.
    fn liberar(&self, placa: Option<u32>, falta_vram: u64, falta_ram: u64, saindo: &Arc<AtomicBool>) -> Option<String> {
        let dispositivo = placa.map(|i| format!("gpu:{i}")).unwrap_or_default();
        let ocupa = |i: &Instancia| {
            let x = i.info();
            let na_placa = falta_vram > 0 && i.dispositivo == dispositivo && x.situacao == ex::Situacao::NaVram;
            let na_ram = falta_ram > 0 && matches!(x.situacao, ex::Situacao::NaRam | ex::Situacao::NaVram);
            !i.online && (na_placa || na_ram)
        };
        let ocupada = |i: &Instancia| i.ocupada.load(Ordering::Relaxed) || i.na_fila() > 0;
        let mut textos: Vec<Arc<Instancia>> = self.instancias.lock().unwrap().iter().filter(|i| ocupa(i)).cloned().collect();
        // parado antes de ocupado; entre iguais, o que devolve mais
        textos.sort_by_key(|i| (ocupada(i), std::cmp::Reverse(i.info().bytes_vram + i.info().bytes_ram)));
        let parado = textos.first().filter(|i| !ocupada(i)).cloned();
        if let Some(i) = parado {
            if !saindo.swap(true, Ordering::SeqCst) {
                self.mandar_sair(&i, falta_ram > 0, saindo.clone());
            }
            return Some(format!("tirando o {} da memória", i.modelo));
        }
        if falta_ram > 0 && self.comp.fala.carregado().ram > 0 && self.comp.fala.soltar_se_parado() {
            return Some("tirando a transcrição da memória".into());
        }
        // a voz ocupa a placa e a RAM
        for v in self.comp.voz.locais().iter().filter(|v| crate::voz::MotorDeVoz::carregado(v.as_ref())) {
            if falta_ram > 0 || crate::voz::MotorDeVoz::dispositivo(v.as_ref()) == dispositivo {
                return Some(if v.soltar_se_parado() {
                    "tirando a voz da memória".into()
                } else {
                    "esperando a voz terminar a fala".into()
                });
            }
        }
        if crate::nivel::soltar_parados() {
            return Some("tirando o modelo de imagem ou vídeo da memória".into());
        }
        if let Some(i) = textos.first() {
            if !saindo.swap(true, Ordering::SeqCst) {
                self.mandar_sair(i, falta_ram > 0, saindo.clone());
            }
            return Some(format!("esperando o {} terminar o pedido", i.modelo));
        }
        if self.comp.fala.carregado().ram > 0 && falta_ram > 0 {
            return Some("esperando a transcrição terminar".into());
        }
        [
            (self.comp.imagens.gerando(), "esperando a imagem em geração terminar"),
            (self.comp.tresd.gerando_aqui(), "esperando o modelo 3D em geração terminar"),
            (self.comp.som.gerando(), "esperando o som em geração terminar"),
            (self.comp.video.gerando(), "esperando o vídeo em geração terminar"),
        ]
        .into_iter()
        .find(|x| x.0)
        .map(|x| x.1.into())
    }

    /// Põe a saída na frente da fila do modelo: o pedido em andamento termina antes. Com falta de RAM, os pesos também saem dela.
    fn mandar_sair(&self, i: &Arc<Instancia>, da_ram: bool, saindo: Arc<AtomicBool>) {
        let alvo = if da_ram { Residencia::Disco } else { Residencia::Ram };
        self.comp.registro.publicar(json!({ "tipo": "reserva", "acao": "tirando", "modelo": i.chave, "para": alvo.nome() }));
        let (tx, rx) = tokio::sync::oneshot::channel();
        i.enfileirar(Tarefa::Residencia { alvo, aviso: Some(tx) }, i32::MAX, Arc::default());
        let espera = std::thread::Builder::new().name("reserva espera".into()).spawn({
            let saindo = saindo.clone();
            move || {
                let _ = rx.blocking_recv();
                saindo.store(false, Ordering::SeqCst);
            }
        });
        if espera.is_err() {
            saindo.store(false, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn placa(indice: u32, nome: &str) -> sistema::Placa {
        sistema::Placa { indice, nome: nome.into(), vram_total: 12 << 30, vram_livre: 8 << 30, arquitetura: String::new() }
    }

    #[test]
    fn acha_a_placa_pelo_nome_ou_a_primeira_do_motor() {
        let p = [placa(0, "NVIDIA GeForce RTX 3060"), placa(1, "NVIDIA GeForce RTX 3080 Ti")];
        assert_eq!(achar_placa("nvidia geforce rtx 3080 ti", &p, Some(0)).unwrap(), 1);
        assert_eq!(achar_placa("", &p, Some(1)).unwrap(), 1);
        assert_eq!(achar_placa(" ", &p, None).unwrap(), 0);
        let f = achar_placa("Radeon", &p, Some(0)).unwrap_err();
        assert!(f.mensagem.contains("RTX 3060") && f.motivo == "sem_placa");
        assert!(achar_placa("", &[], None).unwrap_err().mensagem.contains("só RAM"));
    }
}
