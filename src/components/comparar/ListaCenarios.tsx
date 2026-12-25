// Os cenários de uma rodada: filtros (tipo, modelo, só os errados, só os que o modelo perdeu para a base) e
// uma linha por cenário que se abre no título, na entrada, na imagem, nas conferências (✓/✗ e o detalhe) e
// nas respostas do modelo e da base lado a lado, com os tempos e os tokens.
import { Fragment, useState } from 'react'
import { ChevronDown, ChevronRight, CircleCheck, CircleX, ZoomIn } from 'lucide-react'
import {
  Badge,
  Button,
  CheckboxField,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  Field,
  SelectField,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
  cn,
} from '@evmach/ui'
import { urlImagemComparacao } from '@/api/cliente'
import type { CenarioComparado } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { ms } from '@/lib/formato'
import { AJUDA_CONFERENCIAS, AJUDA_FILTRO_MODELO, AJUDA_FILTRO_TIPO, AJUDA_SO_ERRADOS, AJUDA_SO_PERDEU } from './ajudas'
import { descreverVerificacao, nomeFerramenta, pontuacao, tituloTipo, tokS, type Analise } from './formato'

/** Quantas linhas aparecem de cada vez (350 cenários de uma vez pesam na tela). */
const PAGINA = 50

function Certo({ ok, rotulo }: { ok: boolean; rotulo?: string }) {
  return ok ? (
    <CircleCheck className="h-4 w-4 shrink-0 text-success" aria-label={rotulo ?? 'acertou'} />
  ) : (
    <CircleX className="h-4 w-4 shrink-0 text-destructive" aria-label={rotulo ?? 'errou'} />
  )
}

/** A miniatura da imagem do cenário; clicando, abre grande num diálogo de tamanho fixo. */
function ImagemCenario({ nome, titulo }: { nome: string; titulo: string }) {
  const [aberta, setAberta] = useState(false)
  const [falhou, setFalhou] = useState(false)
  if (falhou) return <p className="text-xs text-destructive">Não deu para carregar a imagem {nome}.</p>
  return (
    <>
      <button
        type="button"
        className="group relative inline-block rounded-md border border-border focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        onClick={() => setAberta(true)}
        aria-label={`Ampliar a imagem ${nome}`}
      >
        <img src={urlImagemComparacao(nome)} alt={`imagem do cenário: ${titulo}`} className="h-28 w-auto max-w-[14rem] rounded-md object-contain" onError={() => setFalhou(true)} />
        <span className="absolute bottom-1 right-1 rounded bg-background/80 p-0.5 text-muted-foreground group-hover:text-foreground" aria-hidden="true">
          <ZoomIn className="h-3.5 w-3.5" />
        </span>
      </button>
      <Dialog open={aberta} onOpenChange={setAberta}>
        <DialogContent className="w-[48rem] max-w-[calc(100vw-2rem)]">
          <DialogHeader>
            <DialogTitle>{titulo}</DialogTitle>
            <DialogDescription>
              <code className="font-mono">{nome}</code>
            </DialogDescription>
          </DialogHeader>
          {/* o diálogo não cresce com a imagem: ela se ajusta à caixa */}
          <div className="flex h-[60vh] items-center justify-center rounded-md bg-muted/40">
            <img src={urlImagemComparacao(nome)} alt={`imagem do cenário: ${titulo}`} className="max-h-full max-w-full object-contain" />
          </div>
        </DialogContent>
      </Dialog>
    </>
  )
}

