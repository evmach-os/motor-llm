using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>Erro do motor-llm, com o código do contrato e uma frase que o usuário entende.</summary>
public class LlmException(string message, CodigoErro code = CodigoErro.Desconhecido, Exception? inner = null, string reason = "")
    : Exception(message, inner)
{
    /// <summary>O código do contrato (ex.: <c>ContextoExcedido</c>, <c>PedidoInvalido</c>).</summary>
    public CodigoErro Code { get; } = code;

    /// <summary>
    /// O motivo legível por programa (protocolo v3), quando há: <c>consentimento_online</c>, <c>sem_chave</c>,
    /// <c>chave_invalida</c>, <c>cota</c>, <c>limite_taxa</c>, <c>modelo_inexistente</c>, <c>tempo_esgotado</c>,
    /// <c>provedor_fora</c>, <c>recusado</c>, <c>pedido_recusado</c>, <c>rede</c>, <c>provedor</c>; no v8, também
    /// <c>licenca_nao_aceita</c>, <c>sem_disco</c>, <c>sem_memoria</c>, <c>sem_placa</c> e <c>modelo_ausente</c>; no v9,
    /// <c>sem_autorizacao</c>. Vazio = nenhum.
    /// </summary>
    public string Reason { get; } = reason;

    internal static LlmException From(Erro e) => e.Codigo switch
    {
        CodigoErro.SemSuporteAMidia => new LlmMediaNotSupportedException(e.Mensagem),
        CodigoErro.ConsentimentoOnline => new LlmOnlineConsentRequiredException(e.Mensagem),
        _ => new LlmException(e.Mensagem, e.Codigo, null, e.Motivo),
    };
}

/// <summary>
/// O pedido foi para um modelo ONLINE e o usuário ainda não aceitou (ou revogou) o envio de dados para fora
/// (motivo <c>consentimento_online</c>; no gRPC, <c>FAILED_PRECONDITION</c>). Mostre o texto de
/// <see cref="MotorLlmClient.GetOnlineStatusAsync"/> e, se a pessoa aceitar,
/// <see cref="MotorLlmClient.AcceptOnlineConsentAsync"/>; depois repita o pedido.
/// </summary>
public sealed class LlmOnlineConsentRequiredException(string message, Exception? inner = null)
    : LlmException(message, CodigoErro.ConsentimentoOnline, inner, "consentimento_online");

/// <summary>
/// O motor não está rodando (ou não respondeu). O ModBridge não exige o motor: trate como "capacidade
/// desligada" — registre e siga sem a fala/visão.
/// </summary>
public sealed class LlmUnavailableException(string message, Exception? inner = null)
    : LlmException(message, CodigoErro.Desconhecido, inner);

/// <summary>O modelo não aceita esse tipo de mídia (ex.: imagem num modelo só de texto).</summary>
public sealed class LlmMediaNotSupportedException(string message) : LlmException(message, CodigoErro.SemSuporteAMidia);
