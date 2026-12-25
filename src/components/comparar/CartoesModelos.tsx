// Um cartão por modelo: acerto geral, a diferença para a base (pontos com sinal — a cor de status vem
// sempre com a seta e o texto, nunca sozinha), o p95 da resposta completa e os tokens por segundo.
import type { ReactNode } from 'react'
import { ArrowDown, ArrowUp, Minus } from 'lucide-react'
import { Badge, cn } from '@evmach/ui'
import type { ModeloComparado } from '@/api/tipos'
import { Ajuda, RotuloComAjuda } from '@/components/ajuda'
import { ms, nomeDispositivo } from '@/lib/formato'
import { AJUDA_ACERTO, AJUDA_CONTRA_BASE, AJUDA_P95, AJUDA_REFERENCIA_RESULTADO, AJUDA_TOKS } from './ajudas'
import { GERAL, corDaSerie, dataSo, pct, placaOuCpu, pontosComSinal, pontuacao, tokS, type Analise } from './formato'

/** "+6,3 pontos" com a seta; verde acima, vermelho abaixo, neutro igual. */
export function DiferencaBase({ pontos, compacto = false }: { pontos: number; compacto?: boolean }) {
  if (!Number.isFinite(pontos)) return <span className="text-muted-foreground">—</span>
  const r = Math.round(pontos * 10) / 10
  const Icone = r > 0 ? ArrowUp : r < 0 ? ArrowDown : Minus
  const texto = r > 0 ? 'acima da base' : r < 0 ? 'abaixo da base' : 'igual à base'
  return (
    <span className={cn('inline-flex items-center gap-1 tabular-nums', r > 0 ? 'text-success' : r < 0 ? 'text-destructive' : 'text-muted-foreground')}>
      <Icone className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
      <span className="font-semibold">{pontosComSinal(r)}</span>
      <span className={cn(compacto && 'sr-only')}>{Math.abs(r) === 1 ? 'ponto' : 'pontos'}</span>
      <span className="sr-only">{texto}</span>
    </span>
  )
}

/** "referência embutida · medida em 20/12/2026 · RTX 3080 Ti 12 GB", com a ajuda (os tempos são de outra máquina). */
export function SeloReferencia({ m }: { m: ModeloComparado }) {
  if (!m.referencia) return null
  return (
    <span className="inline-flex max-w-full items-center gap-1">
      {/* quebra linha em vez de cortar (o cartão é estreito): por isso o canto não é de pílula */}
      <Badge variant="outline" className="min-w-0 rounded-md border-info/30 bg-info-muted font-normal text-info" title="as respostas e os tempos desta base vieram da referência embutida no executável">
        <span className="break-words">
          referência embutida · medida em {dataSo(m.medido_em_unix_ms)} · {placaOuCpu(m.maquina_referencia)}
        </span>
      </Badge>
      <Ajuda {...AJUDA_REFERENCIA_RESULTADO} />
    </span>
  )
}

function Linha({ rotulo, children }: { rotulo: ReactNode; children: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-2 text-sm">
      <span className="text-xs text-muted-foreground">{rotulo}</span>
      <span className="tabular-nums">{children}</span>
    </div>
  )
}

function Cartao({ m, eBase, cor, contra }: { m: ModeloComparado; eBase: boolean; cor: string | null; contra: { pontos: number; ganhos: number; perdas: number } | undefined }) {
  const r = m.resumo
  return (
    <div className={cn('flex min-w-0 flex-col gap-2 rounded-md border bg-card p-3', eBase ? 'border-primary/40 ring-1 ring-primary/20' : 'border-border')}>
      <div className="flex min-w-0 items-start gap-2">
        {cor ? (
          <span className="mt-1.5 h-2.5 w-2.5 shrink-0 rounded-[2px]" style={{ background: cor }} aria-hidden="true" />
        ) : (
          <span className="mt-1.5 h-2.5 w-2.5 shrink-0 rounded-[2px] border border-muted-foreground/50" title="fora dos gráficos (cores esgotadas)" aria-hidden="true" />
        )}
        <div className="min-w-0 flex-1">
          <p className="break-all text-sm font-semibold">{m.modelo}</p>
          <p className="text-xs text-muted-foreground">
            {[m.dispositivo ? nomeDispositivo(m.dispositivo) : '', m.precisao].filter(Boolean).join(' · ') || '—'}
            {r?.cenarios ? ` · ${r.cenarios} cenários` : ''}
          </p>
        </div>
        {eBase && <Badge variant="info">base</Badge>}
      </div>
      {m.referencia && (
        <div className="space-y-0.5">
          <SeloReferencia m={m} />
          <p className="text-xs text-muted-foreground">não rodou nesta rodada: os tempos abaixo são da máquina da referência, não desta</p>
        </div>
      )}
      {m.erro && <p className="break-words text-xs text-destructive">{m.erro}</p>}
      <div>
        <p className="text-2xl font-semibold">{pct(r?.acerto)}</p>
        <p className="text-xs text-muted-foreground">
          <RotuloComAjuda {...AJUDA_ACERTO}>acerto geral · pontuação {pontuacao(r?.pontuacao)}</RotuloComAjuda>
        </p>
      </div>
      <div className="space-y-1 border-t border-border pt-2">
        <Linha rotulo={<RotuloComAjuda {...AJUDA_CONTRA_BASE}>contra a base</RotuloComAjuda>}>
          {eBase ? (
            <span className="text-muted-foreground">é a base</span>
          ) : contra ? (
            <span className="inline-flex flex-wrap items-baseline justify-end gap-x-2">
              <DiferencaBase pontos={contra.pontos} />
              <span className="text-xs text-muted-foreground">
                +{contra.ganhos} / −{contra.perdas} cenários
              </span>
            </span>
          ) : (
            <span className="text-muted-foreground">—</span>
          )}
        </Linha>
        <Linha rotulo={<RotuloComAjuda {...AJUDA_P95}>p95 da resposta completa</RotuloComAjuda>}>{r?.ms_total_p95 ? ms(r.ms_total_p95) : '—'}</Linha>
        <Linha rotulo={<RotuloComAjuda {...AJUDA_TOKS}>velocidade</RotuloComAjuda>}>{tokS(r?.tok_s)}</Linha>
      </div>
    </div>
  )
}

export function CartoesModelos({ analise }: { analise: Analise }) {
  return (
    <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4 toque:grid-cols-1">
      {analise.modelos.map((m) => (
        <Cartao
          key={m.modelo}
          m={m}
          eBase={m === analise.base}
          cor={corDaSerie(analise.posicao.get(m.modelo) ?? 99)}
          contra={analise.contra.get(m.modelo)?.get(GERAL)}
        />
      ))}
    </div>
  )
}
