// Animação (docs/ANIMACAO.md): o vídeo de uma pessoa vira esqueleto animado, e dele vai para o personagem no Blender. Sempre neste
// computador.
import { lazy, Suspense, useState } from 'react'
import { Link } from 'react-router-dom'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Download, Eye, FolderOpen, PersonStanding, RotateCcw, Square, Trash2 } from 'lucide-react'
import { Badge, Button, Card, CardContent, CardHeader, CardTitle, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, cn } from '@evmach/ui'
import { api, mensagemDeErro, urlMovimento } from '@/api/cliente'
import type { Blender, ModeloMovimento, PedidoMovimento, TarefaMovimento } from '@/api/tipos'
import { LevarAoBlender } from '@/components/movimento/LevarAoBlender'
import { NovoMovimento } from '@/components/movimento/NovoMovimento'
import { inicial, terminou } from '@/components/movimento/pedido'
import { PadraoAtual } from '@/components/Padroes'
import { ms, num } from '@/lib/formato'

const Esqueleto = lazy(() => import('@/components/movimento/Esqueleto'))

const ESTADOS: Record<TarefaMovimento['estado'], { rotulo: string; classe: string }> = {
  na_fila: { rotulo: 'na fila', classe: 'border-info/30 bg-info-muted text-info' },
  gerando: { rotulo: 'extraindo', classe: 'border-info/30 bg-info-muted text-info' },
  pronta: { rotulo: 'pronta', classe: 'border-success/30 bg-success-muted text-success' },
  erro: { rotulo: 'erro', classe: 'border-destructive/40 bg-destructive/10 text-destructive' },
  cancelada: { rotulo: 'cancelada', classe: 'border-border bg-muted text-muted-foreground' },
  interrompida: { rotulo: 'interrompida', classe: 'border-warning/30 bg-warning-muted text-warning' },
}

/** Abaixo disto, a pessoa costuma estar cortada, longe ou escondida. */
const CONFIANCA_BAIXA = 0.5

function resumo(p: PedidoMovimento, modelo?: ModeloMovimento): string {
  return [
    modelo?.nome ?? p.modelo,
    `${num(p.inicio_s)} a ${num(p.inicio_s + p.duracao_s)} s do vídeo`,
    `${p.fps} quadros por segundo`,
    p.no_lugar && 'no lugar',
    p.repetir && 'emendada para repetir',
  ]
    .filter(Boolean)
    .join(' · ')
}

