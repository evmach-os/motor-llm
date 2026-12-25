// O registro do motor no painel: o histórico (GET /api/historico) e, depois, o fluxo ao vivo (SSE
// /api/eventos). Cada item é guardado já organizado por pedido. Se o fluxo cai, ao voltar busca só o que
// perdeu (o histórico é numerado).
import { useSyncExternalStore } from 'react'
import { api } from './cliente'
import type { Camada, ChamadaFerramenta, Etapa, Evento, FimDepuracao, Metricas, Modelo, Precisao, Token, UsoFerramenta } from './tipos'

/** Um uso de ferramenta interna. Só o evento ao vivo traz `t` (relógio do motor, ms) e `aposEventos` (quantos
 * eventos de depuração do pedido já tinham chegado: o lugar dele na linha do tempo); o `fim.usos`, não. */
export type UsoNoPedido = UsoFerramenta & { t?: number; aposEventos?: number }

export interface MensagemPedido {
  papel: string
  texto: string | null
  imagens?: { id: string; largura: number; altura: number }[] | null
  /** papel `tool`: a ferramenta a que responde */
  ferramenta?: string
  chamada_id?: string
}

export interface Pedido {
  id: string
  origem: string
  sessao: string
  modelo: string
  /** as mensagens NOVAS deste pedido; o conteúdo vem nulo quando não foi guardado */
  mensagens: MensagemPedido[]
  /** o system prompt; `undefined` = não registrado (motor de versão anterior, pedido recusado) */
  sistema?: string | null
  /** quantas mensagens a sessão já tinha antes deste pedido */
  anteriores?: number
  t: number
  eventos: Evento[]
  etapas: Etapa[]
  tokens: Token[]
  camadas: Camada[]
  precisao: Precisao | null
  fimDepuracao: FimDepuracao | null
  /** o fim com as métricas (vale para qualquer origem e nível de detalhe) */
  fim: { motivo: string; texto: string; pensamento: string; metricas: Metricas; chamadas: ChamadaFerramenta[]; usos: UsoFerramenta[]; t: number } | null
  /** ferramentas internas usadas no meio da resposta (eventos `uso_ferramenta`, na ordem) */
  usos: UsoNoPedido[]
  erro: string | null
  /** legível por programa: cancelado, consentimento_online, limite_taxa… */
  motivoErro: string
  /** texto em fluxo (deltas dos pedidos do painel) */
  resposta: string
  pensamento: string
}

type Item = Record<string, unknown> & { tipo?: string; t?: number }

function novoPedido(id: string): Pedido {
  return {
    id,
    origem: '',
    sessao: '',
    modelo: '',
    mensagens: [],
    t: 0,
    eventos: [],
    etapas: [],
    tokens: [],
    camadas: [],
    precisao: null,
    fimDepuracao: null,
    fim: null,
    usos: [],
    erro: null,
    motivoErro: '',
    resposta: '',
    pensamento: '',
  }
}

class Registro {
  pedidos = new Map<string, Pedido>()
  /** ids na ordem de chegada */
  ordem: string[] = []
  modelos = new Map<string, Modelo>()
  ultimoErroModelo = ''
  versao = 0
  private total = 0
  private ouvintes = new Set<() => void>()
  private agendado = false
  private iniciado = false

  private pedido(id: string): Pedido {
    let p = this.pedidos.get(id)
    if (!p) {
      p = novoPedido(id)
      this.pedidos.set(id, p)
      this.ordem.push(id)
    }
    return p
  }

