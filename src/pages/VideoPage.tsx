// Vídeo (docs/VIDEO.md): gerar de um texto ou de imagens, mudar um vídeo pelo texto e trocar a pessoa. Sempre neste computador.
import { useState } from 'react'
import { Link } from 'react-router-dom'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Clapperboard, Download, FastForward, FolderOpen, Gauge, RotateCcw, Square, Trash2 } from 'lucide-react'
import { Badge, Button, Card, CardContent, CardHeader, CardTitle, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, cn } from '@evmach/ui'
import { api, mensagemDeErro, urlVideo } from '@/api/cliente'
import type { ModeloVideo, PedidoVideo, TarefaVideo } from '@/api/tipos'
import { PadraoAtual } from '@/components/Padroes'
import { NovoVideo } from '@/components/video/NovoVideo'
import { deVideo, inicial, MODOS, terminou } from '@/components/video/pedido'
import { ms, num } from '@/lib/formato'

const ESTADOS: Record<TarefaVideo['estado'], { rotulo: string; classe: string }> = {
  na_fila: { rotulo: 'na fila', classe: 'border-info/30 bg-info-muted text-info' },
  gerando: { rotulo: 'gerando', classe: 'border-info/30 bg-info-muted text-info' },
  pronta: { rotulo: 'pronto', classe: 'border-success/30 bg-success-muted text-success' },
  erro: { rotulo: 'erro', classe: 'border-destructive/40 bg-destructive/10 text-destructive' },
  cancelada: { rotulo: 'cancelado', classe: 'border-border bg-muted text-muted-foreground' },
  interrompida: { rotulo: 'interrompido', classe: 'border-warning/30 bg-warning-muted text-warning' },
}

function resumo({ pedido: p, quadros }: TarefaVideo, modelo?: ModeloVideo): string {
  const gera = p.modo !== 'aumentar_quadros'
  return [
    modelo?.nome ?? p.modelo,
    // ao continuar, o resultado é maior que o trecho pedido
    `${num(quadros / (p.fps || 1))} s`,
    p.modo === 'continuar' && `${num(p.mais_s)} s a mais`,
    `${p.largura} × ${p.altura}`,
    `${p.fps} quadros por segundo`,
    gera && `${p.passos} passos`,
    p.modo === 'editar' && `mudar ${Math.round(p.forca * 100)}%`,
    gera && `semente ${p.semente ?? 0}`,
  ]
    .filter(Boolean)
    .join(' · ')
}

