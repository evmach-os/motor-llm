// O formulário do vídeo: o modo, o vídeo de entrada com o trecho, quem trocar, as imagens, o texto e os ajustes.
import { useEffect, useState } from 'react'
import { Link } from 'react-router-dom'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Clapperboard, Film, ImagePlus, PersonStanding, X } from 'lucide-react'
import { Button, Card, CardContent, CardHeader, CardTitle, CheckboxField, Field, Input, SelectField, Tabs, TabsList, TabsTrigger, Textarea } from '@evmach/ui'
import { api, mensagemDeErro, urlQuadro } from '@/api/cliente'
import type { InformacoesVideo, ModeloVideo, ModoVideo, PedidoVideo } from '@/api/tipos'
import { lerImagem, type Entrada } from '@/components/imagens/pedido'
import { num } from '@/lib/formato'
import { deVideo, falta, fimDoTrecho, FPS_MAX, fpsPadrao, imagensDo, inicial, LADO, MAIS_MAX, MODOS, segundosMax, trechoMax } from './pedido'

const EXEMPLO: Record<ModoVideo, string> = {
  texto: 'A lighthouse on a cliff at dusk, waves crashing below, the camera slowly circles it.',
  imagem: 'The woman turns her head and smiles, her hair moves in the wind.',
  continuar: 'The boat keeps sailing toward the horizon as the sun goes down.',
  aumentar_quadros: '',
  editar: 'The same street at night in the rain, neon signs, wet asphalt.',
  trocar_pessoa: 'A knight in silver armor walks through the market. (opcional)',
}

/** O valor depois que a pessoa para de mexer: cada quadro mostrado é uma leitura do vídeo. */
function useParado<T>(valor: T, ms = 300): T {
  const [v, setV] = useState(valor)
  useEffect(() => {
    const t = setTimeout(() => setV(valor), ms)
    return () => clearTimeout(t)
  }, [valor, ms])
  return v
}

