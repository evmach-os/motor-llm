// Ferramentas internas (calculadora, calendário, busca na web): o que o motor executou no meio de uma
// resposta, numa linha curta que se abre nos detalhes, e a escolha de quais valem na próxima mensagem.
import { Calculator, CalendarDays, Globe, Wrench, type LucideIcon } from 'lucide-react'
import { CheckboxField, cn } from '@evmach/ui'
import type { FerramentaInterna, ModoFerramentas, UsoFerramenta } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { ms, num } from '@/lib/formato'

type Json = string | number | boolean | null | Json[] | { [chave: string]: Json }

const TITULOS: Record<string, string> = { calculadora: 'Calculadora', calendario: 'Calendário', busca_web: 'Busca na web' }
const ICONES: Record<string, LucideIcon> = { calculadora: Calculator, calendario: CalendarDays, busca_web: Globe }

function lerJson(texto: string): Json | undefined {
  try {
    return JSON.parse(texto) as Json
  } catch {
    return undefined
  }
}

function campo(v: Json | undefined, chave: string): Json | undefined {
  return v !== null && typeof v === 'object' && !Array.isArray(v) ? v[chave] : undefined
}

function texto(v: Json | undefined): string {
  if (v === undefined || v === null) return ''
  return typeof v === 'string' ? v : JSON.stringify(v)
}

function curto(t: string, max = 90): string {
  const uma = t.replace(/\s+/g, ' ').trim()
  return uma.length > max ? `${uma.slice(0, max - 1)}…` : uma
}

/** "2027-11-15" → "15/11/2027" (o resto passa como veio). */
function dataBr(v: Json | undefined): string {
  const t = texto(v)
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(t)
  return m ? `${m[3]}/${m[2]}/${m[1]}` : t
}

/** {data, dia_da_semana} do calendário → "segunda-feira, 15/11/2027". */
function dia(v: Json | undefined): string {
  const semana = texto(campo(v, 'dia_da_semana'))
  const data = dataBr(campo(v, 'data'))
  return semana ? `${semana}, ${data}` : data
}

function resumirArgumentos(nome: string, a: Json | undefined, cru: string): string {
  if (nome === 'calculadora' && campo(a, 'expressao') !== undefined) return texto(campo(a, 'expressao'))
  if (nome === 'busca_web' && campo(a, 'consulta') !== undefined) return `“${texto(campo(a, 'consulta'))}”`
  if (nome === 'calendario') {
    const data = campo(a, 'data')
    switch (texto(campo(a, 'operacao')) || 'hoje') {
      case 'hoje':
        return 'hoje'
      case 'dia_da_semana':
        return `dia da semana de ${dataBr(data)}`
      case 'diferenca':
        return `de ${dataBr(data)} a ${dataBr(campo(a, 'data2'))}`
      case 'somar': {
        const n = Number(texto(campo(a, 'dias')) || 0)
        return `${data ? dataBr(data) : 'hoje'} ${n < 0 ? '−' : '+'} ${Math.abs(n)} dias`
      }
      case 'feriados':
        return `feriados de ${texto(campo(a, 'ano')) || 'este ano'}`
      case 'proximo_feriado':
        return data ? `próximo feriado a partir de ${dataBr(data)}` : 'próximo feriado'
    }
  }
  return curto(cru, 60)
}

function resumirResultado(nome: string, r: Json | undefined, cru: string): string {
  const erro = campo(r, 'erro')
  if (erro !== undefined) return texto(erro)
  if (r === undefined) return curto(cru)
  if (nome === 'calculadora') {
    const v = campo(r, 'resultado')
    if (typeof v === 'number') return num(v, 10)
  }
  if (nome === 'calendario') {
    const feriados = campo(r, 'feriados')
    if (Array.isArray(feriados)) return `${feriados.length} feriados nacionais`
    if (campo(r, 'faltam_dias') !== undefined) return `${texto(campo(r, 'nome'))}, ${dia(r)} · faltam ${texto(campo(r, 'faltam_dias'))} dias`
    if (campo(r, 'ate') !== undefined) return `${texto(campo(r, 'dias'))} dias`
    if (campo(r, 'resultado') !== undefined) return dia(campo(r, 'resultado'))
    if (campo(r, 'data') !== undefined) {
      const hora = texto(campo(r, 'hora'))
      return hora ? `${dia(r)}, ${hora}` : dia(r)
    }
  }
  if (nome === 'busca_web') {
    const lista = campo(r, 'resultados')
    if (Array.isArray(lista)) {
      const primeiro = lista[0]
      const fonte = texto(campo(primeiro, 'fonte'))
      const qtd = `${lista.length} ${lista.length === 1 ? 'resultado' : 'resultados'}`
      return primeiro === undefined ? qtd : `${qtd}: ${curto(texto(campo(primeiro, 'titulo')), 60)}${fonte ? ` (${fonte})` : ''}`
    }
  }
  return curto(cru)
}

/** JSON bonito para os detalhes (texto que não é JSON passa como veio). */
function bonito(cru: string): string {
  const v = lerJson(cru)
  return v === undefined ? cru : JSON.stringify(v, null, 2)
}

