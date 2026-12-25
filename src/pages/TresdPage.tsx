// Modelos 3D (docs/3D.md): gerar por texto ou imagem e texturizar, por API ou neste computador; o andamento, o resultado
// num visualizador e os arquivos. O consentimento é o mesmo dos modelos online.
import { Suspense, lazy, useState } from 'react'
import { useLocation, useSearchParams } from 'react-router-dom'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Box, Download, Feather, FolderOpen, PencilRuler, RefreshCw, Sparkles, Square, Trash2, Wind } from 'lucide-react'
import { Badge, Button, Card, CardContent, CardHeader, CardTitle, CheckboxField, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, cn } from '@evmach/ui'
import { api, mensagemDeErro, urlArquivo3d } from '@/api/cliente'
import type { Estado3dTarefa, ModeloLocal3d, Tarefa3d } from '@/api/tipos'
import { AtalhoModelos } from '@/components/modelos/Atalho'
import { PadraoAtual } from '@/components/Padroes'
import { ResumoTiras, VirarTiras } from '@/components/tresd/Cabelo'
import { NovaTarefa } from '@/components/tresd/NovaTarefa'
import { Comparacao, OtimizarPeca } from '@/components/tresd/Otimizar'
import { textoCusto } from '@/components/tresd/custo'
import { useComConsentimento } from '@/components/useComConsentimento'
import { NAO_INFORMADO, bytes, ms } from '@/lib/formato'

const Visualizador = lazy(() => import('@/components/tresd/Visualizador'))

const ESTADOS: Record<Estado3dTarefa, { rotulo: string; classe: string }> = {
  na_fila: { rotulo: 'na fila', classe: 'border-info/30 bg-info-muted text-info' },
  enviando: { rotulo: 'enviando', classe: 'border-info/30 bg-info-muted text-info' },
  gerando: { rotulo: 'gerando', classe: 'border-info/30 bg-info-muted text-info' },
  baixando: { rotulo: 'baixando', classe: 'border-info/30 bg-info-muted text-info' },
  pronta: { rotulo: 'pronta', classe: 'border-success/30 bg-success-muted text-success' },
  erro: { rotulo: 'erro', classe: 'border-destructive/40 bg-destructive/10 text-destructive' },
  cancelada: { rotulo: 'cancelada', classe: 'border-border bg-muted text-muted-foreground' },
  interrompida: { rotulo: 'interrompida', classe: 'border-warning/30 bg-warning-muted text-warning' },
}
const TIPO = { texto: 'texto → 3D', imagem: 'imagem → 3D', textura: 'texturização', refino: 'peça aperfeiçoada', otimizar: 'versão leve, para jogo', cabelo: 'cabelo em tiras' } as const
const terminou = (e: Estado3dTarefa) => ['pronta', 'erro', 'cancelada', 'interrompida'].includes(e)

function Selo({ e }: { e: Estado3dTarefa }) {
  return (
    <Badge variant="outline" className={ESTADOS[e].classe}>
      {ESTADOS[e].rotulo}
    </Badge>
  )
}

function Andamento({ t }: { t: Tarefa3d }) {
  return (
    <div className="space-y-1">
      <div className="h-1.5 w-full overflow-hidden rounded bg-muted">
        {t.progresso === null ? <div className="h-1.5 w-1/3 animate-pulse rounded bg-primary/60" /> : <div className="h-1.5 rounded bg-primary transition-all" style={{ width: `${t.progresso * 100}%` }} />}
      </div>
      <p className="text-xs text-muted-foreground">
        {t.etapa}
        {t.progresso === null ? ' (o provedor não informa quanto falta)' : ` · ${Math.round(t.progresso * 100)}%`}
      </p>
    </div>
  )
}

const FOTOS: Record<string, string> = { 'entrada.png': 'imagem enviada', 'entrada-direita.png': 'lado direito', 'entrada-costas.png': 'costas', 'entrada-esquerda.png': 'lado esquerdo', 'previa.png': 'prévia' }

