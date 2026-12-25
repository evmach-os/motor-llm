import type { Custo3d } from '@/api/tipos'
import { NAO_INFORMADO } from '@/lib/formato'

/** "40 créditos (US$ 0,40)", "US$ 0,30", "30 créditos" ou "não informado". */
export function textoCusto(c: Custo3d | null): string {
  const n = (v: number, casas: number) => v.toLocaleString('pt-BR', { minimumFractionDigits: casas === 2 ? 2 : 0, maximumFractionDigits: casas })
  const usd = c?.usd === null || c?.usd === undefined ? null : `US$ ${n(c.usd, 2)}`
  if (c?.creditos === null || c?.creditos === undefined) return usd ?? NAO_INFORMADO
  return `${n(c.creditos, 1)} créditos${usd ? ` (${usd})` : ''}`
}
