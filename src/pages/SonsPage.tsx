// Sons (docs/SONS.md): música e efeitos a partir de uma descrição, sempre neste computador.
import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Download, FolderOpen, Music, RotateCcw, Square, Trash2 } from 'lucide-react'
import { Badge, Button, Card, CardContent, CardHeader, CardTitle, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, cn } from '@evmach/ui'
import { api, mensagemDeErro, urlSom } from '@/api/cliente'
import type { ModeloSom, PedidoSom, TarefaSom } from '@/api/tipos'
import { AtalhoModelos } from '@/components/modelos/Atalho'
import { PadraoAtual } from '@/components/Padroes'
import { NovoSom } from '@/components/som/NovoSom'
import { inicial, terminou } from '@/components/som/pedido'
import { ms, num } from '@/lib/formato'

const ESTADOS: Record<TarefaSom['estado'], { rotulo: string; classe: string }> = {
  na_fila: { rotulo: 'na fila', classe: 'border-info/30 bg-info-muted text-info' },
  gerando: { rotulo: 'gerando', classe: 'border-info/30 bg-info-muted text-info' },
  pronta: { rotulo: 'pronto', classe: 'border-success/30 bg-success-muted text-success' },
  erro: { rotulo: 'erro', classe: 'border-destructive/40 bg-destructive/10 text-destructive' },
  cancelada: { rotulo: 'cancelado', classe: 'border-border bg-muted text-muted-foreground' },
  interrompida: { rotulo: 'interrompido', classe: 'border-warning/30 bg-warning-muted text-warning' },
}

function resumo(p: PedidoSom, modelo?: ModeloSom): string {
  return [
    modelo?.nome ?? p.modelo,
    `${num(p.segundos)} s`,
    p.bpm > 0 && `${p.bpm} bpm`,
    p.tom,
    p.letra && 'com letra',
    p.repetir && 'emendado para repetir',
    `semente ${p.semente ?? 0}`,
  ]
    .filter(Boolean)
    .join(' · ')
}