function Tarefa({ t, modelo, nova, pasta, aoRepetir }: { t: TarefaVideo; modelo?: ModeloVideo; nova: boolean; pasta: string; aoRepetir: (p: PedidoVideo) => void }) {
  const qc = useQueryClient()
  const [erro, setErro] = useState('')
  const [apagar, setApagar] = useState(false)
  const fazer = async (f: () => Promise<unknown>) => {
    setErro('')
    try {
      await f()
      await qc.invalidateQueries({ queryKey: ['video'] })
    } catch (e) {
      setErro(mensagemDeErro(e))
    }
  }
  const pronto = t.arquivos.includes('video.mp4')
  // um vídeo que veio dentro do pedido de outro programa não fica guardado: não há como repetir
  const repete = !deVideo(t.pedido.modo) || !!t.pedido.video_caminho
  // o formulário abre com este vídeo; o resto do pedido é novo
  const usar = (modo: 'continuar' | 'aumentar_quadros') =>
    aoRepetir({
      ...inicial(modo),
      video_caminho: `${pasta.replace(/[\\/]+$/, '')}\\${t.id}\\video.mp4`,
      ...(modo === 'continuar' && { positivo: t.pedido.positivo, negativo: t.pedido.negativo, modelo: modelo?.modos.includes('continuar') ? modelo.id : '' }),
    })
  return (
    <li className={cn('space-y-2 rounded-md border border-border p-3', nova && 'ring-2 ring-primary')}>
      <div className="flex flex-wrap items-center gap-2 text-sm">
        <Badge variant="outline">{MODOS.find((x) => x.value === t.pedido.modo)?.label}</Badge>
        <Badge variant="outline" className={ESTADOS[t.estado].classe}>
          {ESTADOS[t.estado].rotulo}
        </Badge>
        <span className="text-xs text-muted-foreground">
          {new Date(t.criada_ms).toLocaleString('pt-BR')} · pedido por {t.origem === 'painel' ? 'você, nesta tela' : 'outro programa'}
          {t.fim_ms > 0 && t.inicio_ms > 0 && ` · ${ms(t.fim_ms - t.inicio_ms)}`}
        </span>
      </div>
      {t.pedido.positivo && <p className="whitespace-pre-wrap break-words text-sm">{t.pedido.positivo}</p>}
      <p className="text-xs text-muted-foreground">{resumo(t, modelo)}</p>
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
      {pronto && (
        <video
          controls
          preload="none"
          poster={t.arquivos.includes('capa.jpg') ? urlVideo(t.id, 'capa.jpg') : undefined}
          src={urlVideo(t.id, 'video.mp4')}
          aria-label={`Vídeo: ${t.pedido.positivo.slice(0, 80) || MODOS.find((x) => x.value === t.pedido.modo)?.label}`}
          className="max-h-[28rem] w-full rounded bg-black object-contain"
        />
      )}
      {erro && <p className="text-sm text-destructive">{erro}</p>}
      <div className="flex flex-wrap gap-2">
        {pronto && (
          <Button asChild variant="outline" size="sm">
            <a href={urlVideo(t.id, 'video.mp4')} download={`${t.id}.mp4`}>
              <Download className="h-4 w-4" /> Salvar
            </a>
          </Button>
        )}
        {pronto && (
          <>
            <Button variant="outline" size="sm" onClick={() => usar('continuar')}>
              <FastForward className="h-4 w-4" /> Continuar
            </Button>
            {t.pedido.fps < 60 && (
              <Button variant="outline" size="sm" onClick={() => usar('aumentar_quadros')}>
                <Gauge className="h-4 w-4" /> Aumentar os quadros
              </Button>
            )}
          </>
        )}
        {repete && (
          <Button variant="outline" size="sm" onClick={() => aoRepetir(t.pedido)}>
            <RotateCcw className="h-4 w-4" /> Repetir os ajustes
          </Button>
        )}
        <Button variant="outline" size="sm" onClick={() => void fazer(() => api.abrirPastaVideo(t.id))}>
          <FolderOpen className="h-4 w-4" /> Abrir a pasta
        </Button>
        {terminou(t) ? (
          <Button variant="outline" size="sm" onClick={() => setApagar(true)}>
            <Trash2 className="h-4 w-4" /> Apagar
          </Button>
        ) : (
          <Button variant="outline" size="sm" onClick={() => void fazer(() => api.cancelarVideo(t.id))}>
            <Square className="h-4 w-4" /> Cancelar
          </Button>
        )}
      </div>
      <Dialog open={apagar} onOpenChange={setApagar}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Apagar este pedido?</DialogTitle>
            <DialogDescription>Apaga também o vídeo gerado. O seu vídeo original fica. Não dá para desfazer.</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setApagar(false)}>
              Manter
            </Button>
            <Button
              variant="destructive"
              onClick={() => {
                setApagar(false)
                void fazer(() => api.apagarVideo(t.id))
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

export default function VideoPage() {
  const [pedido, setPedido] = useState<PedidoVideo>(() => inicial('texto'))
  const [nova, setNova] = useState('')
  const { data, error } = useQuery({
    queryKey: ['video'],
    queryFn: api.video,
    // acompanha de perto só enquanto há algo andando
    refetchInterval: (q) => (q.state.data?.tarefas.some((t) => !terminou(t)) ? 1000 : 10_000),
  })
  if (error) return <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>
  if (!data) return <p className="text-sm text-muted-foreground">carregando…</p>
  const { modelos, tarefas, recorte, pasta } = data
  return (
    <div className="space-y-4">
      <div>
        <h1 className="text-xl font-semibold">Vídeo</h1>
        <p className="text-sm text-muted-foreground">Crie um vídeo, continue ou mude um que você já tem, troque a pessoa que aparece nele ou deixe o movimento mais liso. Tudo acontece neste computador: nada sai daqui.</p>
      </div>
      <PadraoAtual funcao="video" />
      {!modelos.some((m) => m.baixado && !m.modos.includes('aumentar_quadros')) && (
        <p className="rounded-md border border-warning/30 bg-warning-muted px-3 py-2 text-sm text-warning">
          Nenhum modelo de vídeo está baixado.{' '}
          <Link to="/modelos?aba=locais&funcao=video" className="underline">
            Baixar em Modelos
          </Link>
        </p>
      )}
      <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)]">
        <NovoVideo modelos={modelos} recorte={recorte} pedido={pedido} aoMudar={setPedido} aoCriar={setNova} />
        <Card>
          <CardHeader className="pb-2">
            <CardTitle className="text-base">Seus vídeos ({tarefas.filter((t) => t.estado === 'pronta').length})</CardTitle>
          </CardHeader>
          <CardContent>
            {!tarefas.length && (
              <p className="flex flex-col items-center gap-2 p-10 text-center text-sm text-muted-foreground">
                <Clapperboard className="h-8 w-8" /> Os vídeos ficam aqui, só neste computador.
              </p>
            )}
            <ul className="space-y-3">
              {tarefas.map((t) => (
                <Tarefa key={t.id} t={t} modelo={modelos.find((m) => m.id === t.pedido.modelo)} nova={t.id === nova} pasta={pasta} aoRepetir={(p) => {
                  setPedido({ ...p, autorizado: false })
                  window.scrollTo({ top: 0, behavior: 'smooth' })
                }} />
              ))}
            </ul>
          </CardContent>
        </Card>
      </div>
    </div>
  )
}
