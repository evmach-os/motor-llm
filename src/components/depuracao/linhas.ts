// A lista da Depuração: o histórico gravado (dados\desempenho) mais o que ainda está rodando ou só está no registro
// desta abertura do motor. Um pedido é (id, instante): os programas escolhem o id e podem repeti-lo.
import type { Pedido } from '@/api/registro'
import type { Medida, ResultadoPedido } from '@/api/tipos'
import { resultadoDoMotivo } from '@/lib/medidas'

export interface Linha {
  chave: string
  id: string
  t: number
  origem: string
  modelo: string
  provedor: string
  /** `null` = ainda rodando */
  resultado: ResultadoPedido | null
  erro: string
  medida: Medida | null
  /** o registro ao vivo, se este pedido é desta abertura do motor */
  pedido: Pedido | null
  /** o começo da pergunta (vazio = não registrado) */
  texto: string
}

function textoDe(p: Pedido | null): string {
  const m = p?.mensagens[p.mensagens.length - 1]
  if (!m) return ''
  return m.texto || (m.imagens?.length ? '(imagem)' : '')
}

export function montarLinhas(medidas: Medida[], pedidos: Pedido[]): Linha[] {
  const aoVivo = new Map(pedidos.map((p) => [p.id, p]))
  const usados = new Set<string>()
  const linhas: Linha[] = medidas.map((m) => {
    const p = aoVivo.get(m.pedido_id)
    const pedido = p && p.t === m.inicio_unix_ms ? p : null
    if (pedido) usados.add(pedido.id)
    return {
      chave: `${m.pedido_id}@${m.inicio_unix_ms}`,
      id: m.pedido_id,
      t: m.inicio_unix_ms,
      origem: m.origem,
      modelo: m.modelo,
      provedor: m.provedor,
      resultado: m.resultado,
      erro: m.erro,
      medida: m,
      pedido,
      texto: textoDe(pedido),
    }
  })
  for (const p of pedidos) {
    if (usados.has(p.id) || !(p.t || p.fim)) continue
    const terminou = p.fim !== null || p.erro !== null
    linhas.push({
      chave: `${p.id}@${p.t}`,
      id: p.id,
      t: p.t,
      origem: p.origem,
      modelo: p.modelo,
      provedor: p.modelo.endsWith('@online') ? p.modelo.split(':')[0] : '',
      resultado: !terminou ? null : p.erro !== null ? resultadoDoMotivo(p.motivoErro || 'erro') : p.fim?.motivo === 'cancelado' ? 'cancelada' : 'ok',
      erro: p.erro ?? '',
      medida: null,
      pedido: p,
      texto: textoDe(p),
    })
  }
  return linhas.sort((a, b) => b.t - a.t)
}

/** Todas as palavras do filtro aparecem em algum lugar da linha. */
export function combina(l: Linha, filtro: string): boolean {
  const palavras = filtro.toLowerCase().split(/\s+/).filter(Boolean)
  if (!palavras.length) return true
  const p = l.pedido
  const tudo = [
    l.id,
    l.origem,
    l.modelo,
    l.provedor,
    l.erro,
    l.medida?.sessao,
    l.medida?.online?.id_no_provedor,
    l.texto,
    p?.sistema,
    p?.fim?.texto,
    ...(p?.mensagens.map((m) => m.texto) ?? []),
  ]
    .filter(Boolean)
    .join('\n')
    .toLowerCase()
  return palavras.every((x) => tudo.includes(x))
}