function Tarefa({ t, modelo, blenders, nova, aoRepetir }: { t: TarefaMovimento; modelo?: ModeloMovimento; blenders: Blender[]; nova: boolean; aoRepetir: (p: PedidoMovimento) => void }) {
  const qc = useQueryClient()
  const [erro, setErro] = useState('')
  const [aberto, setAberto] = useState<'' | 'apagar' | 'blender'>('')
  const [ver, setVer] = useState(nova)
  const fazer = async (f: () => Promise<unknown>) => {
    setErro('')
    try {
      await f()
      await qc.invalidateQueries({ queryKey: ['movimento'] })
    } catch (e) {
      setErro(mensagemDeErro(e))
    }
  }
  const pronta = t.estado === 'pronta'
  return (
    <li className={cn('space-y-2 rounded-md border border-border p-3', nova && 'ring-2 ring-primary')}>
      <div className="flex gap-3">
        {pronta && <img src={urlMovimento(t.id, 'capa.jpg')} alt="" className="h-20 w-28 shrink-0 rounded object-cover" />}
        <div className="min-w-0 space-y-1">
          <div className="flex flex-wrap items-center gap-2 text-sm">
            <b className="break-words">{t.pedido.nome}</b>
            <Badge variant="outline" className={ESTADOS[t.estado].classe}>
              {ESTADOS[t.estado].rotulo}
            </Badge>
          </div>
          <p className="text-xs text-muted-foreground">
            {new Date(t.criada_ms).toLocaleString('pt-BR')} · pedida por {t.origem === 'painel' ? 'você, nesta tela' : 'outro programa'}
            {t.fim_ms > 0 && t.inicio_ms > 0 && ` · ${ms(t.fim_ms - t.inicio_ms)}`}
          </p>
          <p className="text-xs text-muted-foreground">{resumo(t.pedido, modelo)}</p>
          {pronta && (
            <p className={cn('text-xs', t.confianca < CONFIANCA_BAIXA ? 'text-warning' : 'text-muted-foreground')}>
              {t.quadros} quadros · confiança de {Math.round(t.confianca * 100)}%
              {t.confianca < CONFIANCA_BAIXA && ': a pessoa aparece cortada, longe ou escondida em parte do trecho. Confira a prévia.'}
            </p>
          )}
        </div>
      </div>
      {!terminou(t) && (
        <div className="space-y-1" role="status">
          <div className="h-1.5 w-full overflow-hidden rounded bg-muted">
            <div className="h-1.5 rounded bg-primary transition-all" style={{ width: `${t.progresso * 100}%` }} />
          </div>
          <p className="text-xs text-muted-foreground">
            {t.etapa}
            {t.estado === 'gerando' && ` · ${Math.round(t.progresso * 100)}%`}
          </p>
        </div>
      )}
      {t.erro && <p className={cn('text-sm', t.estado === 'erro' ? 'text-destructive' : 'text-muted-foreground')}>{t.erro}</p>}
      {pronta && ver && (
        <Suspense fallback={<p className="text-sm text-muted-foreground">abrindo a prévia…</p>}>
          <Esqueleto url={urlMovimento(t.id, 'movimento.glb')} />
        </Suspense>
      )}
      {erro && <p className="text-sm text-destructive">{erro}</p>}
      <div className="flex flex-wrap gap-2">
        {pronta && (
          <>
            <Button size="sm" onClick={() => setAberto('blender')}>
              <PersonStanding className="h-4 w-4" /> Levar ao Blender
            </Button>
            <Button variant="outline" size="sm" onClick={() => setVer(!ver)}>
              <Eye className="h-4 w-4" /> {ver ? 'Fechar a prévia' : 'Ver'}
            </Button>
            {['glb', 'bvh'].map((e) => (
              <Button key={e} asChild variant="outline" size="sm">
                <a href={urlMovimento(t.id, `movimento.${e}`)} download={`${t.pedido.nome}.${e}`}>
                  <Download className="h-4 w-4" /> .{e}
                </a>
              </Button>
            ))}
          </>
        )}
        {t.pedido.video && (
          <Button variant="outline" size="sm" onClick={() => aoRepetir(t.pedido)}>
            <RotateCcw className="h-4 w-4" /> Repetir os ajustes
          </Button>
        )}
        <Button variant="outline" size="sm" onClick={() => void fazer(() => api.abrirPastaMovimento(t.id))}>
          <FolderOpen className="h-4 w-4" /> Abrir a pasta
        </Button>
        {terminou(t) ? (
          <Button variant="outline" size="sm" onClick={() => setAberto('apagar')}>
            <Trash2 className="h-4 w-4" /> Apagar
          </Button>
        ) : (
          <Button variant="outline" size="sm" onClick={() => void fazer(() => api.cancelarMovimento(t.id))}>
            <Square className="h-4 w-4" /> Cancelar
          </Button>
        )}
      </div>
      {aberto === 'blender' && <LevarAoBlender t={t} blenders={blenders} aoFechar={() => setAberto('')} />}
      <Dialog open={aberto === 'apagar'} onOpenChange={(o) => !o && setAberto('')}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Apagar esta animação?</DialogTitle>
            <DialogDescription>O seu vídeo e os arquivos que você já gravou pelo Blender ficam. Não dá para desfazer.</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setAberto('')}>
              Manter
            </Button>
            <Button
              variant="destructive"
              onClick={() => {
                setAberto('')
                void fazer(() => api.apagarMovimento(t.id))
              }}
            >
              Apagar
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </li>
  )
}

export default function AnimacaoPage() {
  const [pedido, setPedido] = useState<PedidoMovimento>(inicial)
  const [nova, setNova] = useState('')
  const { data, error } = useQuery({
    queryKey: ['movimento'],
    queryFn: api.movimento,
    // acompanha de perto só enquanto há algo andando
    refetchInterval: (q) => (q.state.data?.tarefas.some((t) => !terminou(t)) ? 1000 : 10_000),
  })
  if (error) return <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>
  if (!data) return <p className="text-sm text-muted-foreground">carregando…</p>
  const { modelos, tarefas, blenders } = data
  return (
    <div className="space-y-4">
      <div>
        <h1 className="text-xl font-semibold">Animação</h1>
        <p className="text-sm text-muted-foreground">Um vídeo de uma pessoa vira animação para o seu personagem. Tudo acontece neste computador: o vídeo não sai daqui.</p>
      </div>
      <PadraoAtual funcao="movimento" />
      {!modelos.some((m) => m.baixado) && (
        <p className="rounded-md border border-warning/30 bg-warning-muted px-3 py-2 text-sm text-warning">
          Nenhum modelo de movimento está baixado.{' '}
          <Link to="/modelos?aba=locais&funcao=animacao" className="underline">
            Baixar em Modelos
          </Link>
        </p>
      )}
      <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)]">
        <NovoMovimento modelos={modelos} pedido={pedido} aoMudar={setPedido} aoCriar={setNova} />
        <Card>
          <CardHeader className="pb-2">
            <CardTitle className="text-base">Suas animações ({tarefas.filter((t) => t.estado === 'pronta').length})</CardTitle>
          </CardHeader>
          <CardContent>
            {!tarefas.length && (
              <p className="flex flex-col items-center gap-2 p-10 text-center text-sm text-muted-foreground">
                <PersonStanding className="h-8 w-8" /> As animações ficam aqui, só neste computador.
              </p>
            )}
            <ul className="space-y-3">
              {tarefas.map((t) => (
                <Tarefa key={t.id} t={t} modelo={modelos.find((m) => m.id === t.pedido.modelo)} blenders={blenders} nova={t.id === nova} aoRepetir={setPedido} />
              ))}
            </ul>
          </CardContent>
        </Card>
      </div>
    </div>
  )
}
