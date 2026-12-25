// Imagens (docs/IMAGENS.md): de um texto, ou de imagens e um texto, com prompt positivo e negativo, sempre neste computador.
import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Copy, Download, FolderOpen, Image as Icone, ImageUp, RotateCcw, Square, Trash2 } from 'lucide-react'
import { Badge, Button, Card, CardContent, CardHeader, CardTitle, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, cn } from '@evmach/ui'
import { api, mensagemDeErro, urlImagem } from '@/api/cliente'
import type { ModeloImagem, PedidoImagem, TarefaImagem } from '@/api/tipos'
import { Ferramentas, FerramentasDoArquivo } from '@/components/imagens/Ferramentas'
import { AtalhoModelos } from '@/components/modelos/Atalho'
import { NovaImagem } from '@/components/imagens/NovaImagem'
import { fazModo, lerImagem, tamanhoPara, terminou, textoDoPedido, type Entrada } from '@/components/imagens/pedido'
import { ms, num } from '@/lib/formato'

const ESTADOS: Record<TarefaImagem['estado'], { rotulo: string; classe: string }> = {
  na_fila: { rotulo: 'na fila', classe: 'border-info/30 bg-info-muted text-info' },
  gerando: { rotulo: 'gerando', classe: 'border-info/30 bg-info-muted text-info' },
  pronta: { rotulo: 'pronta', classe: 'border-success/30 bg-success-muted text-success' },
  erro: { rotulo: 'erro', classe: 'border-destructive/40 bg-destructive/10 text-destructive' },
  cancelada: { rotulo: 'cancelada', classe: 'border-border bg-muted text-muted-foreground' },
  interrompida: { rotulo: 'interrompida', classe: 'border-warning/30 bg-warning-muted text-warning' },
}

/** Uma imagem escolhida na galeria: a tarefa e o nome do arquivo (vazio = a tarefa não tem imagem). */
interface Escolha {
  id: string
  nome: string
}

const numero = (nome: string) => Number(nome.replace(/\D/g, '')) - 1