function Detalhe({ t, alto, aoCriar }: { t: Tarefa3d; alto?: ModeloLocal3d; aoCriar: (id: string) => void }) {
  const qc = useQueryClient()
  const { rodar, dialogo } = useComConsentimento()
  const [aramado, setAramado] = useState(false)
  // sem escolha, a peça sem cor já abre assim
  const [formas, setFormas] = useState<boolean>()
  const semCor = !t.resumo?.texturas && t.pedido.modelo !== 'triposr'
  const [erro, setErro] = useState('')
  const [apagar, setApagar] = useState(false)
  const [otimizar, setOtimizar] = useState(false)
  const [tiras, setTiras] = useState(false)
  const semIa = t.pedido.tipo === 'otimizar' || t.pedido.tipo === 'cabelo'
  const fazer = async (f: () => Promise<unknown>) => {
    setErro('')
    try {
      await rodar(async () => void (await f()))
      await qc.invalidateQueries({ queryKey: ['3d'] })
    } catch (e) {
      setErro(mensagemDeErro(e))
    }
  }
  const texturas = t.arquivos.filter((a) => a.startsWith('textura-'))
  const itens: [string, string][] = [
    ['onde', semIa ? 'neste computador, sem IA' : t.pedido.provedor === 'local' ? `neste computador · ${t.pedido.modelo}` : `${t.pedido.provedor} · ${t.pedido.modelo}`],
    ['custo cobrado', t.pedido.provedor === 'local' ? 'sem custo' : t.custo?.origem === 'reservado' ? `${textoCusto(t.custo)} (reservado)` : textoCusto(t.custo)],
    ['custo previsto', t.estimativa ? textoCusto(t.estimativa) : t.pedido.provedor === 'local' ? 'sem custo' : NAO_INFORMADO],
    ['tempo', t.fim_ms ? ms(t.fim_ms - t.criada_ms) : '—'],
    ['triângulos', t.resumo ? t.resumo.triangulos.toLocaleString('pt-BR') : '—'],
    ['vértices', t.resumo ? t.resumo.vertices.toLocaleString('pt-BR') : '—'],
    ['tamanho', t.bytes ? bytes(t.bytes) : '—'],
  ]
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="flex flex-wrap items-center gap-2 text-base">
          {TIPO[t.pedido.tipo]} <Selo e={t.estado} />
          <span className="text-xs font-normal text-muted-foreground">
            {new Date(t.criada_ms).toLocaleString('pt-BR')} · pedido por {t.origem}
          </span>
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-4">
        {!terminou(t.estado) && <Andamento t={t} />}
        {t.erro && <p className={cn('text-sm', t.estado === 'erro' ? 'text-destructive' : 'text-muted-foreground')}>{t.erro}</p>}
        {t.estado === 'pronta' && t.otimizacao && <Comparacao t={t} o={t.otimizacao} />}
        {t.estado === 'pronta' && !t.otimizacao && (
          <>
            <Suspense fallback={<p className="text-sm text-muted-foreground">abrindo o visualizador…</p>}>
              <Visualizador key={t.id} url={urlArquivo3d(t.id, 'modelo.glb')} aramado={aramado} formas={formas} />
            </Suspense>
            <div className="flex flex-wrap items-center gap-4 text-xs text-muted-foreground">
              arraste para girar · roda para aproximar · botão direito para mover
              <CheckboxField label="destacar o relevo" checked={formas ?? semCor} onChange={setFormas} />
              <CheckboxField label="ver a malha" checked={aramado} onChange={setAramado} />
            </div>
          </>
        )}
        {t.estado === 'pronta' && t.tiras && <ResumoTiras t={t} r={t.tiras} />}
        {t.pedido.prompt && <p className="rounded-md border border-border bg-muted/40 p-2 text-sm">{t.pedido.prompt}</p>}
        <div className="grid grid-cols-2 gap-2 md:grid-cols-4">
          {itens.map(([n, v]) => (
            <div key={n} className="min-w-0 rounded-md border border-border px-3 py-2">
              <p className="break-words text-sm font-semibold tabular-nums" title={v}>
                {v}
              </p>
              <p className="text-xs text-muted-foreground">{n}</p>
            </div>
          ))}
        </div>
        <div className="flex flex-wrap gap-3">
          {[...Object.keys(FOTOS), ...texturas]
            .filter((a) => t.arquivos.includes(a))
            .map((a) => (
              <a key={a} href={urlArquivo3d(t.id, a)} download={a} className="w-28 text-center text-xs text-muted-foreground hover:text-foreground" title={`Baixar ${a}`}>
                <img src={urlArquivo3d(t.id, a)} alt={a} className="h-28 w-28 rounded-md border border-border object-contain" />
                {FOTOS[a] ?? a.replace(/^textura-|\..*$/g, '')}
              </a>
            ))}
        </div>
        {erro && <p className="text-sm text-destructive">{erro}</p>}
        <div className="flex flex-wrap gap-2">
          {t.estado === 'pronta' && (
            <Button asChild>
              <a href={urlArquivo3d(t.id, 'modelo.glb')} download={`${t.id}.glb`}>
                <Download className="h-4 w-4" /> Baixar o .glb
              </a>
            </Button>
          )}
          {t.arquivos.includes('cabelo.fbx') && (
            <Button asChild variant="outline">
              <a href={urlArquivo3d(t.id, 'cabelo.fbx')} download={`${t.id}.fbx`}>
                <Download className="h-4 w-4" /> Baixar o .fbx
              </a>
            </Button>
          )}
          {t.estado === 'pronta' && (
            <Button variant="outline" title="Abre esta peça no Blender deste computador" onClick={() => void fazer(() => api.abrirNoBlender3d(t.id))}>
              <PencilRuler className="h-4 w-4" /> Abrir no Blender
            </Button>
          )}
          {t.pode_aperfeicoar && (
            <Button variant="outline" disabled={!alto?.baixado} title="Mantém esta forma e refaz a superfície e a textura. A peça de agora continua na lista." onClick={() => void fazer(async () => aoCriar((await api.aperfeicoar3d(t.id)).id))}>
              <Sparkles className="h-4 w-4" /> Aperfeiçoar no alto
            </Button>
          )}
          {t.pode_otimizar && (
            <Button variant="outline" title="Faz uma versão com muito menos triângulos, igual aos olhos. A peça de agora continua na lista." onClick={() => setOtimizar(true)}>
              <Feather className="h-4 w-4" /> Otimizar para jogo
            </Button>
          )}
          {t.pode_virar_tiras && (
            <Button variant="outline" title="Só para peças que são um cabelo: troca a malha cheia por tiras com fios e ossos" onClick={() => setTiras(true)}>
              <Wind className="h-4 w-4" /> Cabelo em tiras
            </Button>
          )}
          <Button variant="outline" onClick={() => void fazer(() => api.abrirPasta3d(t.id))}>
            <FolderOpen className="h-4 w-4" /> Abrir a pasta
          </Button>
          {t.pode_retomar && (
            <Button variant="outline" title="A tarefa já existe no provedor: busca o resultado sem criar (nem pagar) outra" onClick={() => void fazer(() => api.retomar3d(t.id))}>
              <RefreshCw className="h-4 w-4" /> Buscar o resultado
            </Button>
          )}
          {terminou(t.estado) ? (
            <Button variant="outline" onClick={() => setApagar(true)}>
              <Trash2 className="h-4 w-4" /> Apagar
            </Button>
          ) : (
            <Button variant="outline" onClick={() => void fazer(() => api.cancelar3d(t.id))}>
              <Square className="h-4 w-4" /> Cancelar
            </Button>
          )}
        </div>
        {t.pode_aperfeicoar && (
          <p className="text-xs text-muted-foreground">
            {alto?.baixado
              ? 'Aperfeiçoar leva alguns minutos no TRELLIS.2 1024. Melhora a superfície, os detalhes e as cores, mas não conserta uma forma errada. Gerar direto no 1024 pode ser mais rápido.'
              : 'Para aperfeiçoar esta peça, baixe o TRELLIS.2 1024 em Modelos › Locais › Modelagem 3D.'}
          </p>
        )}
      </CardContent>
      {dialogo}
      {tiras && <VirarTiras t={t} aoFechar={() => setTiras(false)} aoCriar={aoCriar} />}
      {otimizar && <OtimizarPeca t={t} aoFechar={() => setOtimizar(false)} aoCriar={aoCriar} />}
      <Dialog open={apagar} onOpenChange={setApagar}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Apagar este modelo 3D?</DialogTitle>
            <DialogDescription>Apaga a tarefa e os arquivos dela neste computador (o modelo, as texturas e a imagem enviada). O que estiver no provedor segue o prazo dele.</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setApagar(false)}>
              Manter
            </Button>
            <Button
              variant="destructive"
              onClick={() => {
                setApagar(false)
                void fazer(() => api.apagar3d(t.id))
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

function Lista({ tarefas, atual, aoEscolher }: { tarefas: Tarefa3d[]; atual?: string; aoEscolher: (id: string) => void }) {
  if (!tarefas.length) return <p className="text-sm text-muted-foreground">Nenhum modelo gerado ainda.</p>
  return (
    <ul className="max-h-[40rem] space-y-1 overflow-y-auto">
      {tarefas.map((t) => {
        const miniatura = ['previa.png', 'entrada.png'].find((a) => t.arquivos.includes(a))
        return (
          <li key={t.id}>
            <button
              type="button"
              aria-current={t.id === atual ? 'true' : undefined}
              onClick={() => aoEscolher(t.id)}
              className={cn('flex w-full items-center gap-3 rounded-md border border-border p-2 text-left hover:bg-muted/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring', t.id === atual && 'bg-primary/5 ring-1 ring-primary/30')}
            >
              {miniatura ? <img src={urlArquivo3d(t.id, miniatura)} alt="" className="h-12 w-12 rounded object-contain" /> : <Box className="h-12 w-12 p-2 text-muted-foreground" />}
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm">{t.pedido.prompt || TIPO[t.pedido.tipo]}</span>
                <span className="block text-xs text-muted-foreground">
                  {t.pedido.provedor} · {new Date(t.criada_ms).toLocaleString('pt-BR')}
                </span>
              </span>
              <Selo e={t.estado} />
            </button>
          </li>
        )
      })}
    </ul>
  )
}

export default function TresdPage() {
  const [busca, setBusca] = useSearchParams()
  const daGaleria = (useLocation().state as { imagem?: { nome: string; url: string } } | null)?.imagem
  const { data, error } = useQuery({
    queryKey: ['3d'],
    queryFn: api.tresd,
    // acompanha de perto só enquanto há algo andando
    refetchInterval: (q) => (q.state.data?.tarefas.some((t) => !terminou(t.estado)) || q.state.data?.local.modelos.some((m) => m.baixando) ? 1000 : 10_000),
  })
  if (error) return <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>
  if (!data) return <p className="text-sm text-muted-foreground">carregando…</p>
  const atual = data.tarefas.find((t) => t.id === busca.get('tarefa')) ?? data.tarefas[0]
  return (
    <div className="space-y-4">
      <div>
        <h1 className="text-xl font-semibold">Modelos 3D</h1>
        <p className="text-sm text-muted-foreground">De um texto ou de uma imagem para um modelo .glb com textura, ou uma textura nova num modelo que você já tem.</p>
      </div>
      <PadraoAtual funcao="3d" />
      <AtalhoModelos aba="3d" online falta={data.local.modelos.some((m) => m.baixado) || data.provedores.some((p) => p.chave) ? undefined : 'Para gerar, baixe um modelo 3D ou grave a chave de um provedor.'} />
      <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(0,1.3fr)]">
        <div className="min-w-0 space-y-4">
          <NovaTarefa inicial={daGaleria} estado={data} aoCriar={(id) => setBusca({ tarefa: id })} />
          <Card>
            <CardHeader className="pb-2">
              <CardTitle className="text-base">Gerados ({data.tarefas.length})</CardTitle>
            </CardHeader>
            <CardContent>
              <Lista tarefas={data.tarefas} atual={atual?.id} aoEscolher={(id) => setBusca({ tarefa: id })} />
            </CardContent>
          </Card>
        </div>
        <div className="min-w-0">
          {atual ? (
            <Detalhe key={atual.id} t={atual} alto={data.local.modelos.find((m) => m.id === 'trellis2-1024')} aoCriar={(id) => setBusca({ tarefa: id })} />
          ) : (
            <Card>
              <CardContent className="flex flex-col items-center gap-2 p-10 text-center text-sm text-muted-foreground">
                <Box className="h-8 w-8" /> O modelo gerado aparece aqui.
              </CardContent>
            </Card>
          )}
        </div>
      </div>
    </div>
  )
}
