// O formulário do vídeo para animação: o vídeo, o trecho, quem seguir e os ajustes.
import { useEffect, useState } from 'react'
import { Link } from 'react-router-dom'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Film, PersonStanding, X } from 'lucide-react'
import { Button, Card, CardContent, CardHeader, CardTitle, CheckboxField, Field, Input, SelectField } from '@evmach/ui'
import { api, mensagemDeErro, urlQuadro } from '@/api/cliente'
import type { InformacoesVideo, ModeloMovimento, PedidoMovimento } from '@/api/tipos'
import { num } from '@/lib/formato'
import { falta, fimDoTrecho } from './pedido'

/** O valor depois que a pessoa para de mexer: cada quadro mostrado é uma leitura do vídeo. */
function useParado<T>(valor: T, ms = 300): T {
  const [v, setV] = useState(valor)
  useEffect(() => {
    const t = setTimeout(() => setV(valor), ms)
    return () => clearTimeout(t)
  }, [valor, ms])
  return v
}

function Quadro({ p, aoMarcar }: { p: PedidoMovimento; aoMarcar: (x: number, y: number) => void }) {
  const url = useParado(urlQuadro(p.video, p.inicio_s))
  const [falhou, setFalhou] = useState('')
  if (falhou === url) return <p className="text-sm text-warning">Este quadro não abriu: mude um pouco o início do trecho.</p>
  return (
    <div className="relative w-fit max-w-full overflow-hidden rounded-md border border-border">
      <button
        type="button"
        className="block cursor-crosshair"
        aria-label="Quadro do início do trecho: clique sobre a pessoa a seguir"
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect()
          // pelo teclado não há ponto: fica a maior pessoa
          if (e.detail > 0) aoMarcar((e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height)
        }}
      >
        <img src={url} alt="" className="max-h-96 max-w-full" onError={() => setFalhou(url)} />
      </button>
      {p.pessoa && (
        <span
          className="pointer-events-none absolute h-5 w-5 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-primary bg-primary/40"
          style={{ left: `${p.pessoa.x * 100}%`, top: `${p.pessoa.y * 100}%` }}
        />
      )}
    </div>
  )
}

function Trecho({ p, video, aoMudar }: { p: PedidoMovimento; video: InformacoesVideo; aoMudar: (p: PedidoMovimento) => void }) {
  const fim = fimDoTrecho(p, video)
  const max = Math.floor(video.duracao_s * 10) / 10
  const mudar = (inicio: number, novoFim: number) => {
    const i = Math.min(Math.max(inicio, 0), Math.max(max - 0.5, 0))
    const f = Math.max(novoFim, i + 0.5)
    // a pessoa marcada era a do quadro antigo
    aoMudar({ ...p, inicio_s: i, duracao_s: f >= max ? 0 : f - i, pessoa: i === p.inicio_s ? p.pessoa : null })
  }
  return (
    <div className="grid gap-3 md:grid-cols-2">
      <Field label={`início: ${num(p.inicio_s)} s`}>
        <input type="range" className="w-full accent-primary" min={0} max={max} step={0.1} value={p.inicio_s} onChange={(e) => mudar(Number(e.target.value), fim)} aria-label="Início do trecho, em segundos" />
      </Field>
      <Field label={`fim: ${num(fim)} s (trecho de ${num(fim - p.inicio_s)} s)`}>
        <input type="range" className="w-full accent-primary" min={0} max={max} step={0.1} value={Math.min(fim, max)} onChange={(e) => mudar(p.inicio_s, Number(e.target.value))} aria-label="Fim do trecho, em segundos" />
      </Field>
    </div>
  )
}

