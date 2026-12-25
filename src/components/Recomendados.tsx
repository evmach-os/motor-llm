// O que se mediu de um modelo de texto nas tarefas de um NPC (decisão em JSON, tradução, fala), na máquina de referência: na
// placa e na CPU. Aparece no cartão dos recomendados da tela Modelos.
import { useState } from 'react'
import { ChevronDown, ChevronRight } from 'lucide-react'
import { Badge, cn } from '@evmach/ui'
import type { MedidaRecomendado, Recomendado } from '@/api/tipos'
import { bytes, num } from '@/lib/formato'

function segundos(ms: number | undefined): string {
  return ms === undefined ? '—' : ms < 1000 ? `${Math.round(ms)} ms` : `${num(ms / 1000)} s`
}

function Medida({ titulo, m, memoria, recomendado }: { titulo: string; m: MedidaRecomendado | null; memoria: string; recomendado: boolean }) {
  if (!m) return <p className="text-xs text-muted-foreground">{titulo}: não medido</p>
  if (m.erro) return <p className="text-xs text-muted-foreground">{titulo}: {m.erro}</p>
  return (
    <p className={cn('text-xs', recomendado ? 'font-medium text-foreground' : 'text-muted-foreground')}>
      {titulo}: decisão inteira em <b>{segundos(m.decisao_ms)}</b> · {num(m.tok_s)} tok/s{memoria && ` · ${memoria}`}
      {m.json_valido === false && ' · JSON inválido'}
    </p>
  )
}

/** Na placa: VRAM + o que fica na RAM (os Gemma deixam a tabela por camada na RAM). */
function memoriaPlaca(m: MedidaRecomendado | null): string {
  if (!m?.bytes_vram) return ''
  return `${bytes(m.bytes_vram)} na placa${m.bytes_ram ? ` + ${bytes(m.bytes_ram)} de RAM` : ''}`
}

function Respostas({ r }: { r: Recomendado }) {
  const m = r.gpu && !r.gpu.erro ? r.gpu : r.cpu
  if (!m || m.erro) return null
  return (
    <div className="mt-2 space-y-1.5 rounded-md border border-border bg-muted/40 px-3 py-2 text-xs">
      <p>
        <span className="font-medium">Decisão (JSON por esquema):</span> <code className="break-all">{m.decisao}</code>
      </p>
      <p>
        <span className="font-medium">Tradução para o inglês:</span> {m.traducao}
      </p>
      <p>
        <span className="font-medium">Fala da ferreira:</span> {m.fala}
      </p>
    </div>
  )
}

export function MedidasNpc({ r }: { r: Recomendado }) {
  const [aberto, setAberto] = useState(false)
  const naCpu = r.onde === 'cpu'
  return (
    <div className="space-y-1">
      <div className="flex flex-wrap gap-1.5">
        {r.bom_para.map((b) => (
          <Badge key={b} variant="outline" className="font-normal">
            {b}
          </Badge>
        ))}
      </div>
      <Medida titulo="Na placa" m={r.gpu} memoria={memoriaPlaca(r.gpu)} recomendado={!naCpu} />
      <Medida titulo={`Na CPU (${r.cpu?.threads_cpu ?? 7} núcleos)`} m={r.cpu} memoria={r.cpu?.bytes_ram ? `${bytes(r.cpu.bytes_ram)} de RAM` : ''} recomendado={naCpu} />
      <p className={cn('text-xs', r.ferramentas === 7 ? 'text-success' : 'text-muted-foreground')}>
        Ferramentas internas (calculadora, calendário, busca): {r.ferramentas === null ? 'não medido' : `${r.ferramentas} de 7 perguntas certas na bateria`}
      </p>
      <button type="button" aria-expanded={aberto} className="inline-flex items-center gap-1 text-xs text-primary hover:underline" onClick={() => setAberto(!aberto)}>
        {aberto ? <ChevronDown className="h-3 w-3" /> : <ChevronRight className="h-3 w-3" />} ver as respostas medidas
      </button>
      {aberto && <Respostas r={r} />}
    </div>
  )
}
