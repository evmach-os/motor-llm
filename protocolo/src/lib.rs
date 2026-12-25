//! Contratos gRPC do motor-llm.
//!
//! - [`v1`] (`proto/motor.proto`): os eventos de depuração (etapa, token com candidatos, camada, precisão).
//! - [`externo`] (`proto/motorllm.proto`, pacote `motorllm.v1`): o contrato que outros programas usam.

pub mod v1 {
    tonic::include_proto!("motor.v1");
}

pub mod externo {
    tonic::include_proto!("motorllm.v1");

    /// Versão do contrato externo que este código fala.
    ///
    /// 1: canal, sessões, geração · 2: Escolher e aprendizado · 3: modelos online e consentimento · 4: medidas do que o
    /// provedor informou, histórico de desempenho, chamadas online, detalhe do aprendizado e modelos 3D · 5: fala → texto
    /// (Fala, Transcrever, BaixarFala, DescarregarFala) · 6: padrão por função e texto → voz (Padroes, Voz, Falar) ·
    /// 7: imagens (ModelosImagem, GerarImagem…) · 8: baixar modelos de qualquer função, reserva de memória, música e efeitos,
    /// chamada de ferramenta no histórico, preço dos modelos online, prioridade e várias fotos.
    pub const VERSAO_PROTOCOLO: u32 = 9;
}