function Detalhe({ t, nome, modelo, modelos, aoUsar, aoRepetir, aoEscolher }: { t: TarefaImagem; nome: string; modelo?: ModeloImagem; modelos: ModeloImagem[]; aoUsar: (url: string) => Promise<void>; aoRepetir: (p: PedidoImagem, entradas: string[]) => Promise<void>; aoEscolher: (e: Escolha | null) => void }) {
  const qc = useQueryClient()
  const [erro, setErro] = useState('')
  const [aviso, setAviso] = useState('')
  const [apagar, setApagar] = useState(false)
  const p = t.pedido
  const fazer = async (f: () => Promise<unknown>, feito = '') => {
    setErro('')
    setAviso('')
    try {
      await f()
      setAviso(feito)
      await qc.invalidateQueries({ queryKey: ['imagens'] })
    } catch (e) {
      setErro(e instanceof DOMException ? 'O Windows não deixou copiar.' : mensagemDeErro(e))
    }
  }
  const n = nome ? numero(nome) : 0
  const recorte = p.modo === 'recorte'
  const itens: [string, string][] = [
    ['modelo', recorte ? 'BiRefNet (recorte)' : (modelo?.nome ?? p.modelo)],
    ...(p.largura ? ([['tamanho', `${p.largura} × ${p.altura}`]] as [string, string][]) : []),
    ...(recorte
      ? []
      : ([
          ['passos · guia', `${p.passos} · ${num(p.guia)}`],
          ['semente', String((p.semente ?? 0) + n)],
        ] as [string, string][])),
    ...(p.modo === 'imagem' ? ([['força', `${Math.round(p.forca * 100)}%`]] as [string, string][]) : []),
    [t.pedido.quantidade > 1 ? 'tempo do lote' : 'tempo', t.fim_ms && t.inicio_ms ? ms(t.fim_ms - t.inicio_ms) : '—'],
  ]
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="flex flex-wrap items-center gap-2 text-base">
          Imagem{' '}
          <Badge variant="outline" className={ESTADOS[t.estado].classe}>
            {ESTADOS[t.estado].rotulo}
          </Badge>
          <span className="text-xs font-normal text-muted-foreground">
            {new Date(t.criada_ms).toLocaleString('pt-BR')} · pedida por {t.origem === 'painel' ? 'você, nesta tela' : 'outro programa'}
          </span>
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-4">
        {!terminou(t) && (
          <div className="space-y-1" role="status">
            <div className="h-1.5 w-full overflow-hidden rounded bg-muted">
              <div className="h-1.5 rounded bg-primary transition-all" style={{ width: `${t.progresso * 100}%` }} />
            </div>
            <p className="text-xs text-muted-foreground">
              {t.etapa}
              {t.estado === 'gerando' && ` · ${Math.round(t.progresso * 100)}%`}
            </p>
            {t.estado === 'gerando' && t.progresso < 0.3 && !recorte && <p className="text-xs text-muted-foreground">A primeira imagem de cada modelo demora mais: a placa prepara o programa uma vez.</p>}
          </div>
        )}
        {t.erro && <p className={cn('text-sm', t.estado === 'erro' ? 'text-destructive' : 'text-muted-foreground')}>{t.erro}</p>}
        {nome && (
          <div className="flex justify-center rounded-md bg-muted/40">
            <img src={urlImagem(t.id, nome)} alt={p.positivo} className="max-h-[44rem] max-w-full rounded object-contain" />
          </div>
        )}
        {t.imagens.length > 1 && (
          <div className="flex flex-wrap gap-2">
            {t.imagens.map((a) => (
              <button key={a} type="button" aria-label={`Ver a imagem ${numero(a) + 1}`} aria-current={a === nome ? 'true' : undefined} onClick={() => aoEscolher({ id: t.id, nome: a })} className={cn('rounded-md border border-border p-0.5', a === nome && 'ring-2 ring-primary')}>
                <img src={urlImagem(t.id, a)} alt="" className="h-16 w-16 rounded object-cover" />
              </button>
            ))}
          </div>
        )}
        <div className="space-y-2 text-sm">
          <p className="whitespace-pre-wrap break-words rounded-md border border-border bg-muted/40 p-2">{p.positivo}</p>
          {p.negativo && (
            <p className="whitespace-pre-wrap break-words rounded-md border border-border p-2 text-muted-foreground">
              <b>evitar:</b> {p.negativo}
            </p>
          )}
        </div>
        {t.entradas.length > 0 && (
          <div className="flex flex-wrap gap-2">
            {t.entradas.map((a) => (
              <figure key={a} className="text-center text-xs text-muted-foreground">
                <img src={urlImagem(t.id, a)} alt="" className="h-24 w-24 rounded-md border border-border object-contain" />
                <figcaption>entrada {numero(a) + 1}</figcaption>
              </figure>
            ))}
          </div>
        )}
        <div className="grid grid-cols-2 gap-2 md:grid-cols-3">
          {itens.map(([r, v]) => (
            <div key={r} className="min-w-0 rounded-md border border-border px-3 py-2">
              <p className="break-words text-sm font-semibold tabular-nums">{v}</p>
              <p className="text-xs text-muted-foreground">{r}</p>
            </div>
          ))}
        </div>
        {erro && <p className="text-sm text-destructive">{erro}</p>}
        {nome && <Ferramentas modelos={modelos} pegar={async () => lerImagem(await (await fetch(urlImagem(t.id, nome))).blob(), `${t.id}-${n + 1}.png`)} aoCriar={(id) => aoEscolher({ id, nome: '' })} />}
        <div className="flex flex-wrap gap-2">
          {nome && (
            <>
              <Button asChild>
                <a href={urlImagem(t.id, nome)} download={`${t.id}-${n + 1}.png`}>
                  <Download className="h-4 w-4" /> Salvar
                </a>
              </Button>
              <Button variant="outline" onClick={() => void fazer(() => aoUsar(urlImagem(t.id, nome)), 'A imagem está no formulário.')}>
                <ImageUp className="h-4 w-4" /> Usar como entrada
              </Button>
            </>
          )}
          {!recorte && (<>
          <Button variant="outline" onClick={() => void fazer(() => navigator.clipboard.writeText(textoDoPedido(p, modelo?.nome ?? p.modelo, n)), 'Pedido copiado.')}>
            <Copy className="h-4 w-4" /> Copiar pedido
          </Button>
          <Button variant="outline" title="Põe este texto e estes ajustes no formulário" onClick={() => void fazer(() => aoRepetir({ ...p, semente: (p.semente ?? 0) + n, quantidade: 1 }, t.entradas.map((a) => urlImagem(t.id, a))), 'Os ajustes estão no formulário.')}>
            <RotateCcw className="h-4 w-4" /> Repetir os ajustes
          </Button>
          </>)}
          <Button variant="outline" onClick={() => void fazer(() => api.abrirPastaImagem(t.id))}>
            <FolderOpen className="h-4 w-4" /> Abrir a pasta
          </Button>
          {terminou(t) ? (
            <Button variant="outline" onClick={() => setApagar(true)}>
              <Trash2 className="h-4 w-4" /> Apagar
            </Button>
          ) : (
            <Button variant="outline" onClick={() => void fazer(() => api.cancelarImagem(t.id))}>
              <Square className="h-4 w-4" /> Cancelar
            </Button>
          )}
        </div>
        <p className="text-sm text-muted-foreground" role="status">
          {aviso}
        </p>
      </CardContent>
      <Dialog open={apagar} onOpenChange={setApagar}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Apagar {nome ? 'esta imagem' : 'esta tarefa'}?</DialogTitle>
            <DialogDescription>{nome && t.imagens.length > 1 ? 'As outras do mesmo lote ficam.' : 'Apaga também o pedido e as imagens de entrada guardadas com ela.'} Não dá para desfazer.</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setApagar(false)}>
              Manter
            </Button>
            <Button
              variant="destructive"
              onClick={() => {
                setApagar(false)
                void fazer(async () => {
                  await (nome ? api.apagarImagem(t.id, nome) : api.apagarTarefaImagem(t.id))
                  aoEscolher(null)
                })
              }}
            >
              Apagar
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </Card>
  )
}

