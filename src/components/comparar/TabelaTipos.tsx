// A tabela modelo × tipo: os números dos dois gráficos (acerto e p95) e o resto (pontuação, 1º token,
// tok/s, contra a base). Um grupo por tipo, com o geral primeiro; dentro, a base e os outros na ordem da
// rodada.
import { Fragment } from 'react'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow, cn } from '@evmach/ui'
import type { ResumoComparacao } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { ms } from '@/lib/formato'
import { AJUDA_ACERTO, AJUDA_CONTRA_BASE, AJUDA_P95, AJUDA_TOKS } from './ajudas'
import { DiferencaBase, SeloReferencia } from './CartoesModelos'
import { GERAL, corDaSerie, pct, pontuacao, tokS, type Analise } from './formato'

const COLUNAS = 8
const tituloRef = 'medido na máquina da referência embutida, não nesta'
const marcaRef = (
  <sup className="ml-0.5 text-muted-foreground" aria-label="(tempo de outra máquina)">
    *
  </sup>
)

export function TabelaTipos({ analise, titulos }: { analise: Analise; titulos: Map<string, string> }) {
  const grupos: { chave: string; titulo: string }[] = [{ chave: GERAL, titulo: 'Geral (todos os tipos)' }, ...analise.tipos.map((t) => ({ chave: t, titulo: titulos.get(t) ?? t }))]
  const resumoDe = (chave: string, modelo: (typeof analise.modelos)[number]): ResumoComparacao | undefined => (chave === GERAL ? modelo.resumo : modelo.por_tipo?.[chave])
  return (
    <div className="overflow-x-auto">
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>modelo</TableHead>
            <TableHead className="text-right">cenários</TableHead>
            <TableHead className="text-right">
              <RotuloComAjuda {...AJUDA_ACERTO}>acerto</RotuloComAjuda>
            </TableHead>
            <TableHead className="text-right">pontuação</TableHead>
            <TableHead className="text-right">
              <RotuloComAjuda {...AJUDA_P95}>p95 resposta</RotuloComAjuda>
            </TableHead>
            <TableHead className="text-right">1º token (p50)</TableHead>
            <TableHead className="text-right">
              <RotuloComAjuda {...AJUDA_TOKS}>tok/s</RotuloComAjuda>
            </TableHead>
            <TableHead>
              <RotuloComAjuda {...AJUDA_CONTRA_BASE}>contra a base</RotuloComAjuda>
            </TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {grupos.map((g) => (
            <Fragment key={g.chave}>
              <TableRow className="hover:bg-transparent">
                <TableCell colSpan={COLUNAS} className={cn('bg-muted/40 py-1.5 text-xs font-semibold', g.chave === GERAL ? 'text-foreground' : 'text-muted-foreground')}>
                  {g.titulo}
                </TableCell>
              </TableRow>
              {analise.modelos.map((m) => {
                const r = resumoDe(g.chave, m)
                const eBase = m === analise.base
                const contra = analise.contra.get(m.modelo)?.get(g.chave)
                const cor = corDaSerie(analise.posicao.get(m.modelo) ?? 99)
                return (
                  <TableRow key={m.modelo}>
                    <TableCell>
                      <span className="inline-flex min-w-0 items-center gap-2">
                        {cor ? (
                          <span className="h-2.5 w-2.5 shrink-0 rounded-[2px]" style={{ background: cor }} aria-hidden="true" />
                        ) : (
                          <span className="h-2.5 w-2.5 shrink-0 rounded-[2px] border border-muted-foreground/50" aria-hidden="true" />
                        )}
                        <span className={cn('break-all', eBase && 'font-semibold')}>{m.modelo}</span>
                        {eBase && <span className="text-xs text-muted-foreground">(base)</span>}
                      </span>
                      {m.referencia && g.chave === GERAL && (
                        <span className="mt-1 block">
                          <SeloReferencia m={m} />
                        </span>
                      )}
                    </TableCell>
                    <TableCell className="text-right tabular-nums">{r?.cenarios ?? '—'}</TableCell>
                    <TableCell className="text-right font-medium tabular-nums">{pct(r?.acerto)}</TableCell>
                    <TableCell className="text-right tabular-nums">{pontuacao(r?.pontuacao)}</TableCell>
                    {/* os tempos da base da referência são de outra máquina: marcados e explicados no rodapé */}
                    <TableCell className="text-right tabular-nums" title={m.referencia ? tituloRef : undefined}>
                      {r?.ms_total_p95 ? ms(r.ms_total_p95) : '—'}
                      {m.referencia && marcaRef}
                    </TableCell>
                    <TableCell className="text-right tabular-nums" title={m.referencia ? tituloRef : undefined}>
                      {r?.ttft_p50 ? ms(r.ttft_p50) : '—'}
                      {m.referencia && marcaRef}
                    </TableCell>
                    <TableCell className="text-right tabular-nums" title={m.referencia ? tituloRef : undefined}>
                      {tokS(r?.tok_s)}
                      {m.referencia && marcaRef}
                    </TableCell>
                    <TableCell className="whitespace-nowrap">
                      {eBase ? (
                        <span className="text-xs text-muted-foreground">é a base</span>
                      ) : contra ? (
                        <span className="inline-flex items-baseline gap-2">
                          <DiferencaBase pontos={contra.pontos} compacto />
                          <span className="text-xs tabular-nums text-muted-foreground" title="cenários ganhos / perdidos para a base">
                            +{contra.ganhos} / −{contra.perdas}
                          </span>
                        </span>
                      ) : (
                        <span className="text-muted-foreground">—</span>
                      )}
                    </TableCell>
                  </TableRow>
                )
              })}
            </Fragment>
          ))}
        </TableBody>
      </Table>
      {analise.base?.referencia && (
        <p className="pt-2 text-xs text-muted-foreground">
          * a base veio da referência embutida: os tempos dela (p95, 1º token, tok/s) são da máquina em que foi medida, não desta. O acerto e a pontuação valem em
          qualquer máquina.
        </p>
      )}
    </div>
  )
}