function Quadro({ video, t, rotulo, pessoa, aoMarcar }: { video: string; t: number; rotulo: string; pessoa?: PedidoVideo['pessoa']; aoMarcar?: (x: number, y: number) => void }) {
  const url = useParado(urlQuadro(video, t))
  const [falhou, setFalhou] = useState('')
  if (falhou === url) return <p className="text-sm text-warning">Este quadro não abriu: mude um pouco o trecho.</p>
  const img = <img src={url} alt={aoMarcar ? '' : rotulo} className="max-h-80 max-w-full" onError={() => setFalhou(url)} />
  return (
    <figure className="w-fit max-w-full space-y-1">
      <div className="relative overflow-hidden rounded-md border border-border">
        {aoMarcar ? (
          <button
            type="button"
            className="block cursor-crosshair"
            aria-label={`${rotulo}: clique sobre a pessoa a trocar`}
            onClick={(e) => {
              const r = e.currentTarget.getBoundingClientRect()
              // pelo teclado não há ponto: fica a maior pessoa
              if (e.detail > 0) aoMarcar((e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height)
            }}
          >
            {img}
          </button>
        ) : (
          img
        )}
        {pessoa && (
          <span
            className="pointer-events-none absolute h-5 w-5 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-primary bg-primary/40"
            style={{ left: `${pessoa.x * 100}%`, top: `${pessoa.y * 100}%` }}
          />
        )}
      </div>
      <figcaption className="text-xs text-muted-foreground">{rotulo}</figcaption>
    </figure>
  )
}

function Trecho({ p, video, aoMudar }: { p: PedidoVideo; video: InformacoesVideo; aoMudar: (p: PedidoVideo) => void }) {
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

function Imagem({ rotulo, entrada, aoMudar }: { rotulo: string; entrada?: Entrada; aoMudar: (e: Entrada | null) => void }) {
  const [erro, setErro] = useState('')
  const pegar = async (f?: File) => {
    setErro('')
    if (!f) return
    if (f.size > 60 << 20) return setErro('A imagem pode ter até 60 MB.')
    try {
      aoMudar(await lerImagem(f, f.name))
    } catch {
      setErro('Não deu para abrir a imagem. Use PNG, JPEG ou WebP.')
    }
  }
  return (
    <div className="space-y-1">
      <p className="text-sm font-medium">{rotulo}</p>
      {entrada ? (
        <div className="relative w-fit rounded-md border border-border p-1">
          <img src={entrada.url} alt={entrada.nome} className="h-32 w-32 rounded object-contain" />
          <Button size="sm" variant="secondary" className="absolute right-1 top-1 h-7 w-7 p-0" aria-label={`Tirar ${entrada.nome}`} onClick={() => aoMudar(null)}>
            <X className="h-4 w-4" />
          </Button>
        </div>
      ) : (
        <label
          className="flex h-32 cursor-pointer flex-col items-center justify-center gap-1 rounded-md border border-dashed border-border p-4 text-sm text-muted-foreground focus-within:ring-2 focus-within:ring-ring hover:bg-muted/40"
          onDragOver={(e) => e.preventDefault()}
          onDrop={(e) => {
            e.preventDefault()
            void pegar(e.dataTransfer.files[0])
          }}
        >
          <ImagePlus className="h-5 w-5" /> clique ou solte aqui
          <input
            type="file"
            accept="image/png,image/jpeg,image/webp"
            className="sr-only"
            aria-label={rotulo}
            onChange={(e) => {
              void pegar(e.target.files?.[0])
              e.target.value = ''
            }}
          />
        </label>
      )}
      {erro && <p className="text-sm text-destructive">{erro}</p>}
    </div>
  )
}

/** Vazio = o padrão do modelo (0 no pedido). */
function Numero({ valor, min, max, passo = 1, vazio, rotulo, aoMudar }: { valor: number; min: number; max: number; passo?: number; vazio: string; rotulo: string; aoMudar: (n: number) => void }) {
  // o texto solto deixa apagar o campo e digitar de novo; o valor só muda quando é um número que serve
  const [texto, setTexto] = useState<string | null>(null)
  return (
    <Input
      type="number"
      aria-label={rotulo}
      min={min}
      max={max}
      step={passo}
      placeholder={vazio}
      value={texto ?? (valor || '')}
      onChange={(e) => {
        setTexto(e.target.value)
        const n = Number(e.target.value)
        if (e.target.value === '') aoMudar(0)
        else if (n >= min && n <= max) aoMudar(n)
      }}
      onBlur={() => setTexto(null)}
    />
  )
}

export function NovoVideo({ modelos, recorte, pedido: p, aoMudar, aoCriar }: { modelos: ModeloVideo[]; recorte: boolean; pedido: PedidoVideo; aoMudar: (p: PedidoVideo) => void; aoCriar: (id: string) => void }) {
  const qc = useQueryClient()
  const [imagens, setImagens] = useState<(Entrada | null)[]>([])
  const [declarado, setDeclarado] = useState('')
  const [erro, setErro] = useState('')
  const [ocupado, setOcupado] = useState(false)
  const video = useQuery({ queryKey: ['video-info', p.video_caminho], queryFn: () => api.informacoesDoVideo(p.video_caminho), enabled: !!p.video_caminho && deVideo(p.modo), retry: false })
  const servem = modelos.filter((m) => m.modos.includes(p.modo))
  const m = servem.find((x) => x.id === p.modelo) ?? servem.find((x) => x.baixado) ?? servem[0]
  const modo = MODOS.find((x) => x.value === p.modo)
  const soQuadros = p.modo === 'aumentar_quadros'
  const fps = m ? p.fps || fpsPadrao(p, m, video.data) : 0
  const usadas = imagens.slice(0, imagensDo(p.modo))
  // a declaração vale para este vídeo, este trecho, esta pessoa e esta imagem: mudou um deles, ela se desfaz
  const oQue = JSON.stringify([p.modo, p.video_caminho, p.inicio_s, p.duracao_s, p.pessoa, usadas[0]?.nome, usadas[0]?.url.length, usadas[0]?.url.slice(-64)])
  const autorizado = declarado === oQue
  // no modo "imagem", a primeira é obrigatória; a do fim sozinha não serve
  const prontas = usadas[0] ? usadas.filter((e) => !!e) : []
  const naoPode = falta(p, m, video.data, prontas.length, autorizado, recorte)

  const escolher = async () => {
    setErro('')
    try {
      const { caminho } = await api.escolherArquivo('video')
      if (caminho) aoMudar({ ...p, video_caminho: caminho, inicio_s: 0, duracao_s: 0, pessoa: null })
    } catch (e) {
      setErro(mensagemDeErro(e))
    }
  }
  const gerar = async () => {
    if (!m) return
    setErro('')
    setOcupado(true)
    const pedido = { ...p, modelo: m.id, negativo: m.negativo ? p.negativo : '', passos: m.passos_fixos ? 0 : p.passos, guia: m.negativo ? p.guia : 0, autorizado: p.modo === 'trocar_pessoa' && autorizado }
    // cada pedido pede a declaração de novo
    setDeclarado('')
    try {
      const t = await api.criarVideo(
        pedido,
        prontas.map((e) => e.url),
      )
      await qc.invalidateQueries({ queryKey: ['video'] })
      aoCriar(t.id)
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setOcupado(false)
    }
  }
  const imagem = (i: number, rotulo: string) => (
    <Imagem
      key={i}
      rotulo={rotulo}
      entrada={imagens[i] ?? undefined}
      aoMudar={(e) => {
        const novas = [imagens[0] ?? null, imagens[1] ?? null]
        novas[i] = e
        setImagens(novas)
      }}
    />
  )

  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">Novo vídeo</CardTitle>
      </CardHeader>
      <CardContent className="space-y-4">
        <Tabs value={p.modo} onValueChange={(v) => aoMudar({ ...inicial(v as ModoVideo), positivo: p.positivo, video_caminho: deVideo(v as ModoVideo) ? p.video_caminho : '' })}>
          <TabsList className="h-auto flex-wrap">
            {MODOS.map((x) => (
              <TabsTrigger key={x.value} value={x.value}>
                {x.label}
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
        <p className="text-sm text-muted-foreground">{modo?.ajuda}</p>

        {deVideo(p.modo) && (
          <>
            <div className="flex flex-wrap items-center gap-3">
              <Button variant="outline" onClick={() => void escolher()}>
                <Film className="h-4 w-4" /> Escolher o vídeo
              </Button>
              {p.video_caminho && <span className="min-w-0 break-all text-sm text-muted-foreground">{p.video_caminho}</span>}
            </div>
            {!p.video_caminho && <p className="text-xs text-muted-foreground">Comece com um trecho de poucos segundos: cada um demora. O máximo é {trechoMax(p.modo)} segundos.</p>}
            {video.error && <p className="text-sm text-destructive">{mensagemDeErro(video.error)}</p>}
            {video.data && (
              <>
                <Trecho p={p} video={video.data} aoMudar={aoMudar} />
                <div className="flex flex-wrap gap-3">
                  <Quadro
                    video={p.video_caminho}
                    t={p.inicio_s}
                    rotulo="começo do trecho"
                    pessoa={p.modo === 'trocar_pessoa' ? p.pessoa : null}
                    aoMarcar={p.modo === 'trocar_pessoa' ? (x, y) => aoMudar({ ...p, pessoa: { x, y } }) : undefined}
                  />
                  {/* o último instante pode não ter quadro */}
                  <Quadro video={p.video_caminho} t={Math.max(p.inicio_s, fimDoTrecho(p, video.data) - 0.3)} rotulo="fim do trecho" />
                </div>
                {p.modo === 'trocar_pessoa' && (
                  <p className="flex flex-wrap items-center gap-2 text-sm">
                    <PersonStanding className="h-4 w-4" />
                    {p.pessoa ? 'Troca a pessoa marcada.' : 'Troca a maior pessoa. Para escolher outra, clique no meio do corpo dela, no começo do trecho.'}
                    {p.pessoa && (
                      <Button variant="outline" size="sm" onClick={() => aoMudar({ ...p, pessoa: null })}>
                        <X className="h-4 w-4" /> Desmarcar
                      </Button>
                    )}
                  </p>
                )}
                {video.data.tem_som && <CheckboxField label="Manter o som do vídeo original" checked={p.manter_som} onChange={(manter_som) => aoMudar({ ...p, manter_som })} />}
              </>
            )}
          </>
        )}

        {p.modo === 'imagem' && (
          <div className="grid gap-3 md:grid-cols-2">
            {imagem(0, 'Primeiro quadro')}
            {imagem(1, 'Último quadro (opcional)')}
          </div>
        )}
        {p.modo === 'trocar_pessoa' && (
          <>
            {imagem(0, 'Quem vai entrar')}
            <p className="text-xs text-muted-foreground">Use uma imagem de corpo inteiro, de frente, com só essa pessoa. A máscara vem do recorte de fundo: pessoas encostadas podem se misturar.</p>
          </>
        )}

        <Field label="modelo">
          <SelectField
            className="w-full"
            value={m?.id ?? ''}
            onChange={(modelo) => aoMudar({ ...p, modelo, passos: 0, guia: 0, fps: 0 })}
            options={servem.map((x) => ({ value: x.id, label: x.nome, hint: x.baixado ? undefined : 'ainda não baixado' }))}
            aria-label="Modelo"
          />
        </Field>
        {m && !m.cabe && <p className="text-xs text-warning">{m.motivo}</p>}
        {!soQuadros && (
          <Field label={{ trocar_pessoa: 'descrição da cena com a nova pessoa (opcional)', continuar: 'o que acontece a seguir' }[p.modo as string] ?? 'descrição'}>
            <Textarea rows={3} value={p.positivo} onChange={(e) => aoMudar({ ...p, positivo: e.target.value })} placeholder={EXEMPLO[p.modo]} aria-label="Descrição" />
          </Field>
        )}
        <p className="text-xs text-muted-foreground">{m?.dica}</p>
        {p.modo === 'continuar' && m && (
          <>
            <Field label={`segundos a mais (até ${MAIS_MAX})`}>
              <Numero rotulo="Segundos a mais" valor={p.mais_s} min={0.5} max={MAIS_MAX} passo={0.5} vazio={num((m.quadros - 1) / fps)} aoMudar={(mais_s) => aoMudar({ ...p, mais_s })} />
            </Field>
            <p className="text-xs text-muted-foreground">
              O {m.nome} faz até {num((m.quadros_max - 1) / fps)} s por vez; o que passar disso é feito em partes, cada uma a partir do fim da anterior. Na emenda o movimento pode mudar de ritmo, e quanto mais partes, mais a cena se afasta do começo.
            </p>
          </>
        )}
        {soQuadros && m && (
          <Field label={`quadros por segundo${video.data ? ` (o vídeo tem ${num(video.data.fps)})` : ''}`}>
            <Numero rotulo="Quadros por segundo" valor={p.fps} min={9} max={FPS_MAX} vazio={String(fps)} aoMudar={(v) => aoMudar({ ...p, fps: v })} />
          </Field>
        )}
        {p.modo === 'editar' && m && (
          <Field label={`quanto mudar: ${Math.round((p.forca || m.forca_padrao) * 100)}%`}>
            <input type="range" className="w-full accent-primary" min={0.05} max={1} step={0.05} value={p.forca || m.forca_padrao} onChange={(e) => aoMudar({ ...p, forca: Number(e.target.value) })} aria-label="Quanto mudar" />
          </Field>
        )}

        {m && !soQuadros && (
          <details className="space-y-3">
            <summary className="cursor-pointer text-sm text-muted-foreground">Mais ajustes</summary>
            {m.negativo && (
              <Field label="o que não deve aparecer">
                <Textarea rows={2} value={p.negativo} onChange={(e) => aoMudar({ ...p, negativo: e.target.value })} aria-label="O que não deve aparecer" />
              </Field>
            )}
            <div className="grid gap-3 md:grid-cols-3">
              {!deVideo(p.modo) && (
                <Field label={`duração (até ${num(segundosMax(m, p.fps))} s)`}>
                  <Numero rotulo="Duração em segundos" valor={p.duracao_s} min={0.3} max={segundosMax(m, p.fps)} passo={0.1} vazio={num(m.quadros / (p.fps || m.fps))} aoMudar={(duracao_s) => aoMudar({ ...p, duracao_s })} />
                </Field>
              )}
              <Field label="largura">
                <Numero rotulo="Largura" valor={p.largura} {...LADO} passo={m.multiplo} vazio="automática" aoMudar={(largura) => aoMudar({ ...p, largura })} />
              </Field>
              <Field label="altura">
                <Numero rotulo="Altura" valor={p.altura} {...LADO} passo={m.multiplo} vazio="automática" aoMudar={(altura) => aoMudar({ ...p, altura })} />
              </Field>
              <Field label="quadros por segundo">
                <Numero rotulo="Quadros por segundo" valor={p.fps} min={8} max={30} vazio={String(fpsPadrao(p, m, video.data))} aoMudar={(fps) => aoMudar({ ...p, fps })} />
              </Field>
              {!m.passos_fixos && (
                <Field label="passos">
                  <Numero rotulo="Passos" valor={p.passos} min={1} max={100} vazio={String(m.passos)} aoMudar={(passos) => aoMudar({ ...p, passos })} />
                </Field>
              )}
              {m.negativo && (
                <Field label="guia">
                  <Numero rotulo="Guia" valor={p.guia} min={1} max={20} passo={0.5} vazio={num(m.guia)} aoMudar={(guia) => aoMudar({ ...p, guia })} />
                </Field>
              )}
              <Field label="semente (vazia = sorteada)">
                <Input
                  type="number"
                  min={0}
                  value={p.semente ?? ''}
                  onChange={(e) => {
                    const n = Number(e.target.value)
                    aoMudar({ ...p, semente: e.target.value === '' || !Number.isInteger(n) || n < 0 || n > 2147483647 ? null : n })
                  }}
                  aria-label="Semente"
                />
              </Field>
            </div>
          </details>
        )}

        {p.modo === 'trocar_pessoa' && (
          <div className="space-y-1 rounded-md border border-warning/30 bg-warning-muted p-3">
            <CheckboxField label="Quem aparece no vídeo e na imagem é personagem inventado ou autorizou este uso" checked={autorizado} onChange={(v) => setDeclarado(v ? oQue : '')} />
            <p className="text-xs text-muted-foreground">Só uma pessoa pode declarar isso, e a cada pedido. O vídeo sai marcado como feito por IA.</p>
          </div>
        )}
        {erro && <p className="text-sm text-destructive">{erro}</p>}
        <div className="flex flex-wrap items-center gap-3">
          <Button disabled={!!naoPode || ocupado} onClick={() => void gerar()}>
            <Clapperboard className="h-4 w-4" /> {deVideo(p.modo) ? 'Começar' : 'Gerar'}
          </Button>
          {naoPode && <span className="text-sm text-muted-foreground">{naoPode}</span>}
          {m && (!m.baixado || (p.modo === 'trocar_pessoa' && !recorte)) && (
            <Link to="/modelos?aba=locais&funcao=video" className="text-sm text-primary underline">
              Abrir Modelos
            </Link>
          )}
        </div>
      </CardContent>
    </Card>
  )
}
