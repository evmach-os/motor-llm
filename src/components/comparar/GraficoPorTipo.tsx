// Barras agrupadas por tipo de cenário, uma série (cor) por modelo, sem biblioteca — como o `Barras` do
// Desempenho. UMA medida por gráfico (acerto num, tempo noutro: nunca eixo duplo). A base é a 1ª barra de
// cada grupo, sempre no mesmo azul, e ganha uma linha tracejada na altura dela, atravessando o grupo, para
// os outros se medirem contra ela. Passar o mouse (ou o foco do teclado) num grupo mostra o valor de todos
// os modelos daquele tipo; a tabela modelo × tipo, logo abaixo na tela, traz os mesmos números.
import { useState, type ReactNode } from 'react'
import { cn } from '@evmach/ui'
import { marcasDoEixo } from './formato'

export interface Serie {
  modelo: string
  cor: string
  base: boolean
  /** ao lado do nome na dica e na legenda ("referência embutida") */
  nota?: string
}

const rotuloSerie = (s: Serie) => (s.base ? (s.nota ? ` (base · ${s.nota})` : ' (base)') : s.nota ? ` (${s.nota})` : '')

export interface GraficoPorTipoProps {
  titulo: ReactNode
  /** o que o gráfico mostra, para leitor de tela */
  descricao: string
  tipos: { tipo: string; titulo: string }[]
  series: Serie[]
  /** o valor de um modelo num tipo; null = sem dado */
  valor: (modelo: string, tipo: string) => number | null
  formato: (v: number) => string
  /** os números do eixo Y (sem ele, `formato`) */
  formatoEixo?: (v: number) => string
  /** o topo do eixo (acerto: 1); sem ele, o maior valor arredondado para cima */
  maximo?: number
  /** a diferença para a base, como o tooltip mostra ("+6 pontos") */
  diferenca?: (v: number, base: number) => string
}

export function GraficoPorTipo({ titulo, descricao, tipos, series, valor, formato, formatoEixo = formato, maximo, diferenca }: GraficoPorTipoProps) {
  const [foco, setFoco] = useState<number | null>(null)
  const todos = tipos.flatMap((t) => series.map((s) => valor(s.modelo, t.tipo))).filter((v): v is number => v !== null && Number.isFinite(v))
  const marcas = maximo !== undefined ? marcasDoEixo(maximo).filter((m) => m <= maximo + 1e-9) : marcasDoEixo(Math.max(0, ...todos))
  const topo = maximo ?? marcas[marcas.length - 1] ?? 1
  const altura = (v: number) => `${Math.max(0, Math.min(1, v / (topo || 1))) * 100}%`
  const serieBase = series.find((s) => s.base)
  const comReferencia = serieBase !== undefined && series.length >= 2

  return (
    <figure className="min-w-0">
      <figcaption className="mb-2 text-sm font-medium">{titulo}</figcaption>
      <div className="flex">
        {/* eixo Y: só os rótulos (as linhas de grade ficam na área do gráfico) */}
        <div className="relative h-48 w-14 shrink-0" aria-hidden="true">
          {marcas.map((m) => (
            <span key={m} className="absolute right-2 translate-y-1/2 text-[11px] tabular-nums text-muted-foreground" style={{ bottom: altura(m) }}>
              {formatoEixo(m)}
            </span>
          ))}
        </div>
        <div className="min-w-0 flex-1">
          <div className="relative h-48" role="group" aria-label={descricao} onMouseLeave={() => setFoco(null)}>
            {marcas.map((m) => (
              <div
                key={m}
                aria-hidden="true"
                className={cn('pointer-events-none absolute inset-x-0 border-t', m === 0 ? 'border-foreground/30' : 'border-border')}
                style={{ bottom: altura(m) }}
              />
            ))}
            <div className="absolute inset-0 flex">
              {tipos.map((t, gi) => {
                const valores = series.map((s) => ({ s, v: valor(s.modelo, t.tipo) }))
                const vBase = serieBase ? valor(serieBase.modelo, t.tipo) : null
                const lido = valores.map(({ s, v }) => `${s.modelo}${rotuloSerie(s)}: ${v === null ? 'sem dado' : formato(v)}`).join('; ')
                const ativo = foco === gi
                return (
                  // o alvo do mouse é o grupo inteiro (bem maior que as barras); o teclado chega por Tab
                  <div
                    key={t.tipo}
                    tabIndex={0}
                    aria-label={`${t.titulo}: ${lido}`}
                    className={cn(
                      'relative flex h-full min-w-0 flex-1 items-end justify-center gap-[2px] px-1.5 outline-none focus-visible:ring-2 focus-visible:ring-ring toque:px-1',
                      ativo && 'bg-muted/60',
                    )}
                    onMouseEnter={() => setFoco(gi)}
                    onFocus={() => setFoco(gi)}
                    onBlur={() => setFoco((f) => (f === gi ? null : f))}
                  >
                    {valores.map(({ s, v }) => (
                      <div key={s.modelo} className="flex h-full min-w-0 max-w-6 flex-1 items-end">
                        {v !== null && Number.isFinite(v) && (
                          <div className="w-full rounded-t-[4px]" style={{ height: v > 0 ? `max(2px, ${altura(v)})` : '2px', background: s.cor }} />
                        )}
                      </div>
                    ))}
                    {comReferencia && vBase !== null && Number.isFinite(vBase) && (
                      <div aria-hidden="true" className="pointer-events-none absolute inset-x-1 border-t-[1.5px] border-dashed border-muted-foreground" style={{ bottom: altura(vBase) }} />
                    )}
                    {ativo && (
                      <Dica
                        titulo={t.titulo}
                        linhas={valores.map(({ s, v }) => ({
                          s,
                          valor: v === null ? '—' : formato(v),
                          dif: !s.base && diferenca && v !== null && vBase !== null ? diferenca(v, vBase) : '',
                        }))}
                        lado={gi < tipos.length / 2 ? 'direita' : 'esquerda'}
                      />
                    )}
                  </div>
                )
              })}
            </div>
          </div>
          {/* eixo X: o nome do tipo embaixo de cada grupo */}
          <div className="flex" aria-hidden="true">
            {tipos.map((t) => (
              <div key={t.tipo} className="min-w-0 flex-1 truncate px-0.5 pt-1 text-center text-xs text-muted-foreground" title={t.titulo}>
                {t.titulo}
              </div>
            ))}
          </div>
        </div>
      </div>
    </figure>
  )
}