  receber(item: Item) {
    switch (item.tipo) {
      case 'pedido': {
        const p = this.pedido(String(item.pedido_id))
        p.origem = String(item.origem ?? '')
        p.sessao = String(item.sessao ?? '')
        p.modelo = String(item.modelo ?? '')
        p.mensagens = (item.mensagens as Pedido['mensagens']) ?? []
        p.sistema = item.sistema as string | null | undefined
        p.anteriores = item.anteriores === undefined ? undefined : Number(item.anteriores)
        p.t = Number(item.t ?? 0)
        break
      }
      case 'evento': {
        const ev = item.evento as Evento
        const p = this.pedido(String(item.pedido_id))
        p.eventos.push(ev)
        const [tipo, dado] = Object.entries(ev.tipo ?? {})[0] ?? []
        if (tipo === 'Etapa') p.etapas.push(dado as Etapa)
        else if (tipo === 'Token') p.tokens.push(dado as Token)
        else if (tipo === 'Camada') p.camadas.push(dado as Camada)
        else if (tipo === 'Precisao') p.precisao = dado as Precisao
        else if (tipo === 'Fim') p.fimDepuracao = dado as FimDepuracao
        else if (tipo === 'Erro') p.erro = (dado as { mensagem: string }).mensagem
        break
      }
      case 'delta': {
        const p = this.pedido(String(item.pedido_id))
        if (item.pensamento) p.pensamento += String(item.texto ?? '')
        else p.resposta += String(item.texto ?? '')
        break
      }
      case 'fim': {
        const p = this.pedido(String(item.pedido_id))
        p.fim = {
          motivo: String(item.motivo ?? ''),
          texto: String(item.texto ?? ''),
          pensamento: String(item.pensamento ?? ''),
          metricas: (item.metricas as Metricas) ?? null,
          chamadas: (item.chamadas as ChamadaFerramenta[]) ?? [],
          usos: (item.usos as UsoFerramenta[]) ?? [],
          t: Number(item.t ?? 0),
        }
        if (!p.modelo) p.modelo = String(item.modelo ?? '')
        if (!p.origem) p.origem = String(item.origem ?? '')
        break
      }
      case 'uso_ferramenta': {
        const p = this.pedido(String(item.pedido_id))
        p.usos.push({
          nome: String(item.nome ?? ''),
          argumentos_json: String(item.argumentos_json ?? ''),
          resultado: String(item.resultado ?? ''),
          erro: Boolean(item.erro),
          ms: Number(item.ms ?? 0),
          t: item.t === undefined ? undefined : Number(item.t),
          aposEventos: p.eventos.length,
        })
        break
      }
      case 'erro': {
        if (item.pedido_id) {
          const p = this.pedido(String(item.pedido_id))
          p.erro = String(item.mensagem ?? '')
          p.motivoErro = String(item.motivo ?? '')
        } else this.ultimoErroModelo = String(item.mensagem ?? '')
        break
      }
      case 'estado_modelo': {
        const m = item.modelo as Modelo | undefined
        if (m) this.modelos.set(String(item.chave), m)
        break
      }
    }
  }

  private avisar() {
    if (this.agendado) return
    this.agendado = true
    requestAnimationFrame(() => {
      this.agendado = false
      this.versao++
      this.ouvintes.forEach((f) => f())
    })
  }

  private async completar() {
    const { itens, total } = await api.historico(this.total)
    itens.forEach((i) => this.receber(i as Item))
    this.total = total
    this.avisar()
  }

  /** Histórico + fluxo ao vivo (uma vez por página). */
  iniciar() {
    if (this.iniciado) return
    this.iniciado = true
    const abrir = () => {
      const fonte = new EventSource('/api/eventos')
      let caiu = false
      fonte.onmessage = (e) => {
        try {
          this.receber(JSON.parse(e.data) as Item)
          this.total++
          this.avisar()
        } catch {
          /* item que não é JSON: ignora */
        }
      }
      fonte.onerror = () => {
        caiu = true
      }
      fonte.onopen = () => {
        // voltou depois de cair: busca o que perdeu
        if (caiu) void this.completar().catch(() => undefined)
      }
    }
    void this.completar()
      .catch(() => undefined)
      .finally(abrir)
  }

  /** Esquece tudo e lê o histórico de novo (depois de o motor limpar o conteúdo). */
  async recarregar() {
    this.pedidos.clear()
    this.ordem = []
    this.total = 0
    await this.completar()
  }

  assinar = (f: () => void) => {
    this.ouvintes.add(f)
    return () => this.ouvintes.delete(f)
  }
}

export const registro = new Registro()

/** Os usos de ferramenta interna de um pedido: os eventos ao vivo; se o fluxo perdeu algum (caiu no meio),
 * a lista completa que veio no fim. */
export function usosDoPedido(p: Pedido): UsoNoPedido[] {
  const doFim = p.fim?.usos ?? []
  return doFim.length > p.usos.length ? doFim : p.usos
}

/** Re-renderiza quando o registro muda. */
export function useRegistro(): Registro {
  useSyncExternalStore(registro.assinar, () => registro.versao)
  registro.iniciar()
  return registro
}