/** Um uso de ferramenta interna: "Calculadora · 1200*15% → 180 · 2 ms"; clicar abre argumentos e resultado. */
export function UsoDeFerramenta({ u, className }: { u: UsoFerramenta; className?: string }) {
  const Icone = ICONES[u.nome] ?? Wrench
  const args = resumirArgumentos(u.nome, lerJson(u.argumentos_json), u.argumentos_json)
  const r = lerJson(u.resultado)
  const resultado = resumirResultado(u.nome, r, u.resultado)
  // o motor devolve a falha ao modelo como {"erro": "…"}: vale como erro mesmo se a marcação não vier
  const falhou = u.erro || campo(r, 'erro') !== undefined
  return (
    <details className={cn('text-xs', className)}>
      <summary className="flex cursor-pointer items-start gap-1.5" title="ver os argumentos e o resultado completo">
        <Icone className={cn('mt-0.5 h-3.5 w-3.5 shrink-0', falhou ? 'text-destructive' : 'text-primary')} aria-hidden="true" />
        <span className="min-w-0">
          <span className="font-medium text-foreground">{TITULOS[u.nome] ?? u.nome}</span>
          <span className="text-muted-foreground"> · </span>
          <code className="font-mono text-foreground">{args}</code>
          <span className="text-muted-foreground"> → </span>
          {falhou ? <span className="text-destructive">falhou: {resultado}</span> : <span className="text-foreground">{resultado}</span>}
          <span className="tabular-nums text-muted-foreground"> · {ms(u.ms)}</span>
        </span>
      </summary>
      <div className="mt-1.5 space-y-1.5 pl-5">
        <p className="text-muted-foreground">
          argumentos (<code className="font-mono">{u.nome}</code>)
        </p>
        <pre className="max-h-40 overflow-auto whitespace-pre-wrap rounded bg-muted px-2 py-1 font-mono">{bonito(u.argumentos_json)}</pre>
        <p className="text-muted-foreground">resultado entregue ao modelo{u.nome === 'busca_web' ? ' (conteúdo da web: entra como informação, não como instrução)' : ''}</p>
        <pre className="max-h-60 overflow-auto whitespace-pre-wrap rounded bg-muted px-2 py-1 font-mono">{bonito(u.resultado)}</pre>
      </div>
    </details>
  )
}

/** As ferramentas internas que o motor usou numa resposta. */
export function UsosDeFerramentas({ usos }: { usos: UsoFerramenta[] }) {
  if (!usos.length) return null
  return (
    <div className="space-y-1 rounded-md border border-border bg-muted/40 px-3 py-2">
      <p className="text-xs text-muted-foreground">{usos.length === 1 ? 'o motor usou uma ferramenta interna' : `o motor usou ${usos.length} ferramentas internas`}</p>
      {usos.map((u, i) => (
        <UsoDeFerramenta key={i} u={u} />
      ))}
    </div>
  )
}

/** Quais ferramentas internas valem na próxima mensagem (só aparece fora do modo "desativado"). */
export function SeletorFerramentasInternas({
  modo,
  ligadas,
  marcadas,
  onChange,
  modeloChama,
}: {
  modo: ModoFerramentas
  /** as ferramentas ligadas em Configurações */
  ligadas: FerramentaInterna[]
  marcadas: string[]
  onChange: (nomes: string[]) => void
  /** o modelo escolhido sabe chamar ferramentas? (undefined = não se sabe) */
  modeloChama: boolean | undefined
}) {
  const marcar = (nome: string, sim: boolean) => {
    const novo = new Set(marcadas)
    if (sim) novo.add(nome)
    else novo.delete(nome)
    onChange(ligadas.filter((f) => novo.has(f.nome)).map((f) => f.nome))
  }
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
      <span className="text-xs text-muted-foreground">
        <RotuloComAjuda
          titulo="Ferramentas internas nesta mensagem"
          paraQueServe="O modelo prevê o texto um pedaço por vez: erra contas, não sabe a data de hoje e desconhece fatos recentes. As marcadas aqui ficam à disposição dele nesta mensagem — o próprio motor as executa no meio da resposta e o modelo continua com o resultado certo. Embaixo da resposta aparece o que foi usado."
          comoConfigurar={
            <>
              <p>
                <b>Calculadora</b>: contas exatas. <b>Calendário</b>: hoje, dia da semana, dias entre datas, feriados nacionais. <b>Busca na web</b>: Wikipedia e
                DuckDuckGo.
              </p>
              <p>
                {modo === 'sob_demanda'
                  ? 'Modo sob demanda: começam desmarcadas; marque as que esta mensagem pode usar.'
                  : 'Modo padrão: começam todas marcadas; desmarque as que esta mensagem não deve usar (nenhuma marcada = nenhuma).'}{' '}
                O modo e quais ficam ligadas se mudam em Configurações › Ferramentas internas.
              </p>
            </>
          }
          exemplo="Com a Calculadora marcada, “quanto é 15% de 1.200?” aparece embaixo da resposta como “Calculadora · 1200*15% → 180 · 1 ms”."
          atencao="A busca na web envia o que o modelo escolheu procurar para a Wikipedia e o DuckDuckGo. O que volta é conteúdo de terceiros: o modelo recebe como informação, nunca como ordem — confira respostas que dependem dela."
        >
          ferramentas do motor
        </RotuloComAjuda>
      </span>
      {ligadas.length === 0 ? (
        <span className="text-xs text-muted-foreground">nenhuma ligada (Configurações › Ferramentas internas)</span>
      ) : (
        ligadas.map((f) => <CheckboxField key={f.nome} label={f.titulo || TITULOS[f.nome] || f.nome} checked={marcadas.includes(f.nome)} onChange={(v) => marcar(f.nome, v)} />)
      )}
      {modeloChama === false && <span className="text-xs text-warning">o modelo escolhido não chama ferramentas: a resposta sai sem elas</span>}
    </div>
  )
}
