// As opções de uma decisão com DUAS barras cada: o palpite do modelo (cinza) e a chance final, depois da
// correção aprendida (cor primária). A escolhida fica destacada. Mesma peça no menu Aprendizado e no modo
// Escolher da Conversa.
import { Check } from 'lucide-react'
import { Badge, cn } from '@evmach/ui'
import type { ChanceOpcao } from '@/api/tipos'
import { Ajuda } from '@/components/ajuda'
import { AJUDA_PALPITE_FINAL } from './ajudas'
import { pct } from './formato'

function Barra({ p, classe, rotulo }: { p: number; classe: string; rotulo: string }) {
  const largura = Math.max(0, Math.min(1, p)) * 100
  return (
    <div className="flex items-center gap-2" title={`${rotulo}: ${pct(p)}`}>
      <div className="h-2 min-w-0 flex-1 rounded-sm bg-muted">
        {/* ponta arredondada só na extremidade do dado; a base fica ancorada no zero */}
        <div className={cn('h-2 rounded-r-[4px]', classe)} style={{ width: `${largura}%`, minWidth: p > 0 ? 2 : 0 }} />
      </div>
      <span className="w-12 shrink-0 text-right text-xs tabular-nums text-muted-foreground">{pct(p)}</span>
    </div>
  )
}

/** A legenda das duas barras (com a ajuda). */
export function LegendaPalpiteFinal() {
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
      <span className="inline-flex items-center gap-1.5">
        <span className="h-2 w-4 rounded-sm bg-muted-foreground/45" aria-hidden="true" /> palpite do modelo
      </span>
      <span className="inline-flex items-center gap-1.5">
        <span className="h-2 w-4 rounded-sm bg-primary" aria-hidden="true" /> final (com o aprendido)
      </span>
      <Ajuda {...AJUDA_PALPITE_FINAL} />
    </div>
  )
}

export function BarrasOpcoes({
  final,
  llm,
  escolhida,
  explorou,
  className,
}: {
  /** a chance final, da maior para a menor */
  final: ChanceOpcao[]
  /** o palpite do modelo */
  llm: ChanceOpcao[]
  escolhida: string
  explorou: boolean
  className?: string
}) {
  const palpite = new Map(llm.map((x) => [x.nome, x.p]))
  return (
    <div className={cn('space-y-2', className)}>
      <LegendaPalpiteFinal />
      <ul className="space-y-1.5" aria-label="Opções: palpite do modelo e chance final">
        {final.map((o) => {
          const eEscolhida = o.nome === escolhida
          return (
            <li
              key={o.nome}
              className={cn('grid grid-cols-[minmax(7rem,12rem)_1fr] items-center gap-3 rounded-md px-2 py-1.5', eEscolhida ? 'bg-primary/5 ring-1 ring-primary/30' : '')}
            >
              <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                {eEscolhida && <Check className="h-4 w-4 shrink-0 text-primary" aria-label="escolhida" />}
                <code className={cn('truncate font-mono text-sm', eEscolhida && 'font-semibold')} title={o.nome}>
                  {o.nome}
                </code>
                {eEscolhida && explorou && (
                  <Badge variant="info" title="o motor escolheu esta para experimentar, não por ser a melhor">
                    explorou
                  </Badge>
                )}
              </div>
              <div className="min-w-0 space-y-0.5">
                <Barra p={palpite.get(o.nome) ?? 0} classe="bg-muted-foreground/45" rotulo="palpite do modelo" />
                <Barra p={o.p} classe="bg-primary" rotulo="final" />
              </div>
            </li>
          )
        })}
      </ul>
    </div>
  )
}
