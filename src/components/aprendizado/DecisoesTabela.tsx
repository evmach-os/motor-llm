// As últimas decisões de uma tarefa (da mais nova para a mais antiga): uma linha curta por decisão, que se
// abre na situação inteira, nas opções (palpite do modelo × final), na recompensa com as partes e na nota.
import { Fragment, useState } from 'react'
import { ChevronDown, ChevronRight } from 'lucide-react'
import { Badge, Table, TableBody, TableCell, TableHead, TableHeader, TableRow, cn } from '@evmach/ui'
import type { DecisaoRegistrada, ParteRecompensa } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { ms } from '@/lib/formato'
import { AJUDA_ESTADO, AJUDA_EXPERIENCIAS } from './ajudas'
import { BarrasOpcoes } from './BarrasOpcoes'
import { ESTADOS, comSinal, dataHora, haQuanto, textoParte } from './formato'
import { Porque } from './Porque'

export function SeloEstado({ estado }: { estado: DecisaoRegistrada['estado'] }) {
  const e = ESTADOS[estado] ?? ESTADOS.aberta
  return (
    <Badge variant="outline" className={e.classe} title={e.explicacao}>
      {e.rotulo}
    </Badge>
  )
}

/** As partes da recompensa: "matou_hostil +3 · creeper #77", uma por linha. */
export function PartesRecompensa({ partes }: { partes: ParteRecompensa[] }) {
  if (!partes.length) return null
  return (
    <ul className="space-y-0.5 text-xs">
      {partes.map((p, i) => (
        <li key={i}>
          <code className="font-mono">{p.impacto}</code> <span className={cn('tabular-nums', p.valor < 0 ? 'text-destructive' : 'text-foreground')}>{comSinal(p.valor)}</span>
          {p.detalhe && <span className="text-muted-foreground"> · {p.detalhe}</span>}
        </li>
      ))}
    </ul>
  )
}

/** A recompensa como a linha curta mostra: aberta com partes = prévia; ignorada/expirada não têm. */
function Recompensa({ d }: { d: DecisaoRegistrada }) {
  if (d.estado === 'ignorada' || d.estado === 'expirada') return <span className="text-muted-foreground">—</span>
  if (d.estado === 'aberta') {
    if (!d.partes.length) return <span className="text-muted-foreground">esperando</span>
    return (
      <span className="text-muted-foreground" title="parciais: só uma prévia, o final traz o total">
        prévia {comSinal(d.partes.reduce((s, p) => s + p.valor, 0))}
      </span>
    )
  }
  return <span className={cn('font-medium tabular-nums', d.recompensa < 0 && 'text-destructive')}>{comSinal(d.recompensa)}</span>
}

function Detalhe({ d }: { d: DecisaoRegistrada }) {
  return (
    <div className="grid gap-4 py-2 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)]">
      <div className="min-w-0 space-y-3">
        <div className="space-y-1">
          <p className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">situação</p>
          <p className="whitespace-pre-wrap text-sm">{d.situacao || '—'}</p>
        </div>
        <div className="space-y-1">
          <p className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">recompensa</p>
          <p className="text-sm">
            <Recompensa d={d} /> <SeloEstado estado={d.estado} />
            <span className="ml-2 text-xs text-muted-foreground">{ESTADOS[d.estado]?.explicacao}</span>
          </p>
          <PartesRecompensa partes={d.partes} />
          {d.nota && <p className="text-sm text-muted-foreground">“{d.nota}”</p>}
        </div>
        <p className="text-xs text-muted-foreground">
          decisão <code className="font-mono">{d.decisao_id}</code> · {dataHora(d.instante_unix_ms)} · cálculo {ms(d.ms_calculo)} · {d.experiencias}{' '}
          {d.experiencias === 1 ? 'experiência parecida' : 'experiências parecidas'}
        </p>
      </div>
      <div className="min-w-0 space-y-4">
        <BarrasOpcoes final={d.probabilidades} llm={d.probabilidades_llm} escolhida={d.escolhida} explorou={d.explorou} />
        <Porque d={d} />
      </div>
    </div>
  )
}