function Galeria({ tarefas, atual, aoEscolher }: { tarefas: TarefaImagem[]; atual?: Escolha; aoEscolher: (e: Escolha) => void }) {
  const itens = tarefas.flatMap((t) => (t.imagens.length ? t.imagens.map((nome) => ({ t, nome })) : [{ t, nome: '' }]))
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">Galeria ({tarefas.reduce((n, t) => n + t.imagens.length, 0)})</CardTitle>
      </CardHeader>
      <CardContent>
        {!itens.length && <p className="text-sm text-muted-foreground">As imagens geradas ficam aqui, só neste computador.</p>}
        <ul className="grid grid-cols-[repeat(auto-fill,minmax(9rem,1fr))] gap-3">
          {itens.map(({ t, nome }) => (
            <li key={`${t.id}/${nome}`}>
              <button
                type="button"
                title={t.pedido.positivo}
                aria-label={`${ESTADOS[t.estado].rotulo}: ${t.pedido.positivo.slice(0, 120)}`}
                aria-current={t.id === atual?.id && nome === atual.nome ? 'true' : undefined}
                onClick={() => aoEscolher({ id: t.id, nome })}
                className={cn('block aspect-square w-full overflow-hidden rounded-md border border-border bg-muted/40 hover:opacity-90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', t.id === atual?.id && nome === atual.nome && 'ring-2 ring-primary')}
              >
                {nome ? (
                  <img src={urlImagem(t.id, nome)} alt="" loading="lazy" className="h-full w-full object-cover" />
                ) : (
                  <span className="flex h-full flex-col items-center justify-center gap-2 p-2 text-xs text-muted-foreground">
                    <Icone className="h-6 w-6" />
                    {ESTADOS[t.estado].rotulo}
                    {t.estado === 'gerando' && ` · ${Math.round(t.progresso * 100)}%`}
                  </span>
                )}
              </button>
            </li>
          ))}
        </ul>
      </CardContent>
    </Card>
  )
}

