// O histórico de desempenho (GET /api/desempenho) para as telas: a mesma leitura para locais e online, sem inventar —
// o que o provedor não informou é `null` e aparece como "não informado".
import type { Medida, MedidasOnline, ResultadoPedido } from '@/api/tipos'

export const RESULTADOS: Record<ResultadoPedido, { rotulo: string; explicacao: string; classe: string }> = {
  ok: { rotulo: 'ok', explicacao: 'respondeu até o fim', classe: 'border-success/30 bg-success-muted text-success' },
  erro: { rotulo: 'erro', explicacao: 'falhou: o motivo está no detalhe', classe: 'border-destructive/40 bg-destructive/10 text-destructive' },
  cancelada: { rotulo: 'cancelada', explicacao: 'quem pediu cancelou (ou saiu)', classe: 'border-border bg-muted text-muted-foreground' },
  tempo_esgotado: { rotulo: 'tempo esgotado', explicacao: 'o provedor demorou demais ou parou no meio', classe: 'border-warning/30 bg-warning-muted text-warning' },
  limite_provedor: { rotulo: 'limite do provedor', explicacao: 'limite de pedidos por minuto, cota ou crédito da conta', classe: 'border-warning/30 bg-warning-muted text-warning' },
  sem_aceite: { rotulo: 'falta de aceite', explicacao: 'modelo online sem o consentimento aceito: nada saiu do computador', classe: 'border-info/30 bg-info-muted text-info' },
}

/** O resultado de um motivo de erro, igual ao do motor (`resultado_do_motivo`). */
export function resultadoDoMotivo(motivo: string): ResultadoPedido {
  if (motivo === '') return 'ok'
  if (motivo === 'cancelado') return 'cancelada'
  if (motivo === 'tempo_esgotado') return 'tempo_esgotado'
  if (motivo === 'limite_taxa' || motivo === 'cota') return 'limite_provedor'
  if (motivo === 'consentimento_online') return 'sem_aceite'
  return 'erro'
}

type M = Medida
export const ehOnline = (m: M) => m.provedor !== ''
/** Do pedido ao 1º token, com a fila. */
export const ttft = (m: M): number | null => (m.numeros && (!m.online || m.online.ttft_ms !== null) ? m.numeros.ttft_ms : null)
export const total = (m: M): number | null => (m.numeros ? m.numeros.total_ms || m.duracao_ms : null)
export const velocidade = (m: M): number | null => (m.online ? m.online.tokens_por_segundo : (m.numeros?.decode_tok_s ?? null) || null)
export const entrada = (m: M): number | null => (m.online ? m.online.tokens_entrada : (m.numeros?.tokens_prompt ?? null))
export const saida = (m: M): number | null => (m.online ? m.online.tokens_saida : (m.numeros?.tokens_gerados ?? null))
export const cache = (m: M): number | null => (m.online ? m.online.tokens_cache : (m.numeros?.tokens_reusados ?? null))
export const raciocinio = (m: M): number | null => m.online?.tokens_raciocinio ?? null

/** Percentil `q` (0..1) pelo posto mais próximo: o menor valor com pelo menos q dos valores ≤ ele. */
export function percentil(valores: number[], q: number): number | null {
  if (valores.length === 0) return null
  const ordenados = [...valores].sort((a, b) => a - b)
  return ordenados[Math.min(ordenados.length - 1, Math.max(0, Math.ceil(q * ordenados.length) - 1))]
}

const conhecidos = (v: (number | null)[]): number[] => v.filter((x): x is number => x !== null)

/** Uma soma que diz quantos entraram nela: `de` pedidos, `faltam` sem o dado. */
export interface Soma {
  valor: number | null
  faltam: number
}
function somar(v: (number | null)[]): Soma {
  const c = conhecidos(v)
  return { valor: c.length ? c.reduce((a, b) => a + b, 0) : null, faltam: v.length - c.length }
}

export interface Comparacao {
  chave: string
  modelo: string
  dispositivo: string
  provedor: string
  pedidos: number
  ok: number
  ttftP50: number | null
  ttftP95: number | null
  totalP50: number | null
  totalP95: number | null
  velocidadeP50: number | null
  entrada: Soma
  saida: Soma
  cache: Soma
  raciocinio: Soma
  custo: Soma
  custoEstimado: boolean
  repeticoes: number
}

/** Uma linha por modelo (e dispositivo), do mais usado para o menos. Os tempos são só dos que deram certo. */
export function comparar(medidas: M[]): Comparacao[] {
  const grupos = new Map<string, M[]>()
  for (const m of medidas) {
    // as recusas não têm dispositivo: não rodaram em lugar nenhum
    if (!m.dispositivo) continue
    const k = `${m.modelo}@${m.dispositivo}`
    grupos.set(k, [...(grupos.get(k) ?? []), m])
  }
  return [...grupos]
    .map(([chave, l]) => {
      const ok = l.filter((m) => m.resultado === 'ok')
      const online = l[0].provedor !== ''
      const t = conhecidos(ok.map(ttft))
      const c = conhecidos(ok.map(total))
      return {
        chave,
        modelo: l[0].modelo,
        dispositivo: l[0].dispositivo,
        provedor: l[0].provedor,
        pedidos: l.length,
        ok: ok.length,
        ttftP50: percentil(t, 0.5),
        ttftP95: percentil(t, 0.95),
        totalP50: percentil(c, 0.5),
        totalP95: percentil(c, 0.95),
        velocidadeP50: percentil(conhecidos(ok.map(velocidade)), 0.5),
        entrada: somar(ok.map(entrada)),
        saida: somar(ok.map(saida)),
        cache: somar(ok.map(cache)),
        raciocinio: somar(ok.map(raciocinio)),
        custo: online ? somar(ok.map((m) => m.online?.custo_usd ?? null)) : { valor: null, faltam: 0 },
        custoEstimado: ok.some((m) => m.online?.custo_origem === 'estimado'),
        repeticoes: l.reduce((s, m) => s + (m.online?.repeticoes ?? 0), 0),
      }
    })
    .sort((a, b) => b.pedidos - a.pedidos)
}

/** Os limites restantes, venham como pares (histórico) ou objetos (registro ao vivo). */
export function limitesDe(m: MedidasOnline): [string, string][] {
  return m.limites.map((l) => (Array.isArray(l) ? l : [l.nome, l.valor]))
}
