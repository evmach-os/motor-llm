// Formatação, ordem dos tipos, cores das séries e as contas "contra a base" da tela Comparar.
import type { CenarioComparado, ModeloComparado, ResultadoComparacao, Verificacao } from '@/api/tipos'
import { num } from '@/lib/formato'
import './series.css'

/** Os 7 tipos, na ordem do plano (a ordem das colunas dos gráficos e da tabela). */
export const ORDEM_TIPOS = ['conversa', 'imagem', 'json', 'escolher', 'ferramentas', 'traducao', 'raciocinio'] as const

/** O nome de cada tipo para a tela, quando o catálogo não está à mão (resultado de outra máquina). */
const TITULO_TIPO: Record<string, string> = {
  conversa: 'Conversa',
  imagem: 'Imagem',
  json: 'JSON',
  escolher: 'Escolher',
  ferramentas: 'Ferramentas',
  traducao: 'Tradução',
  raciocinio: 'Raciocínio',
}

export function tituloTipo(tipo: string, doCatalogo?: Map<string, string>): string {
  return doCatalogo?.get(tipo) || TITULO_TIPO[tipo] || tipo
}

/** Os tipos na ordem do plano; um tipo desconhecido (extra) vai para o fim, na ordem em que veio. */
export function ordenarTipos(tipos: string[]): string[] {
  const posicao = (t: string) => {
    const i = (ORDEM_TIPOS as readonly string[]).indexOf(t)
    return i < 0 ? ORDEM_TIPOS.length : i
  }
  return [...new Set(tipos)].sort((a, b) => posicao(a) - posicao(b))
}

/** Quantos modelos, além da base, os gráficos conseguem mostrar com cores distinguíveis. */
export const MAX_SERIES_ALEM_DA_BASE = 5

/** A cor de um modelo pela POSIÇÃO dele na rodada (a base é a 0). Passou de 5 além da base: sem cor
 * (fica fora dos gráficos, só na tabela) — nunca uma cor repetida ou inventada. */
export function corDaSerie(posicao: number): string | null {
  if (posicao === 0) return 'var(--comparar-serie-base)'
  if (posicao > MAX_SERIES_ALEM_DA_BASE) return null
  return `var(--comparar-serie-${posicao})`
}

/** 0,823 → "82%"; abaixo de 10%, com uma casa ("3,5%"). */
export function pct(p: number | undefined): string {
  if (p === undefined || !Number.isFinite(p)) return '—'
  const v = p * 100
  return `${num(v, v > 0 && v < 10 ? 1 : 0)}%`
}

/** A pontuação (0..1) com duas casas: 0,93. */
export function pontuacao(p: number | undefined): string {
  if (p === undefined || !Number.isFinite(p)) return '—'
  return p.toLocaleString('pt-BR', { minimumFractionDigits: 2, maximumFractionDigits: 2 })
}

/** Diferença em pontos percentuais, com sinal: "+6,3" · "−2" · "0". */
export function pontosComSinal(d: number): string {
  const r = Math.round(d * 10) / 10
  if (!Number.isFinite(r) || r === 0) return '0'
  return r > 0 ? `+${num(r, 1)}` : `−${num(-r, 1)}`
}

export function tokS(v: number | undefined): string {
  return v === undefined || !Number.isFinite(v) || v <= 0 ? '—' : `${num(v, 1)} tok/s`
}

/** 42 s · 12 min 05 s · 1 h 12 min. */
export function duracao(msTotal: number): string {
  if (!Number.isFinite(msTotal) || msTotal < 0) return '—'
  const s = Math.round(msTotal / 1000)
  if (s < 60) return `${s} s`
  const m = Math.floor(s / 60)
  if (m < 60) return `${m} min ${String(s % 60).padStart(2, '0')} s`
  return `${Math.floor(m / 60)} h ${String(m % 60).padStart(2, '0')} min`
}

/** Para estimativas: "menos de 1 min" · "29 min" · "2 h 05 min". */
export function duracaoAproximada(msTotal: number): string {
  if (!Number.isFinite(msTotal) || msTotal < 0) return '—'
  const m = Math.round(msTotal / 60_000)
  if (m < 1) return 'menos de 1 min'
  if (m < 60) return `${m} min`
  return `${Math.floor(m / 60)} h ${String(m % 60).padStart(2, '0')} min`
}

/** 20/12/2026 10:30. */
export function dataCurta(unixMs: number): string {
  if (!unixMs) return '—'
  return new Date(unixMs).toLocaleString('pt-BR', { day: '2-digit', month: '2-digit', year: 'numeric', hour: '2-digit', minute: '2-digit' })
}

/** 20/12/2026 (só a data). */
export function dataSo(unixMs: number | undefined): string {
  return unixMs ? new Date(unixMs).toLocaleDateString('pt-BR') : '—'
}

/** A placa (ou a CPU, sem placa) de uma máquina, curta: "RTX 3080 Ti 12 GB". */
export function placaOuCpu(m: { cpu: string; placas: string[] } | undefined): string {
  if (!m) return '—'
  return (m.placas[0] ?? m.cpu ?? '').replace('NVIDIA GeForce ', '') || '—'
}

/** "RTX 3080 Ti 12 GB · 48 GB de RAM" (ou a CPU, sem placa). */
export function textoMaquina(m: { cpu: string; placas: string[]; ram_gb: number } | undefined): string {
  if (!m) return '—'
  const partes = [m.placas.length ? m.placas.join(' + ') : m.cpu || 'CPU']
  if (m.ram_gb) partes.push(`${num(m.ram_gb, 0)} GB de RAM`)
  return partes.join(' · ')
}

/** O nome de uma ferramenta usada (o arquivo pode trazer só o nome ou o uso inteiro). */
export function nomeFerramenta(f: CenarioComparado['ferramentas'][number]): string {
  return typeof f === 'string' ? f : f.nome
}

