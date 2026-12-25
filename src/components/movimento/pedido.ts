// O pedido de animação da tela: os valores de partida e o que ainda falta para começar.
import type { InformacoesVideo, ModeloMovimento, PedidoMovimento, TarefaMovimento } from '@/api/tipos'

export const terminou = (t: TarefaMovimento) => t.estado !== 'na_fila' && t.estado !== 'gerando'

export const inicial: PedidoMovimento = {
  modelo: '',
  video: '',
  inicio_s: 0,
  duracao_s: 0,
  fps: 30,
  pessoa: null,
  no_lugar: false,
  pes_no_chao: true,
  suavizar: 0.3,
  repetir: false,
  nome: '',
  prioridade: 0,
}

/** Onde o trecho acaba no vídeo (`duracao_s` 0 = até o fim). */
export const fimDoTrecho = (p: PedidoMovimento, v: InformacoesVideo) => (p.duracao_s > 0 ? Math.min(p.inicio_s + p.duracao_s, v.duracao_s) : v.duracao_s)

export function falta(p: PedidoMovimento, m: ModeloMovimento | undefined, v: InformacoesVideo | undefined): string {
  if (!m?.baixado) return 'Baixe um modelo de movimento na tela Modelos.'
  if (!p.video) return 'Escolha um vídeo.'
  if (!v) return 'Espere o vídeo abrir.'
  const s = fimDoTrecho(p, v) - p.inicio_s
  if (s < 0.5) return 'O trecho precisa ter pelo menos meio segundo.'
  if (s > m.segundos_max) return `O trecho pode ter até ${m.segundos_max} segundos: este tem ${Math.round(s)}.`
  return ''
}
