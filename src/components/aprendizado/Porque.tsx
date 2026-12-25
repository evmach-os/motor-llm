// O porquê de uma decisão: de cada opção, o palpite do modelo, o valor da experiência e a chance final; e as experiências
// parecidas que pesaram, com semelhança, recompensa e se puxaram a favor ou contra. Só o que o motor gravou na hora.
import { Check, ThumbsDown, ThumbsUp } from 'lucide-react'
import { cn } from '@evmach/ui'
import type { DecisaoRegistrada } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { num } from '@/lib/formato'
import { AJUDA_VALOR } from './ajudas'
import { comSinal, pct } from './formato'
import { SelosDaDecisao } from './SeloAjuste'

/** Quem mandou na decisão, pela confiança da escolhida: n/(n+3). */
function quemPesou(d: DecisaoRegistrada): string {
  if (d.explorou) return 'Foi exploração: o motor quis experimentar esta opção, não a de maior chance.'
  const n = d.valores.find((v) => v.nome === d.escolhida)?.amostras ?? 0
  if (n <= 0) return 'Só o palpite do modelo: não havia experiência parecida com a escolhida.'
  const c = n / (n + 3)
  return c >= 0.5 ? `Quem pesou mais foi a experiência (${pct(c)} da nota da escolhida; o palpite do modelo, ${pct(1 - c)}).` : `Quem pesou mais foi o palpite do modelo (${pct(1 - c)} da nota da escolhida; a experiência, ${pct(c)}).`
}

export function Porque({ d }: { d: DecisaoRegistrada }) {
  const llm = new Map(d.probabilidades_llm.map((p) => [p.nome, p.p]))
  const valor = new Map(d.valores.map((v) => [v.nome, v]))
  return (
    <div className="space-y-3">
      <SelosDaDecisao ajustes={d.ajustes} />
      <table className="w-full text-sm">
        <thead className="text-left text-xs text-muted-foreground">
          <tr>
            <th className="py-1">opção</th>
            <th className="text-right">palpite do modelo</th>
            <th className="text-right">
              <RotuloComAjuda {...AJUDA_VALOR}>valor da experiência</RotuloComAjuda>
            </th>
            <th className="text-right" title="Quanto de experiência parecida havia com esta opção (soma dos pesos)">
              experiência
            </th>
            <th className="text-right">chance final</th>
          </tr>
        </thead>
        <tbody>
          {d.probabilidades.map((o) => {
            const v = valor.get(o.nome)
            const escolhida = o.nome === d.escolhida
            return (
              <tr key={o.nome} className={cn('border-t border-border/60', escolhida && 'bg-primary/5 font-medium')}>
                <td className="py-1">
                  <span className="inline-flex items-center gap-1.5">
                    {escolhida && <Check className="h-4 w-4 text-primary" aria-label="escolhida" />}
                    <code className="font-mono">{o.nome}</code>
                  </span>
                </td>
                <td className="text-right tabular-nums">{pct(llm.get(o.nome) ?? 0)}</td>
                <td className={cn('text-right tabular-nums', (v?.valor ?? 0) < 0 && 'text-destructive')}>
                  {!d.detalhe_registrado ? <span className="font-normal text-muted-foreground">não registrado</span> : v?.valor === null || v?.valor === undefined ? <span className="font-normal text-muted-foreground">sem dados</span> : comSinal(v.valor)}
                </td>
                <td className="text-right tabular-nums">{d.detalhe_registrado ? num(v?.amostras ?? 0, 1) : '—'}</td>
                <td className="text-right tabular-nums">{pct(o.p)}</td>
              </tr>
            )
          })}
        </tbody>
      </table>
      {!d.detalhe_registrado ? (
        <p className="text-sm text-muted-foreground">O porquê desta decisão está <b>não registrado</b>: ela é de antes de o motor gravar os valores e as experiências que pesaram.</p>
      ) : (
        <>
          <p className="text-sm">{quemPesou(d)}</p>
          {d.parecidas.length > 0 && (
            <div className="space-y-1">
              <p className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                experiências parecidas que pesaram {d.parecidas_total > d.parecidas.length && `(as ${d.parecidas.length} mais fortes de ${d.parecidas_total})`}
              </p>
              <ul className="space-y-1">
                {d.parecidas.map((p) => (
                  <li key={p.decisao_id} className="grid grid-cols-[5rem_minmax(8rem,auto)_minmax(0,1fr)] items-baseline gap-3 text-sm" title={`decisão ${p.decisao_id}`}>
                    <span className="text-right text-xs tabular-nums text-muted-foreground" title={`peso na conta: ${num(p.peso, 2)}`}>
                      {pct(p.semelhanca)} igual
                    </span>
                    <span className="inline-flex items-center gap-1.5">
                      {p.recompensa > 0 ? <ThumbsUp className="h-3.5 w-3.5 text-primary" /> : p.recompensa < 0 ? <ThumbsDown className="h-3.5 w-3.5 text-destructive" /> : <span className="w-3.5 text-center">·</span>}
                      <span>
                        {p.recompensa > 0 ? 'a favor de' : p.recompensa < 0 ? 'contra' : 'neutra para'} <code className="font-mono">{p.escolhida}</code>{' '}
                        <span className="tabular-nums">({comSinal(p.recompensa)})</span>
                      </span>
                    </span>
                    <span className="truncate text-xs text-muted-foreground" title={p.situacao}>
                      {p.situacao}
                    </span>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </>
      )}
      {d.estado === 'aprendida' && (
        <p className="text-sm">
          O que mudou com o resultado: o valor de <code className="font-mono">{d.escolhida}</code> nesta situação{' '}
          {d.valor_depois === null || d.valor_depois === undefined ? (
            <span className="text-muted-foreground">— não registrado</span>
          ) : (
            <>
              foi de <b className="tabular-nums">{d.valor_antes === null || d.valor_antes === undefined ? 'sem dados' : comSinal(d.valor_antes)}</b> para{' '}
              <b className="tabular-nums">{comSinal(d.valor_depois)}</b>.
            </>
          )}
        </p>
      )}
    </div>
  )
}