/** Quanto o resultado mexeu no valor da escolhida, na linha curta. */
function Mudanca({ d }: { d: DecisaoRegistrada }) {
  if (d.estado !== 'aprendida') return <span className="text-muted-foreground">—</span>
  if (d.valor_depois === null || d.valor_depois === undefined) return <span className="text-xs text-muted-foreground">não registrado</span>
  return (
    <span className="whitespace-nowrap tabular-nums" title="O valor aprendido da escolhida nesta situação, antes e depois deste resultado">
      {d.valor_antes === null || d.valor_antes === undefined ? 'sem dados' : comSinal(d.valor_antes)} → {comSinal(d.valor_depois)}
    </span>
  )
}

export function DecisoesTabela({ decisoes, agora }: { decisoes: DecisaoRegistrada[]; agora: number }) {
  const [abertas, setAbertas] = useState<Set<string>>(new Set())
  const alternar = (id: string) =>
    setAbertas((atual) => {
      const n = new Set(atual)
      if (n.has(id)) n.delete(id)
      else n.add(id)
      return n
    })
  if (!decisoes.length) return <p className="text-sm text-muted-foreground">Nenhuma decisão registrada nesta tarefa.</p>
  return (
    <Table>
      <TableHeader>
        <TableRow>
          <TableHead className="w-8" />
          <TableHead>quando</TableHead>
          <TableHead>situação</TableHead>
          <TableHead>escolhida</TableHead>
          <TableHead>recompensa</TableHead>
          <TableHead>mudança do valor</TableHead>
          <TableHead>
            <RotuloComAjuda {...AJUDA_ESTADO}>estado</RotuloComAjuda>
          </TableHead>
          <TableHead className="text-right">
            <RotuloComAjuda {...AJUDA_EXPERIENCIAS}>parecidas</RotuloComAjuda>
          </TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {decisoes.map((d) => {
          const aberta = abertas.has(d.decisao_id)
          return (
            <Fragment key={d.decisao_id}>
              <TableRow className="cursor-pointer" onClick={() => alternar(d.decisao_id)}>
                <TableCell>
                  <button
                    type="button"
                    aria-expanded={aberta}
                    aria-label={`${aberta ? 'Fechar' : 'Abrir'} a decisão ${d.decisao_id}`}
                    className="inline-flex h-6 w-6 items-center justify-center rounded text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    onClick={(e) => {
                      e.stopPropagation()
                      alternar(d.decisao_id)
                    }}
                  >
                    {aberta ? <ChevronDown className="h-4 w-4" /> : <ChevronRight className="h-4 w-4" />}
                  </button>
                </TableCell>
                <TableCell className="text-xs tabular-nums text-muted-foreground" title={dataHora(d.instante_unix_ms)}>
                  {haQuanto(d.instante_unix_ms, agora)}
                </TableCell>
                {/* a situação ocupa a sobra da largura e corta com reticências: `w-full max-w-0` na célula faz a tabela caber
                    no cartão (sem isso, ela cresce com o texto e as colunas da direita somem na rolagem lateral) */}
                <TableCell className="w-full max-w-0">
                  <div className="truncate" title={d.situacao}>
                    {d.situacao}
                  </div>
                </TableCell>
                <TableCell>
                  <span className="inline-flex items-center gap-1.5">
                    <code className="font-mono">{d.escolhida}</code>
                    {d.explorou && <Badge variant="info">explorou</Badge>}
                    {d.ajustes.length > 0 && (
                      <Badge variant="outline" className="border-warning/40 bg-warning-muted text-warning" title={d.ajustes.join(' · ')}>
                        ajuste manual
                      </Badge>
                    )}
                  </span>
                </TableCell>
                <TableCell>
                  <Recompensa d={d} />
                  {d.partes.length > 0 && <p className="max-w-[16rem] truncate text-xs text-muted-foreground">{d.partes.map(textoParte).join(' ; ')}</p>}
                </TableCell>
                <TableCell>
                  <Mudanca d={d} />
                </TableCell>
                <TableCell>
                  <SeloEstado estado={d.estado} />
                </TableCell>
                <TableCell className="text-right tabular-nums">{d.experiencias}</TableCell>
              </TableRow>
              {aberta && (
                <TableRow className="hover:bg-transparent">
                  <TableCell colSpan={8} className="whitespace-normal bg-muted/20">
                    <Detalhe d={d} />
                  </TableCell>
                </TableRow>
              )}
            </Fragment>
          )
        })}
      </TableBody>
    </Table>
  )
}