/** A dica do grupo: o valor em destaque e o modelo depois (quem olha já sabe o modelo e quer o número). */
function Dica({ titulo, linhas, lado }: { titulo: string; linhas: { s: Serie; valor: string; dif: string }[]; lado: 'direita' | 'esquerda' }) {
  return (
    <div
      role="tooltip"
      className={cn(
        'pointer-events-none absolute top-0 z-20 w-60 rounded-md border border-border bg-popover p-2 text-xs text-popover-foreground shadow-md',
        lado === 'direita' ? 'left-full ml-1' : 'right-full mr-1',
      )}
    >
      <p className="mb-1 font-semibold">{titulo}</p>
      <ul className="space-y-0.5">
        {linhas.map(({ s, valor, dif }) => (
          <li key={s.modelo} className="flex items-center gap-2">
            {/* chave em traço curto da cor da série; o texto fica na cor de texto */}
            <span className="h-[3px] w-3 shrink-0 rounded-full" style={{ background: s.cor }} aria-hidden="true" />
            <span className="font-semibold tabular-nums">{valor}</span>
            <span className="min-w-0 truncate text-muted-foreground">
              {s.modelo}
              {rotuloSerie(s)}
            </span>
            {dif && <span className="ml-auto shrink-0 tabular-nums text-muted-foreground">{dif}</span>}
          </li>
        ))}
      </ul>
    </div>
  )
}

/** A legenda das séries (uma só para os dois gráficos): quadradinho da cor + nome, a base marcada, e o que a
 * linha tracejada quer dizer. Com uma série só, não há legenda. */
export function LegendaSeries({ series, foraDoGrafico }: { series: Serie[]; foraDoGrafico: string[] }) {
  if (series.length < 2) return null
  return (
    <div className="space-y-1">
      <ul className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs" aria-label="Legenda dos gráficos">
        {series.map((s) => (
          <li key={s.modelo} className="inline-flex items-center gap-1.5">
            <span className="h-2.5 w-2.5 shrink-0 rounded-[2px]" style={{ background: s.cor }} aria-hidden="true" />
            <span className={cn(s.base && 'font-semibold')}>{s.modelo}</span>
            {s.base && <span className="text-muted-foreground">{rotuloSerie(s).trim()}</span>}
          </li>
        ))}
        <li className="inline-flex items-center gap-1.5 text-muted-foreground">
          <span className="w-4 border-t-[1.5px] border-dashed border-muted-foreground" aria-hidden="true" /> altura da base
        </li>
      </ul>
      {foraDoGrafico.length > 0 && (
        <p className="text-xs text-muted-foreground">
          Os gráficos mostram a base e os 5 primeiros modelos (mais cores deixariam as barras indistinguíveis). {foraDoGrafico.join(', ')}{' '}
          {foraDoGrafico.length === 1 ? 'está' : 'estão'} nos cartões e na tabela.
        </p>
      )}
    </div>
  )
}
