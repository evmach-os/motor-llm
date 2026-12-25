//! Para onde vão os resultados de um pedido: o canal gRPC de quem pediu, a chamada `Gerar` (avulsa) ou só o
//! registro (pedidos do painel, que acompanha pelo fluxo de eventos).

use protocolo::externo as ex;
use serde_json::json;
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;
use tonic::Status;

#[derive(Clone)]
pub enum Saida {
    Canal(UnboundedSender<Result<ex::DoMotor, Status>>),
    Gerar(UnboundedSender<Result<ex::EventoGeracao, Status>>),
    /// O painel: o resultado vai para o registro (o painel acompanha pelo fluxo de eventos), com os deltas
    /// de texto já sem caractere cortado.
    Painel(Arc<crate::registro::Registro>),
}

impl Saida {
    /// Quem pediu já foi embora (canal fechado, chamada cancelada)? Então a geração para.
    pub fn fechada(&self) -> bool {
        match self {
            Saida::Canal(tx) => tx.is_closed(),
            Saida::Gerar(tx) => tx.is_closed(),
            Saida::Painel(_) => false,
        }
    }

    fn canal(&self, c: ex::do_motor::Conteudo) {
        if let Saida::Canal(tx) = self {
            let _ = tx.send(Ok(ex::DoMotor { conteudo: Some(c) }));
        }
    }

    fn gerar(&self, t: ex::evento_geracao::Tipo) {
        if let Saida::Gerar(tx) = self {
            let _ = tx.send(Ok(ex::EventoGeracao { tipo: Some(t) }));
        }
    }

    pub fn delta(&self, d: ex::Delta) {
        match self {
            Saida::Canal(_) => self.canal(ex::do_motor::Conteudo::Delta(d)),
            Saida::Gerar(_) => self.gerar(ex::evento_geracao::Tipo::Delta(d)),
            Saida::Painel(r) => r.publicar(json!({ "tipo": "delta", "pedido_id": d.pedido_id, "texto": d.texto, "pensamento": d.pensamento })),
        }
    }

    pub fn fim(&self, f: ex::Fim) {
        match self {
            Saida::Canal(_) => self.canal(ex::do_motor::Conteudo::Fim(f)),
            Saida::Gerar(_) => self.gerar(ex::evento_geracao::Tipo::Fim(f)),
            Saida::Painel(_) => {}
        }
    }

    pub fn erro(&self, e: ex::Erro) {
        match self {
            Saida::Canal(_) => self.canal(ex::do_motor::Conteudo::Erro(e)),
            Saida::Gerar(_) => self.gerar(ex::evento_geracao::Tipo::Erro(e)),
            Saida::Painel(_) => {}
        }
    }

    pub fn fila(&self, p: ex::PosicaoFila) {
        match self {
            Saida::Canal(_) => self.canal(ex::do_motor::Conteudo::PosicaoFila(p)),
            Saida::Gerar(_) => self.gerar(ex::evento_geracao::Tipo::PosicaoFila(p)),
            Saida::Painel(_) => {}
        }
    }

    /// É o painel? (ele já recebe tudo pelo registro)
    pub fn e_painel(&self) -> bool {
        matches!(self, Saida::Painel(_))
    }

    /// O motor usou uma ferramenta interna (a resposta continua sozinha).
    pub fn uso(&self, u: ex::UsoFerramenta) {
        match self {
            Saida::Canal(_) => self.canal(ex::do_motor::Conteudo::UsoFerramenta(u)),
            Saida::Gerar(_) => self.gerar(ex::evento_geracao::Tipo::UsoFerramenta(u)),
            Saida::Painel(r) => r.publicar(json!({
                "tipo": "uso_ferramenta", "pedido_id": u.pedido_id, "sessao": u.sessao_id, "nome": u.nome,
                "argumentos_json": u.argumentos_json, "resultado": u.resultado, "erro": u.erro, "ms": u.ms,
            })),
        }
    }

    pub fn chamada(&self, c: ex::ChamadaFerramenta) {
        match self {
            Saida::Canal(_) => self.canal(ex::do_motor::Conteudo::ChamadaFerramenta(c)),
            Saida::Gerar(_) => self.gerar(ex::evento_geracao::Tipo::ChamadaFerramenta(c)),
            Saida::Painel(_) => {}
        }
    }

    pub fn sessao_aberta(&self, s: ex::SessaoAberta) {
        self.canal(ex::do_motor::Conteudo::SessaoAberta(s));
    }

    pub fn adicionado(&self, a: ex::Adicionado) {
        self.canal(ex::do_motor::Conteudo::Adicionado(a));
    }
}

/// Um erro com código do contrato e a frase para o usuário.
#[derive(Debug, Clone)]
pub struct Falha {
    pub codigo: ex::CodigoErro,
    pub mensagem: String,
    /// legível por programa (`Erro.motivo`, metadado `motivo` do status gRPC): consentimento_online, chave_invalida…
    pub motivo: String,
}

impl Falha {
    pub fn nova(codigo: ex::CodigoErro, mensagem: impl Into<String>) -> Self {
        Self { codigo, mensagem: mensagem.into(), motivo: String::new() }
    }

    pub fn com_motivo(mut self, motivo: &str) -> Self {
        self.motivo = motivo.to_string();
        self
    }

    pub fn interna(e: impl std::fmt::Display) -> Self {
        Self::nova(ex::CodigoErro::Interno, format!("erro interno do motor: {e}"))
    }

    pub fn para_erro(&self, pedido_id: &str, sessao_id: &str) -> ex::Erro {
        ex::Erro { pedido_id: pedido_id.into(), sessao_id: sessao_id.into(), codigo: self.codigo as i32, mensagem: self.mensagem.clone(), motivo: self.motivo.clone() }
    }

    pub fn status(&self) -> Status {
        use ex::CodigoErro as C;
        use tonic::Code;
        let codigo = match self.codigo {
            // v8: pelo motivo, qualquer que seja o código
            _ if self.motivo == "licenca_nao_aceita" => Code::FailedPrecondition,
            _ if self.motivo == "sem_disco" => Code::ResourceExhausted,
            C::PedidoInvalido | C::EsquemaInvalido | C::MidiaInvalida => Code::InvalidArgument,
            C::ModeloInexistente | C::SessaoInexistente => Code::NotFound,
            C::SemSuporteAMidia => Code::Unimplemented,
            C::SemMemoria | C::ModeloIndisponivel => Code::Unavailable,
            C::ContextoExcedido => Code::OutOfRange,
            C::Cancelado => Code::Cancelled,
            C::Desconhecido | C::Interno => Code::Internal,
            // v3: sem o aceite do envio de dados para fora (o cliente mostra o diálogo e chama DecidirConsentimento)
            C::ConsentimentoOnline => Code::FailedPrecondition,
            // o provedor online falhou: nunca UNAVAILABLE/INTERNAL (os clientes leem esses como "o motor caiu")
            C::ProvedorOnline => match self.motivo.as_str() {
                "sem_chave" => Code::FailedPrecondition,
                "chave_invalida" => Code::PermissionDenied,
                "cota" | "limite_taxa" => Code::ResourceExhausted,
                "tempo_esgotado" => Code::DeadlineExceeded,
                _ => Code::Aborted,
            },
        };
        let mut st = Status::new(codigo, &self.mensagem);
        if !self.motivo.is_empty()
            && let Ok(v) = self.motivo.parse()
        {
            st.metadata_mut().insert("motivo", v);
        }
        st
    }
}

impl std::fmt::Display for Falha {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.mensagem)
    }
}