export function NovoMovimento({ modelos, pedido: p, aoMudar, aoCriar }: { modelos: ModeloMovimento[]; pedido: PedidoMovimento; aoMudar: (p: PedidoMovimento) => void; aoCriar: (id: string) => void }) {
  const qc = useQueryClient()
  const [erro, setErro] = useState('')
  const [ocupado, setOcupado] = useState(false)
  const video = useQuery({ queryKey: ['video-info', p.video], queryFn: () => api.informacoesDoVideo(p.video), enabled: !!p.video, retry: false })
  const baixados = modelos.filter((m) => m.baixado)
  const m = baixados.find((x) => x.id === p.modelo) ?? baixados[0]
  const naoPode = falta(p, m, video.data)

  const escolher = async () => {
    setErro('')
    try {
      const { caminho } = await api.escolherArquivo('video')
      if (caminho) aoMudar({ ...p, video: caminho, inicio_s: 0, duracao_s: 0, pessoa: null, nome: '' })
    } catch (e) {
      setErro(mensagemDeErro(e))
    }
  }
  const extrair = async () => {
    setErro('')
    setOcupado(true)
    try {
      const t = await api.criarMovimento({ ...p, modelo: m?.id ?? '' })
      await qc.invalidateQueries({ queryKey: ['movimento'] })
      aoCriar(t.id)
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setOcupado(false)
    }
  }

  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">Nova animação</CardTitle>
      </CardHeader>
      <CardContent className="space-y-4">
        <div className="flex flex-wrap items-center gap-3">
          <Button variant="outline" onClick={() => void escolher()}>
            <Film className="h-4 w-4" /> Escolher o vídeo
          </Button>
          {p.video && <span className="min-w-0 break-all text-sm text-muted-foreground">{p.video}</span>}
        </div>
        {!p.video && <p className="text-xs text-muted-foreground">Funciona melhor com uma pessoa de corpo inteiro, bem iluminada, e a câmera parada. MP4, MOV, WebM ou MKV.</p>}
        {video.error && <p className="text-sm text-destructive">{mensagemDeErro(video.error)}</p>}
        {video.data && (
          <>
            <Trecho p={p} video={video.data} aoMudar={aoMudar} />
            <Quadro p={p} aoMarcar={(x, y) => aoMudar({ ...p, pessoa: { x, y } })} />
            <p className="flex flex-wrap items-center gap-2 text-sm">
              <PersonStanding className="h-4 w-4" />
              {p.pessoa ? 'Segue a pessoa marcada.' : 'Segue a maior pessoa. Para escolher outra, clique no meio do corpo dela.'}
              {p.pessoa && (
                <Button variant="outline" size="sm" onClick={() => aoMudar({ ...p, pessoa: null })}>
                  <X className="h-4 w-4" /> Desmarcar
                </Button>
              )}
            </p>
          </>
        )}
        {baixados.length > 1 && (
          <Field label="modelo">
            <SelectField className="w-full" value={m?.id ?? ''} onChange={(modelo) => aoMudar({ ...p, modelo })} options={baixados.map((x) => ({ value: x.id, label: x.nome }))} aria-label="Modelo" />
          </Field>
        )}
        {m?.limites && (
          <p className="text-xs text-muted-foreground">
            {m.nome}: {m.limites}
          </p>
        )}
        <div className="grid gap-3 md:grid-cols-3">
          <Field label="nome da animação">
            <Input value={p.nome} maxLength={60} onChange={(e) => aoMudar({ ...p, nome: e.target.value })} placeholder="o nome do arquivo" aria-label="Nome da animação" />
          </Field>
          <Field label="quadros por segundo">
            <SelectField className="w-full" value={String(p.fps)} onChange={(v) => aoMudar({ ...p, fps: Number(v) })} options={['24', '25', '30', '60'].map((v) => ({ value: v, label: v }))} aria-label="Quadros por segundo" />
          </Field>
          <Field label={`suavizar: ${Math.round(p.suavizar * 100)}%`}>
            <input type="range" className="w-full accent-primary" min={0} max={1} step={0.05} value={p.suavizar} onChange={(e) => aoMudar({ ...p, suavizar: Number(e.target.value) })} aria-label="Suavizar o movimento" />
          </Field>
        </div>
        <div className="space-y-2">
          {/* o GEM-X leve não sabe quando o pé toca o chão; os limites dele, acima, já dizem */}
          {(!m || m.prende_pes) && (
            <CheckboxField label="Prender os pés no chão (corrige pé que escorrega ou afunda)" checked={p.pes_no_chao} onChange={(pes_no_chao) => aoMudar({ ...p, pes_no_chao })} />
          )}
          <CheckboxField label="No lugar: a pessoa anda sem sair do lugar (comum em jogos)" checked={p.no_lugar} onChange={(no_lugar) => aoMudar({ ...p, no_lugar })} />
          <CheckboxField label="Emendar o fim no começo, para repetir sem parar" checked={p.repetir} onChange={(repetir) => aoMudar({ ...p, repetir })} />
        </div>
        {erro && <p className="text-sm text-destructive">{erro}</p>}
        <div className="flex flex-wrap items-center gap-3">
          <Button disabled={!!naoPode || ocupado} onClick={() => void extrair()}>
            <PersonStanding className="h-4 w-4" /> Extrair o movimento
          </Button>
          {naoPode && <span className="text-sm text-muted-foreground">{naoPode}</span>}
          {!baixados.length && (
            <Link to="/modelos?aba=locais&funcao=animacao" className="text-sm text-primary underline">
              Abrir Modelos
            </Link>
          )}
        </div>
      </CardContent>
    </Card>
  )
}
