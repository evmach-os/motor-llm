// A curva da recompensa média por minuto de uma tarefa: barras de UMA medida (como o `Barras` do
// Desempenho), sem biblioteca. A recompensa pode ser negativa: as barras negativas descem de uma linha do
// zero, numa escala só (a altura acima e abaixo do zero é proporcional ao maior valor de cada lado).
import { useState } from 'react'
import type { PontoCurva } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { num } from '@/lib/formato'
import { AJUDA_CURVA } from './ajudas'
import { comSinal } from './formato'

/** Quantos minutos (os mais recentes) a curva mostra: mais que isso, as barras ficam finas demais. */
const MAX_PONTOS = 120

function minuto(unixMs: number): string {
  const d = new Date(unixMs)
  const hhmm = d.toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' })
  return d.toDateString() === new Date().toDateString() ? hhmm : `${d.toLocaleDateString('pt-BR', { day: '2-digit', month: '2-digit' })} ${hhmm}`
}

export function CurvaRecompensa({ pontos }: { pontos: PontoCurva[] }) {
  const [foco, setFoco] = useState<number | null>(null)
  const visiveis = pontos.slice(-MAX_PONTOS)
  const cortou = pontos.length > visiveis.length
  const atual = foco !== null ? visiveis[foco] : undefined
  const maxPos = Math.max(0, ...visiveis.map((p) => p.recompensa_media))
  const maxNeg = Math.max(0, ...visiveis.map((p) => -p.recompensa_media))
  const total = maxPos + maxNeg
  // fração da altura acima do zero (sem negativos: a linha do zero é a base; só negativos: é o topo)
  const acima = total > 0 ? maxPos / total : 1
  const media = visiveis.length ? visiveis.reduce((s, p) => s + p.recompensa_media * p.decisoes, 0) / Math.max(1, visiveis.reduce((s, p) => s + p.decisoes, 0)) : 0

  return (
    <div>
      <div className="mb-1 flex flex-wrap items-baseline justify-between gap-2 text-sm">
        <span className="font-medium">
          <RotuloComAjuda {...AJUDA_CURVA}>Recompensa média por minuto{cortou ? ` (últimos ${MAX_PONTOS} minutos com decisões)` : ''}</RotuloComAjuda>
        </span>
        <span className="text-xs tabular-nums text-muted-foreground">
          {atual
            ? `${minuto(atual.instante_unix_ms)}: ${comSinal(atual.recompensa_media)} · ${atual.decisoes} ${atual.decisoes === 1 ? 'decisão' : 'decisões'}`
            : visiveis.length
              ? `máx. ${comSinal(maxPos)} · mín. ${comSinal(-maxNeg)} · média ${comSinal(media)}`
              : ''}
        </span>
      </div>
      {visiveis.length === 0 ? (
        <p className="py-6 text-center text-sm text-muted-foreground">Ainda não há decisões aprendidas para desenhar a curva.</p>
      ) : (
        <div
          className="relative flex h-40 gap-[2px]"
          role="img"
          aria-label={`Recompensa média por minuto, ${visiveis.length} minutos; média ${num(media, 2)}`}
          onMouseLeave={() => setFoco(null)}
        >
          {/* a linha do zero */}
          <div className="pointer-events-none absolute inset-x-0 border-t border-foreground/40" style={{ top: `${acima * 100}%` }} aria-hidden="true" />
          {visiveis.map((p, i) => {
            const v = p.recompensa_media
            const altura = total > 0 ? (Math.abs(v) / total) * 100 : 0
            const cor = foco === i ? 'bg-primary' : 'bg-primary/70'
            return (
              // o alvo do mouse é a coluna inteira (maior que a barra)
              <div key={p.instante_unix_ms} className="relative h-full min-w-0 max-w-5 flex-1 cursor-default" onMouseEnter={() => setFoco(i)}>
                {v > 0 && (
                  <div className={`absolute inset-x-0 rounded-t-[4px] ${cor}`} style={{ bottom: `${(1 - acima) * 100}%`, height: `max(2px, ${altura}%)` }} />
                )}
                {v < 0 && <div className={`absolute inset-x-0 rounded-b-[4px] ${cor}`} style={{ top: `${acima * 100}%`, height: `max(2px, ${altura}%)` }} />}
                {v === 0 && <div className="absolute inset-x-0 h-[2px] bg-muted-foreground/50" style={{ top: `calc(${acima * 100}% - 1px)` }} />}
              </div>
            )
          })}
        </div>
      )}
      {visiveis.length > 0 && (
        <div className="mt-1 flex justify-between text-[11px] tabular-nums text-muted-foreground">
          <span>{minuto(visiveis[0].instante_unix_ms)}</span>
          <span>{minuto(visiveis[visiveis.length - 1].instante_unix_ms)}</span>
        </div>
      )}
    </div>
  )
}
