// A tabela das chamadas: hora, programa que chamou, modelo/provedor, resultado, tempo e tokens. Clicar abre o detalhe.
import { useState } from 'react'
import { Badge, Button, Field, Input, SelectField, Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@evmach/ui'
import type { ResultadoPedido } from '@/api/tipos'
import { NAO_INFORMADO, ms, num } from '@/lib/formato'
import { RESULTADOS, entrada, saida, ttft } from '@/lib/medidas'
import { combina, type Linha } from './linhas'
import { SeloResultado } from './SeloResultado'

const POR_VEZ = 100

function tokens(l: Linha): string {
  const m = l.medida
  if (!m || (!m.numeros && !m.online)) return '—'
  const f = (n: number | null) => (n === null ? (m.online ? NAO_INFORMADO : '—') : n.toLocaleString('pt-BR'))
  const [e, s] = [f(entrada(m)), f(saida(m))]
  return e === s && e === NAO_INFORMADO ? NAO_INFORMADO : `${e} → ${s}`
}

export function ListaChamadas({ linhas, aoAbrir }: { linhas: Linha[]; aoAbrir: (l: Linha) => void }) {
  const [filtro, setFiltro] = useState('')
  const [resultado, setResultado] = useState('')
  const [quantas, setQuantas] = useState(POR_VEZ)
  const contagem = new Map<string, number>()
  linhas.forEach((l) => contagem.set(l.resultado ?? 'rodando', (contagem.get(l.resultado ?? 'rodando') ?? 0) + 1))
  const visiveis = linhas.filter((l) => (resultado === '' || (l.resultado ?? 'rodando') === resultado) && combina(l, filtro))
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-end gap-3">
        <Field label="procurar" className="min-w-64 flex-1">
          <Input value={filtro} onChange={(e) => setFiltro(e.target.value)} placeholder="id, programa, modelo, texto da pergunta ou da resposta, erro" aria-label="Procurar nas chamadas" />
        </Field>
        <Field label="resultado" className="w-60">
          <SelectField
            value={resultado}
            onChange={setResultado}
            emptyOption={`todos (${linhas.length})`}
            options={[
              ...(Object.keys(RESULTADOS) as ResultadoPedido[]).map((r) => ({ value: r, label: `${RESULTADOS[r].rotulo} (${contagem.get(r) ?? 0})`, hint: RESULTADOS[r].explicacao })),
              { value: 'rodando', label: `rodando (${contagem.get('rodando') ?? 0})` },
            ]}
            aria-label="Resultado"
          />
        </Field>
      </div>
      {linhas.length === 0 ? (
        <p className="text-sm text-muted-foreground">Nenhuma chamada ainda. Envie uma mensagem na Conversa.</p>
      ) : visiveis.length === 0 ? (
        <p className="text-sm text-muted-foreground">Nenhuma chamada com esse filtro.</p>
      ) : (
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>hora</TableHead>
              <TableHead>quem chamou</TableHead>
              <TableHead>modelo</TableHead>
              <TableHead>pergunta</TableHead>
              <TableHead>resultado</TableHead>
              <TableHead className="text-right">1º token</TableHead>
              <TableHead className="text-right">tempo</TableHead>
              <TableHead className="text-right">tokens</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {visiveis.slice(0, quantas).map((l) => (
              <TableRow key={l.chave} className="cursor-pointer" onClick={() => aoAbrir(l)}>
                <TableCell className="whitespace-nowrap text-xs tabular-nums">
                  <button
                    type="button"
                    className="text-primary underline-offset-4 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    aria-label={`Abrir a chamada ${l.id}`}
                    title={`${l.id} · ${new Date(l.t).toLocaleString('pt-BR')}`}
                    onClick={(e) => {
                      e.stopPropagation()
                      aoAbrir(l)
                    }}
                  >
                    {new Date(l.t).toLocaleString('pt-BR', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit' })}
                  </button>
                </TableCell>
                <TableCell className="text-xs">{l.origem || '—'}</TableCell>
                <TableCell className="text-xs">
                  {l.modelo || '—'} {l.provedor && <Badge variant="info">online</Badge>}
                </TableCell>
                <TableCell className="w-full max-w-0">
                  <div className={l.texto ? 'truncate text-xs' : 'truncate text-xs text-muted-foreground'} title={l.erro || l.texto}>
                    {l.erro && l.resultado !== 'cancelada' ? <span className="text-destructive">{l.erro}</span> : l.texto || 'não registrado'}
                  </div>
                </TableCell>
                <TableCell>
                  <SeloResultado r={l.resultado} erro={l.erro} />
                </TableCell>
                <TableCell className="text-right text-xs tabular-nums">{l.medida && ttft(l.medida) !== null ? ms(ttft(l.medida) ?? undefined) : '—'}</TableCell>
                <TableCell className="text-right text-xs tabular-nums">{l.medida?.duracao_ms ? ms(l.medida.duracao_ms) : '—'}</TableCell>
                <TableCell className="whitespace-nowrap text-right text-xs tabular-nums">{tokens(l)}</TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
      {visiveis.length > quantas && (
        <Button variant="outline" size="sm" onClick={() => setQuantas(quantas + POR_VEZ)}>
          Mostrar mais ({num(visiveis.length - quantas, 0)} restantes)
        </Button>
      )}
    </div>
  )
}