/** Uma conferência esperada em palavras ("contém pelo menos um de: espada, lâmina"). */
export function descreverVerificacao(v: Verificacao): string {
  const lista = (v.valores ?? []).map(String).join(', ')
  const valor = v.valor === undefined ? '' : String(v.valor)
  switch (v.tipo) {
    case 'idioma':
      return `responde em ${valor === 'en' ? 'inglês' : valor === 'pt' ? 'português' : valor}`
    case 'contem_algum':
      return `contém pelo menos um de: ${lista}`
    case 'contem_todos':
      return `contém todos: ${lista}`
    case 'nao_contem':
      return `não contém nenhum de: ${lista}`
    case 'palavra':
      return `tem a palavra inteira: ${lista}`
    case 'min_palavras':
      return `pelo menos ${valor} palavras`
    case 'max_palavras':
      return `no máximo ${valor} palavras`
    case 'numero':
      return `traz o número ${valor}${v.tolerancia ? ` (± ${v.tolerancia})` : ''}`
    case 'json_valido':
      return 'é um objeto JSON válido'
    case 'campo_igual':
      return `o campo ${v.campo} é ${valor}`
    case 'campo_em':
      return `o campo ${v.campo} é um de: ${lista}`
    case 'campo_entre':
      return `o campo ${v.campo} fica entre ${v.min} e ${v.max}`
    case 'campo_contem':
      return `o campo ${v.campo} contém um de: ${lista}`
    case 'escolha_em':
      return `escolhe uma de: ${lista}`
    case 'usou_ferramenta':
      return `usou a ferramenta ${v.nome ?? valor}`
    default:
      return v.tipo
  }
}

/** Ganhos e perdas de um modelo contra a base, cenário a cenário (pelo id). */
export interface ContraBaseCalculado {
  /** diferença do acerto em pontos percentuais (modelo − base) */
  pontos: number
  /** cenários que o modelo acertou e a base errou */
  ganhos: number
  /** cenários que a base acertou e o modelo errou */
  perdas: number
}

/** A rodada já mastigada para a tela: a base, a ordem e as cores dos modelos, e o "contra a base". */
export interface Analise {
  base: ModeloComparado | undefined
  /** a base primeiro, depois os outros na ordem da rodada */
  modelos: ModeloComparado[]
  /** modelo → posição (a base é 0); define a cor */
  posicao: Map<string, number>
  tipos: string[]
  /** cenário da base por id */
  cenariosBase: Map<string, CenarioComparado>
  /** modelo → (tipo | "geral") → contra a base; a base não entra */
  contra: Map<string, Map<string, ContraBaseCalculado>>
}

export const GERAL = ' geral'

export function analisar(r: ResultadoComparacao): Analise {
  const nomeBase = r.config?.base ?? ''
  const base = r.modelos.find((m) => m.modelo === nomeBase)
  const modelos = [...(base ? [base] : []), ...r.modelos.filter((m) => m !== base)]
  const posicao = new Map(modelos.map((m, i) => [m.modelo, base ? i : i + 1]))
  const deConfig = r.config?.tipos ?? []
  const dosDados = r.modelos.flatMap((m) => Object.keys(m.por_tipo ?? {}))
  const tipos = ordenarTipos(deConfig.length ? deConfig : dosDados)
  const cenariosBase = new Map((base?.cenarios ?? []).map((c) => [c.id, c]))

  const contra = new Map<string, Map<string, ContraBaseCalculado>>()
  if (base) {
    for (const m of modelos) {
      if (m === base) continue
      const porTipo = new Map<string, ContraBaseCalculado>()
      const somar = (chave: string, ganho: boolean, perda: boolean) => {
        const atual = porTipo.get(chave) ?? { pontos: 0, ganhos: 0, perdas: 0 }
        porTipo.set(chave, { ...atual, ganhos: atual.ganhos + (ganho ? 1 : 0), perdas: atual.perdas + (perda ? 1 : 0) })
      }
      for (const c of m.cenarios ?? []) {
        const b = cenariosBase.get(c.id)
        if (!b) continue
        const ganho = c.acerto && !b.acerto
        const perda = !c.acerto && b.acerto
        somar(GERAL, ganho, perda)
        somar(c.tipo, ganho, perda)
      }
      const pontosDe = (a: number | undefined, b: number | undefined) => (a === undefined || b === undefined ? Number.NaN : (a - b) * 100)
      porTipo.set(GERAL, { ...(porTipo.get(GERAL) ?? { ganhos: 0, perdas: 0 }), pontos: pontosDe(m.resumo?.acerto, base.resumo?.acerto) })
      for (const t of tipos) {
        porTipo.set(t, { ...(porTipo.get(t) ?? { ganhos: 0, perdas: 0 }), pontos: pontosDe(m.por_tipo?.[t]?.acerto, base.por_tipo?.[t]?.acerto) })
      }
      contra.set(m.modelo, porTipo)
    }
  }
  return { base, modelos, posicao, tipos, cenariosBase, contra }
}

/** Valores "bonitos" para o eixo de 0 a `maximo` (passo 1, 2 ou 5 × 10^k, com 3 a 5 marcas). */
export function marcasDoEixo(maximo: number): number[] {
  if (!(maximo > 0)) return [0, 1]
  const bruto = maximo / 4
  const potencia = 10 ** Math.floor(Math.log10(bruto))
  const passo = [1, 2, 5, 10].map((f) => f * potencia).find((p) => p >= bruto) ?? bruto
  const marcas: number[] = []
  for (let v = 0; v < maximo + passo * 0.999; v += passo) marcas.push(Math.round(v * 1e6) / 1e6)
  return marcas
}
