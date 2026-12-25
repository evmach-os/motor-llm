// O pedido de som da tela: os valores de partida e o que ainda falta para gerar.
import type { ModeloSom, PedidoSom, TarefaSom, TipoSom } from '@/api/tipos'

export const TONS = ['C', 'C#', 'D', 'Eb', 'E', 'F', 'F#', 'G', 'Ab', 'A', 'Bb', 'B'].flatMap((n) => [
  { value: n, label: `${n} maior` },
  { value: `${n}m`, label: `${n} menor` },
])

export const faz = (m: ModeloSom, tipo: TipoSom) => (tipo === 'musica' ? m.musica : m.efeito)

export const terminou = (t: TarefaSom) => t.estado !== 'na_fila' && t.estado !== 'gerando'

/** A maior duração: com emenda, o motor gera um pouco a mais. */
export const maximo = (m: ModeloSom, repetir: boolean) => (repetir ? m.segundos_max - m.sobra : m.segundos_max)

export function inicial(modelos: ModeloSom[], tipo: TipoSom): PedidoSom {
  const servem = modelos.filter((m) => faz(m, tipo))
  const m = servem.find((x) => x.baixado) ?? servem[0]
  return { modelo: m.id, tipo, prompt: '', letra: '', segundos: m.segundos, bpm: 0, tom: '', repetir: false, semente: null, quantidade: 1, prioridade: 0 }
}

export function falta(p: PedidoSom, m: ModeloSom): string {
  if (!p.prompt.trim()) return p.tipo === 'musica' ? 'Descreva a música que você quer.' : 'Descreva o som que você quer.'
  if (!m.baixado) return `O ${m.nome} ainda não foi baixado: use “Gerenciar modelos”.`
  if (p.segundos < m.segundos_min || p.segundos > maximo(m, p.repetir)) return `A duração vai de ${m.segundos_min.toLocaleString('pt-BR')} a ${maximo(m, p.repetir)} segundos.`
  return ''
}