const inicial = (m: ModeloImagem): PedidoImagem => ({
  modelo: m.id,
  modo: m.texto ? 'texto' : 'referencia',
  positivo: m.positivo_sugerido,
  negativo: m.negativo_sugerido,
  largura: m.largura,
  altura: m.altura,
  passos: m.passos,
  guia: m.guia,
  forca: m.forca_padrao,
  semente: null,
  quantidade: 1,
  prioridade: 0,
})

export default function ImagensPage() {
  const [pedido, setPedido] = useState<PedidoImagem | null>(null)
  const [entradas, setEntradas] = useState<Entrada[]>([])
  const [escolha, setEscolha] = useState<Escolha | null>(null)
  const { data, error } = useQuery({
    queryKey: ['imagens'],
    queryFn: api.imagens,
    // acompanha de perto só enquanto há algo andando
    refetchInterval: (q) => (q.state.data?.tarefas.some((t) => !terminou(t)) || q.state.data?.modelos.some((m) => m.baixando || m.na_fila) ? 1000 : 10_000),
  })
  if (error) return <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>
  if (!data) return <p className="text-sm text-muted-foreground">carregando…</p>
  const { modelos, tarefas } = data
  const p = pedido ?? inicial(modelos.find((m) => m.baixado) ?? modelos[0])
  const t = tarefas.find((x) => x.id === escolha?.id) ?? tarefas[0]
  // enquanto gera não há imagem; quando fica pronta, aparece a primeira
  const nome = t ? (t.imagens.find((a) => t.id === escolha?.id && a === escolha.nome) ?? t.imagens[0] ?? '') : ''
  const nenhum = !modelos.some((m) => m.baixado)

  const abrir = async (url: string) => lerImagem(await (await fetch(url)).blob(), 'da galeria')
  const repetir = async (q: PedidoImagem, urls: string[]) => {
    setEntradas(await Promise.all(urls.map(abrir)))
    setPedido({ ...q, forca: q.forca || modelos.find((m) => m.id === q.modelo)?.forca_padrao || 0 })
  }
  const usar = async (url: string) => {
    const e = await abrir(url)
    const atual = modelos.find((m) => m.id === p.modelo) ?? modelos[0]
    const serve = (m: ModeloImagem) => m.forca || m.referencias > 0
    const m = serve(atual) ? atual : (modelos.find((x) => x.baixado && serve(x)) ?? modelos.find(serve) ?? atual)
    const modo = p.modo !== 'texto' && fazModo(m, p.modo) ? p.modo : m.forca ? 'imagem' : 'referencia'
    setEntradas([e])
    setPedido({ ...(m === atual ? p : { ...inicial(m), positivo: p.positivo }), modo, ...tamanhoPara(e, m) })
  }

  return (
    <div className="space-y-4">
      <div>
        <h1 className="text-xl font-semibold">Imagens</h1>
        <p className="text-sm text-muted-foreground">Crie uma imagem a partir de um texto, ou mude uma imagem sua. Tudo acontece neste computador: nem o texto nem as imagens saem daqui.</p>
      </div>
      <AtalhoModelos aba="imagem" falta={nenhum ? 'Para gerar, baixe antes um modelo de imagem.' : undefined} />
      <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)]">
        <div className="min-w-0 space-y-4">
          <NovaImagem modelos={modelos} pedido={p} aoMudar={setPedido} entradas={entradas} aoMudarEntradas={setEntradas} aoCriar={(id) => setEscolha({ id, nome: '' })} />
          <FerramentasDoArquivo modelos={modelos} aoCriar={(id) => setEscolha({ id, nome: '' })} />
        </div>
        <div className="min-w-0">
          {t ? (
            <Detalhe key={t.id} t={t} nome={nome} modelo={modelos.find((m) => m.id === t.pedido.modelo)} modelos={modelos} aoUsar={usar} aoRepetir={repetir} aoEscolher={setEscolha} />
          ) : (
            <Card>
              <CardContent className="flex flex-col items-center gap-2 p-10 text-center text-sm text-muted-foreground">
                <Icone className="h-8 w-8" /> A imagem gerada aparece aqui.
              </CardContent>
            </Card>
          )}
        </div>
      </div>
      <Galeria tarefas={tarefas} atual={t && { id: t.id, nome }} aoEscolher={setEscolha} />
    </div>
  )
}