/** A resposta de um modelo num cenário: acertou?, pontuação, tempos, tokens, ferramentas e o texto. */
function Resposta({ c, modelo, eBase, daReferencia = false }: { c: CenarioComparado | undefined; modelo: string; eBase: boolean; daReferencia?: boolean }) {
  if (!c) {
    return (
      <div className="min-w-0 space-y-1">
        <p className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">{eBase ? `base · ${modelo}` : modelo}</p>
        <p className="text-sm text-muted-foreground">Este cenário não rodou neste modelo.</p>
      </div>
    )
  }
  const conferencias = c.conferencias ?? []
  const nota = daReferencia ? ' · referência embutida (tempos de outra máquina)' : ''
  const passaram = conferencias.filter((x) => x.ok).length
  return (
    <div className="min-w-0 space-y-1.5">
      <p className="flex flex-wrap items-center gap-x-2 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
        <span className="break-all normal-case">
          {eBase ? `base · ${modelo}` : modelo}
          {nota}
        </span>
      </p>
      <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
        <Certo ok={c.acerto} />
        <span className="font-medium">{c.acerto ? 'acertou' : 'errou'}</span>
        <span className="text-xs tabular-nums text-muted-foreground">
          pontuação {pontuacao(c.pontuacao)} · {passaram} de {conferencias.length} conferências
        </span>
      </p>
      <p className="text-xs tabular-nums text-muted-foreground">
        1º token {ms(c.ttft_ms)} · resposta completa {ms(c.total_ms)} · {c.tokens} tokens · {tokS(c.tok_s)}
        {c.ferramentas?.length ? ` · usou ${c.ferramentas.map(nomeFerramenta).join(', ')}` : ''}
      </p>
      {c.erro && <p className="break-words text-sm text-destructive">{c.erro}</p>}
      <div className="max-h-64 overflow-y-auto whitespace-pre-wrap break-words rounded-md border border-border bg-background px-3 py-2 text-sm">
        {c.resposta || <span className="text-muted-foreground">(resposta vazia)</span>}
      </div>
    </div>
  )
}

function Conferencias({ c }: { c: CenarioComparado }) {
  // a conferência i é a verificação i do cenário (mesma ordem do arquivo)
  const verificar = c.verificar ?? []
  const itens = c.conferencias?.length ? c.conferencias : verificar.map((v) => ({ tipo: v.tipo, ok: false, detalhe: 'não conferida' }))
  return (
    <ul className="space-y-1 text-sm">
      {itens.map((k, i) => {
        const v = verificar[i]
        const esperado = v && v.tipo === k.tipo ? descreverVerificacao(v) : k.tipo
        return (
          <li key={i} className="flex items-start gap-2">
            <span className="mt-0.5">
              <Certo ok={k.ok} rotulo={k.ok ? 'passou' : 'não passou'} />
            </span>
            <span className="min-w-0">
              <span className="break-words">{esperado}</span>
              {k.detalhe && <span className="break-words text-muted-foreground"> — {k.detalhe}</span>}
            </span>
          </li>
        )
      })}
    </ul>
  )
}

function Detalhe({
  c,
  modelo,
  base,
  nomeBase,
  baseDaReferencia,
}: {
  c: CenarioComparado
  modelo: string
  base: CenarioComparado | undefined
  nomeBase: string
  baseDaReferencia: boolean
}) {
  const eBase = modelo === nomeBase
  return (
    <div className="space-y-4 py-2">
      <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)] toque:grid-cols-1">
        <div className="min-w-0 space-y-1">
          <p className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">entrada</p>
          <p className="whitespace-pre-wrap break-words text-sm">{c.entrada || '—'}</p>
          {c.imagem && (
            <div className="pt-1">
              <ImagemCenario nome={c.imagem} titulo={c.titulo || c.id} />
            </div>
          )}
        </div>
        <div className="min-w-0 space-y-1">
          <p className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
            <RotuloComAjuda {...AJUDA_CONFERENCIAS}>
              o que se esperava · <span className="normal-case">{modelo}</span>
            </RotuloComAjuda>
          </p>
          <Conferencias c={c} />
        </div>
      </div>
      <div className={cn('grid gap-4', !eBase && 'lg:grid-cols-2 toque:grid-cols-1')}>
        <Resposta c={c} modelo={modelo} eBase={eBase} daReferencia={eBase && baseDaReferencia} />
        {!eBase && (
          <div className="min-w-0 space-y-2">
            <Resposta c={base} modelo={nomeBase} eBase daReferencia={baseDaReferencia} />
            {base && !base.acerto && (base.conferencias?.length ?? 0) > 0 && (
              <details className="text-sm">
                <summary className="cursor-pointer text-xs text-muted-foreground hover:text-foreground">as conferências da base</summary>
                <div className="pt-1">
                  <Conferencias c={base} />
                </div>
              </details>
            )}
          </div>
        )}
      </div>
    </div>
  )
}

