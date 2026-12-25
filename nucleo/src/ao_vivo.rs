//! Sessão ao vivo: a geração automática.
//!
//! Com `gerar_a_cada_ms > 0`, uma linha de execução da sessão acorda nesse intervalo e, se chegou quadro novo
//! desde a última resposta e a sessão está livre, põe na fila do modelo uma geração com a `pergunta` da
//! sessão. Ela é **efêmera**: a pergunta e a resposta não ficam no histórico (o contexto não cresce com elas;
//! só os quadros, até o `max_quadros`). O resultado sai pela mesma conexão que abriu a sessão, com
//! `pedido_id` = `<sessão>-auto-<n>`.
//!
//! A linha para sozinha quando a sessão é fechada, reaberta com outra configuração ao vivo, quando a conexão
//! que a abriu cai ou quando o modelo sai da memória.

use crate::Compartilhado;
use crate::geracao::Depuracao;
use crate::geracao::PedidoGeracao;
use crate::instancia::{Instancia, RefSessao, Tarefa};
use crate::saida::Saida;
use crate::sessao::Mensagem;
use protocolo::externo as ex;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// Mais quadros guardados que isso não cabe no contexto com folga (64 × 280 tokens ≈ 18 mil).
pub const MAX_QUADROS: u32 = 64;
/// A geração automática não roda mais de 4 vezes por segundo.
pub const INTERVALO_MINIMO_MS: u32 = 250;

pub fn iniciar(comp: Arc<Compartilhado>, inst: &Arc<Instancia>, sessao: &RefSessao, id: String, marca: u64, av: &ex::AoVivo, saida: Saida) {
    let (inst, sessao) = (Arc::downgrade(inst), Arc::downgrade(sessao));
    let intervalo = Duration::from_millis(u64::from(av.gerar_a_cada_ms));
    let pergunta = av.pergunta.trim().to_string();
    let _ = std::thread::Builder::new().name(format!("ao-vivo-{id}")).spawn(move || laco(&comp, &inst, &sessao, &id, marca, intervalo, &pergunta, &saida));
}

#[allow(clippy::too_many_arguments)]
fn laco(comp: &Compartilhado, inst: &Weak<Instancia>, sessao: &Weak<std::sync::Mutex<crate::sessao::Sessao>>, id: &str, marca: u64, intervalo: Duration, pergunta: &str, saida: &Saida) {
    let mut respondidos = 0usize;
    let mut n = 0u64;
    loop {
        std::thread::sleep(intervalo);
        let (Some(s), Some(inst)) = (sessao.upgrade(), inst.upgrade()) else { return };
        // fechada, reaberta com outra sessão no lugar, ou a conexão caiu
        if !comp.sessoes.lock().unwrap().get(id).is_some_and(|x| Arc::ptr_eq(x, &s)) || saida.fechada() {
            return;
        }
        let Ok(g) = s.try_lock() else { continue };
        if g.marca_ao_vivo != marca || g.ao_vivo.is_none() {
            return;
        }
        let quadros = g.quadros;
        drop(g);
        if quadros == respondidos || comp.sessao_ocupada(id) {
            continue;
        }
        respondidos = quadros;
        n += 1;
        let pedido_id = format!("{id}-auto-{n}");
        let cancelado = Arc::new(AtomicBool::new(false));
        comp.cancelamentos.lock().unwrap().insert(pedido_id.clone(), (cancelado.clone(), id.to_string(), String::new()));
        let pedido = PedidoGeracao {
            id: pedido_id,
            origem: "ao-vivo".into(),
            parametros: ex::Parametros::default(),
            depuracao: Depuracao::default(),
            saida: saida.clone(),
            cancelado: cancelado.clone(),
            chegada: Instant::now(),
            efemero: true,
            // a pergunta automática sobre o quadro segue o padrão da sessão
            ferramentas_internas: None,
            conversa: None,
        };
        inst.enfileirar(Tarefa::Gerar { sessao: s, mensagens: vec![Mensagem::texto("user", pergunta)], pedido }, 0, cancelado);
    }
}
