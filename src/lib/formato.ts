// Formatação de números para as telas (pt-BR).

export function bytes(n: number | undefined): string {
  if (!n) return '0 B'
  const u = ['B', 'KB', 'MB', 'GB', 'TB']
  let i = 0
  let v = n
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024
    i++
  }
  return `${v.toLocaleString('pt-BR', { maximumFractionDigits: v >= 100 || i === 0 ? 0 : 1 })} ${u[i]}`
}

export function num(n: number | undefined, casas = 1): string {
  if (n === undefined || Number.isNaN(n)) return '—'
  return n.toLocaleString('pt-BR', { minimumFractionDigits: 0, maximumFractionDigits: casas })
}

export function ms(n: number | undefined): string {
  if (n === undefined) return '—'
  return n >= 1000 ? `${num(n / 1000, 2)} s` : `${num(n, n < 10 ? 1 : 0)} ms`
}

/** Notação científica curta (erros de precisão, KL). */
export function sci(n: number | undefined): string {
  if (n === undefined) return '—'
  if (n === 0) return '0'
  return n.toExponential(1).replace('e', '·10^').replace('+', '')
}

/** Token visível: espaços e quebras aparecem. */
export function visivel(t: string): string {
  return t.replace(/\n/g, '⏎').replace(/ /g, '·')
}

export function hora(t: number): string {
  return new Date(t).toLocaleTimeString('pt-BR')
}

export const NOME_SITUACAO: Record<string, string> = {
  ausente: 'não baixado',
  no_disco: 'no disco',
  carregando: 'carregando',
  na_ram: 'na RAM',
  na_vram: 'na placa (VRAM)',
  erro: 'erro',
  desconhecida: '—',
  online: 'online',
}

/** "gpu:0" → "GPU 0 · RTX 3080 Ti" (com o nome, quando conhecido). */
export function nomeDispositivo(d: string, placas: { indice: number; nome: string }[] = []): string {
  if (d === 'cpu') return 'CPU'
  const i = Number(d.split(':')[1] ?? '0')
  const p = placas.find((x) => x.indice === i)
  return p ? `GPU ${i} · ${p.nome.replace('NVIDIA GeForce ', '')}` : `GPU ${i}`
}

/** O nome do provedor online para a tela (o id quando o estado ainda não chegou). */
export function nomeProvedor(id: string | undefined, online?: { provedores: { id: string; nome: string }[] }): string {
  if (!id) return ''
  return online?.provedores.find((p) => p.id === id)?.nome ?? id
}

export const NAO_INFORMADO = 'não informado'

/** Um número que o provedor pode não ter informado. */
export function informado(n: number | null | undefined, f: (n: number) => string = (x) => x.toLocaleString('pt-BR')): string {
  return n === null || n === undefined ? NAO_INFORMADO : f(n)
}

/** O custo de um pedido online com a origem: informado pelo provedor ou estimado pela tabela de preço. */
export function custoOnline(usd: number | null | undefined, origem: string): string {
  if (usd === null || usd === undefined) return NAO_INFORMADO
  const v = `US$ ${usd.toLocaleString('pt-BR', { maximumSignificantDigits: 3 })}`
  return origem === 'informado' ? v : `≈ ${v} (estimado)`
}

/** "≈ US$ 0,0012" (custo estimado de um pedido online). */
export function custo(usd: number | undefined): string {
  if (!usd) return 'custo desconhecido'
  return `≈ US$ ${usd.toLocaleString('pt-BR', { maximumSignificantDigits: 2 })}`
}