function Tarefa({ t, modelo, nova, aoRepetir }: { t: TarefaSom; modelo?: ModeloSom; nova: boolean; aoRepetir: (p: PedidoSom) => void }) {
  const qc = useQueryClient()
  const [erro, setErro] = useState('')
  const [apagar, setApagar] = useState(false)
  const fazer = async (f: () => Promise<unknown>) => {
    setErro('')
    try {
      await f()
      await qc.invalidateQueries({ queryKey: ['som'] })
    } catch (e) {
      setErro(mensagemDeErro(e))
    }
  }
  return (
    <li className={cn('space-y-2 rounded-md border border-border p-3', nova && 'ring-2 ring-primary')}>
      <div className="flex flex-wrap items-center gap-2 text-sm">
        <Badge variant="outline">{t.pedido.tipo === 'musica' ? 'música' : 'efeito'}</Badge>
        <Badge variant="outline" className={ESTADOS[t.estado].classe}>
          {ESTADOS[t.estado].rotulo}
        </Badge>
        <span className="text-xs text-muted-foreground">
          {new Date(t.criada_ms).toLocaleString('pt-BR')} · pedido por {t.origem === 'painel' ? 'você, nesta tela' : 'outro programa'}
          {t.fim_ms > 0 && t.inicio_ms > 0 && ` · ${ms(t.fim_ms - t.inicio_ms)}`}
        </span>
      </div>
      <p className="whitespace-pre-wrap break-words text-sm">{t.pedido.prompt}</p>
      {t.pedido.letra && (
        <details className="text-sm">
          <summary className="cursor-pointer text-muted-foreground">letra</summary>
          <p className="whitespace-pre-wrap break-words rounded-md border border-border bg-muted/40 p-2">{t.pedido.letra}</p>
        </details>
      )}
      <p className="text-xs text-muted-foreground">{resumo(t.pedido, modelo)}</p>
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
      {t.arquivos.map((a, i) => (
        <div key={a} className="flex flex-wrap items-center gap-2">
          <audio controls preload="none" loop={t.pedido.repetir} src={urlSom(t.id, a)} aria-label={`Som ${i + 1}: ${t.pedido.prompt.slice(0, 80)}`} className="h-9 min-w-0 flex-1" />
          <Button asChild variant="outline" size="sm">
            <a href={urlSom(t.id, a)} download={`${t.id}-${i + 1}.wav`}>
              <Download className="h-4 w-4" /> Salvar
            </a>
          </Button>
        </div>
      ))}
      {erro && <p className="text-sm text-destructive">{erro}</p>}
      <div className="flex flex-wrap gap-2">
        <Button variant="outline" size="sm" onClick={() => aoRepetir(t.pedido)}>
          <RotateCcw className="h-4 w-4" /> Repetir os ajustes
        </Button>
        <Button variant="outline" size="sm" onClick={() => void fazer(() => api.abrirPastaSom(t.id))}>
          <FolderOpen className="h-4 w-4" /> Abrir a pasta
        </Button>
        {terminou(t) ? (
          <Button variant="outline" size="sm" onClick={() => setApagar(true)}>
            <Trash2 className="h-4 w-4" /> Apagar
          </Button>
        ) : (
          <Button variant="outline" size="sm" onClick={() => void fazer(() => api.cancelarSom(t.id))}>
            <Square className="h-4 w-4" /> Cancelar
          </Button>
        )}
      </div>
      <Dialog open={apagar} onOpenChange={setApagar}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Apagar este pedido?</DialogTitle>
            <DialogDescription>Apaga também os sons dele. Não dá para desfazer.</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setApagar(false)}>
              Manter
            </Button>
            <Button
              variant="destructive"
              onClick={() => {
                setApagar(false)
                void fazer(() => api.apagarSom(t.id))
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

export default function SonsPage() {
  const [pedido, setPedido] = useState<PedidoSom | null>(null)
  const [nova, setNova] = useState('')
  const { data, error } = useQuery({
    queryKey: ['som'],
    queryFn: api.som,
    // acompanha de perto só enquanto há algo andando
    refetchInterval: (q) => (q.state.data?.tarefas.some((t) => !terminou(t)) || q.state.data?.modelos.some((m) => m.baixando) ? 1000 : 10_000),
  })
  if (error) return <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>
  if (!data) return <p className="text-sm text-muted-foreground">carregando…</p>
  const { modelos, tarefas } = data
  const p = pedido ?? inicial(modelos, 'musica')
  const nenhum = !modelos.some((m) => m.baixado)
  return (
    <div className="space-y-4">
      <div>
        <h1 className="text-xl font-semibold">Sons</h1>
        <p className="text-sm text-muted-foreground">Crie música e efeitos sonoros a partir de uma descrição. Tudo acontece neste computador: nem o texto nem os sons saem daqui.</p>
      </div>
      <div className="flex flex-wrap gap-2">
        <PadraoAtual funcao="musica" />
        <PadraoAtual funcao="efeito" />
      </div>
      <AtalhoModelos aba="audio" falta={nenhum ? 'Para gerar, baixe antes um modelo de música ou de efeitos.' : undefined} />
      <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)]">
        <NovoSom modelos={modelos} pedido={p} aoMudar={setPedido} aoCriar={setNova} />
        <Card>
          <CardHeader className="pb-2">
            <CardTitle className="text-base">Seus sons ({tarefas.reduce((n, t) => n + t.arquivos.length, 0)})</CardTitle>
          </CardHeader>
          <CardContent>
            {!tarefas.length && (
              <p className="flex flex-col items-center gap-2 p-10 text-center text-sm text-muted-foreground">
                <Music className="h-8 w-8" /> Os sons gerados ficam aqui, só neste computador.
              </p>
            )}
            <ul className="space-y-3">
              {tarefas.map((t) => (
                <Tarefa key={t.id} t={t} modelo={modelos.find((m) => m.id === t.pedido.modelo)} nova={t.id === nova} aoRepetir={setPedido} />
              ))}
            </ul>
          </CardContent>
        </Card>
      </div>
    </div>
  )
}