export function ListaCenarios({ analise, titulos }: { analise: Analise; titulos: Map<string, string> }) {
  const nomeBase = analise.base?.modelo ?? ''
  const padrao = analise.modelos.find((m) => m !== analise.base)?.modelo ?? nomeBase
  const [modelo, setModelo] = useState(padrao)
  const [tipo, setTipo] = useState('')
  const [soErrados, setSoErrados] = useState(false)
  const [soPerdeu, setSoPerdeu] = useState(false)
  const [abertos, setAbertos] = useState<Set<string>>(() => new Set())
  const [mostrar, setMostrar] = useState(PAGINA)

  const atual = analise.modelos.find((m) => m.modelo === modelo) ?? analise.modelos[0]
  const eBase = atual?.modelo === nomeBase
  const todos = atual?.cenarios ?? []
  const filtrados = todos.filter((c) => {
    if (tipo && c.tipo !== tipo) return false
    if (soErrados && c.acerto) return false
    if (soPerdeu && !eBase) {
      const b = analise.cenariosBase.get(c.id)
      if (!(b && b.acerto && !c.acerto)) return false
    }
    return true
  })
  const visiveis = filtrados.slice(0, mostrar)
  const tiposComCenario = analise.tipos.filter((t) => todos.some((c) => c.tipo === t))

  const mudarFiltro = <T,>(set: (v: T) => void) => (v: T) => {
    set(v)
    setMostrar(PAGINA)
  }
  const alternar = (id: string) =>
    setAbertos((a) => {
      const n = new Set(a)
      if (n.has(id)) n.delete(id)
      else n.add(id)
      return n
    })

  if (!atual) return <p className="text-sm text-muted-foreground">Nenhum modelo nesta rodada.</p>

  return (
    <div className="space-y-3">
      {/* os filtros numa linha só, acima da lista que eles recortam */}
      <div className="flex flex-wrap items-end gap-x-4 gap-y-2">
        <Field label={<RotuloComAjuda {...AJUDA_FILTRO_MODELO}>modelo</RotuloComAjuda>} className="w-64">
          <SelectField
            value={atual.modelo}
            onChange={mudarFiltro(setModelo)}
            className="w-full"
            options={analise.modelos.map((m) => ({ value: m.modelo, label: m.modelo === nomeBase ? `${m.modelo} (base)` : m.modelo }))}
            aria-label="Modelo dos cenários"
          />
        </Field>
        <Field label={<RotuloComAjuda {...AJUDA_FILTRO_TIPO}>tipo</RotuloComAjuda>} className="w-48">
          <SelectField
            value={tipo}
            onChange={mudarFiltro(setTipo)}
            emptyOption="todos os tipos"
            className="w-full"
            options={tiposComCenario.map((t) => ({ value: t, label: tituloTipo(t, titulos) }))}
            aria-label="Tipo dos cenários"
          />
        </Field>
        <CheckboxField label={<RotuloComAjuda {...AJUDA_SO_ERRADOS}>só os errados</RotuloComAjuda>} checked={soErrados} onChange={mudarFiltro(setSoErrados)} className="pb-2" />
        <CheckboxField
          label={<RotuloComAjuda {...AJUDA_SO_PERDEU}>só os que perdeu para a base</RotuloComAjuda>}
          checked={soPerdeu && !eBase}
          disabled={eBase || !analise.base}
          onChange={mudarFiltro(setSoPerdeu)}
          className="pb-2"
        />
      </div>
      <p className="text-xs text-muted-foreground">
        {filtrados.length} de {todos.length} cenários de {atual.modelo}
        {eBase ? ' (a base)' : ''}
      </p>

      {filtrados.length === 0 ? (
        <p className="py-4 text-sm text-muted-foreground">Nenhum cenário com estes filtros.</p>
      ) : (
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead className="w-8" />
              <TableHead className="w-8">
                <span className="sr-only">acertou</span>
              </TableHead>
              <TableHead>cenário</TableHead>
              <TableHead>tipo</TableHead>
              <TableHead className="text-right">pontuação</TableHead>
              <TableHead className="text-right">resposta completa</TableHead>
              {!eBase && <TableHead>a base</TableHead>}
            </TableRow>
          </TableHeader>
          <TableBody>
            {visiveis.map((c) => {
              const aberto = abertos.has(c.id)
              const b = analise.cenariosBase.get(c.id)
              const perdeu = !eBase && b?.acerto && !c.acerto
              const ganhou = !eBase && b && !b.acerto && c.acerto
              return (
                <Fragment key={c.id}>
                  <TableRow className="cursor-pointer" onClick={() => alternar(c.id)}>
                    <TableCell>
                      <button
                        type="button"
                        aria-expanded={aberto}
                        aria-label={`${aberto ? 'Fechar' : 'Abrir'} o cenário ${c.id}`}
                        className="inline-flex h-6 w-6 items-center justify-center rounded text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                        onClick={(e) => {
                          e.stopPropagation()
                          alternar(c.id)
                        }}
                      >
                        {aberto ? <ChevronDown className="h-4 w-4" /> : <ChevronRight className="h-4 w-4" />}
                      </button>
                    </TableCell>
                    <TableCell>
                      <Certo ok={c.acerto} />
                    </TableCell>
                    {/* `w-full max-w-0`: o título ocupa a sobra e corta com reticências (a tabela cabe no cartão) */}
                    <TableCell className="w-full max-w-0">
                      <div className="truncate" title={c.titulo}>
                        <code className="mr-2 font-mono text-xs text-muted-foreground">{c.id}</code>
                        {c.titulo}
                      </div>
                    </TableCell>
                    <TableCell className="whitespace-nowrap text-xs">{tituloTipo(c.tipo, titulos)}</TableCell>
                    <TableCell className="text-right tabular-nums">{pontuacao(c.pontuacao)}</TableCell>
                    <TableCell className="text-right tabular-nums">{ms(c.total_ms)}</TableCell>
                    {!eBase && (
                      <TableCell className="whitespace-nowrap">
                        {perdeu ? (
                          <Badge variant="outline" className="border-destructive/30 text-destructive" title="a base acertou e este modelo errou">
                            perdeu
                          </Badge>
                        ) : ganhou ? (
                          <Badge variant="outline" className="border-success/30 text-success" title="este modelo acertou e a base errou">
                            ganhou
                          </Badge>
                        ) : b ? (
                          <span className="text-xs text-muted-foreground">{b.acerto ? 'os dois acertaram' : 'os dois erraram'}</span>
                        ) : (
                          <span className="text-xs text-muted-foreground">—</span>
                        )}
                      </TableCell>
                    )}
                  </TableRow>
                  {aberto && (
                    <TableRow className="hover:bg-transparent">
                      <TableCell colSpan={eBase ? 6 : 7} className="whitespace-normal bg-muted/20">
                        <p className="pt-1 text-sm font-semibold">{c.titulo || c.id}</p>
                        <Detalhe c={c} modelo={atual.modelo} base={b} nomeBase={nomeBase} baseDaReferencia={analise.base?.referencia === true} />
                      </TableCell>
                    </TableRow>
                  )}
                </Fragment>
              )
            })}
          </TableBody>
        </Table>
      )}
      {filtrados.length > visiveis.length && (
        <Button variant="outline" size="sm" onClick={() => setMostrar((n) => n + PAGINA)}>
          Mostrar mais {Math.min(PAGINA, filtrados.length - visiveis.length)} (faltam {filtrados.length - visiveis.length})
        </Button>
      )}
    </div>
  )
}
