// Os resultados de uma rodada: o cabeçalho (máquina, configuração, caminho do resultado.json e as ações),
// os cartões por modelo, os dois gráficos por tipo (acerto e p95), a tabela modelo × tipo e os cenários.
import { useMemo, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { FolderOpen, Loader2, Trash2 } from 'lucide-react'
import {
  Badge,
  Button,
  Card,
  CardContent,
  CardHeader,
  CardTitle,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import { Ajuda, RotuloComAjuda } from '@/components/ajuda'
import { ms } from '@/lib/formato'
import { AJUDA_ACERTO, AJUDA_APAGAR, AJUDA_ARQUIVO, AJUDA_CENARIOS, AJUDA_P95, AJUDA_PASTA } from './ajudas'
import { CartoesModelos, SeloReferencia } from './CartoesModelos'
import { analisar, corDaSerie, dataCurta, duracao, pct, placaOuCpu, pontosComSinal, textoMaquina, tituloTipo } from './formato'
import { GraficoPorTipo, LegendaSeries, type Serie } from './GraficoPorTipo'
import { ListaCenarios } from './ListaCenarios'
import { TabelaTipos } from './TabelaTipos'

/** O caminho do resultado.json (absoluto quando o motor diz onde fica a pasta de dados). */
function caminhoResultado(pastaDados: string | undefined, id: string): string {
  const raiz = pastaDados ? pastaDados.replace(/[\\/]+$/, '') : 'dados'
  return `${raiz}\\comparacoes\\${id}\\resultado.json`
}

export function ResultadoRodada({
  id,
  emAndamento,
  pastaDados,
  titulos,
  aoApagar,
}: {
  id: string
  /** a rodada ainda está rodando: os resultados chegam ao fim de cada modelo */
  emAndamento: boolean
  pastaDados: string | undefined
  titulos: Map<string, string>
  aoApagar: () => void
}) {
  const qc = useQueryClient()
  const { data, error, isLoading, isFetching } = useQuery({
    queryKey: ['comparacao', 'resultado', id],
    queryFn: () => api.comparacaoResultado(id),
    refetchInterval: emAndamento ? 5000 : false,
  })
  const analise = useMemo(() => (data ? analisar(data) : null), [data])
  const [confirmar, setConfirmar] = useState(false)
  const [apagando, setApagando] = useState(false)
  const [msg, setMsg] = useState('')

  async function apagar() {
    setConfirmar(false)
    setMsg('')
    setApagando(true)
    try {
      await api.apagarComparacao(id)
      qc.removeQueries({ queryKey: ['comparacao', 'resultado', id] })
      await qc.invalidateQueries({ queryKey: ['comparacao', 'historico'] })
      aoApagar()
    } catch (e) {
      setMsg(mensagemDeErro(e))
    } finally {
      setApagando(false)
    }
  }

  const caminho = caminhoResultado(pastaDados, id)
  const tipos = (analise?.tipos ?? []).map((t) => ({ tipo: t, titulo: tituloTipo(t, titulos) }))
  const series: Serie[] = (analise?.modelos ?? []).flatMap((m) => {
    const cor = corDaSerie(analise?.posicao.get(m.modelo) ?? 99)
    return cor ? [{ modelo: m.modelo, cor, base: m === analise?.base, nota: m.referencia ? 'referência embutida' : undefined }] : []
  })
  const foraDoGrafico = (analise?.modelos ?? []).filter((m) => !series.some((s) => s.modelo === m.modelo)).map((m) => m.modelo)
  const porNome = new Map((analise?.modelos ?? []).map((m) => [m.modelo, m]))

  return (
    <div className="space-y-4">
      {/* cabeçalho da rodada: quando, onde, como, e o arquivo para levar/trazer */}
      <div className="space-y-2 text-sm">
        <div className="flex flex-wrap items-center gap-2">
          <code className="font-mono text-sm font-semibold">{id}</code>
          {data &&
            (data.completa ? (
              <Badge variant="outline" className="border-success/30 bg-success-muted text-success">
                completa
              </Badge>
            ) : (
              <Badge variant="outline" className="border-warning/30 bg-warning-muted text-warning" title="cancelada, ou o app fechou no meio (ou ainda rodando)">
                {emAndamento ? 'rodando' : 'incompleta'}
              </Badge>
            ))}
          {isFetching && !isLoading && <Loader2 className="h-3.5 w-3.5 animate-spin text-muted-foreground" aria-label="atualizando" />}
        </div>
        {data && (
          <dl className="grid gap-x-6 gap-y-1 text-xs sm:grid-cols-[auto_1fr] toque:grid-cols-1">
            <dt className="text-muted-foreground">quando</dt>
            <dd>
              {dataCurta(data.inicio_unix_ms)}
              {data.fim_unix_ms > data.inicio_unix_ms ? ` · levou ${duracao(data.fim_unix_ms - data.inicio_unix_ms)}` : ''}
            </dd>
            <dt className="text-muted-foreground">máquina</dt>
            <dd className="break-words">
              {textoMaquina(data.maquina)}
              {data.maquina?.placas.length && data.maquina.cpu ? <span className="text-muted-foreground"> · {data.maquina.cpu}</span> : null}
            </dd>
            {analise?.base?.referencia && (
              <>
                <dt className="text-muted-foreground">base</dt>
                <dd className="space-y-0.5">
                  <SeloReferencia m={analise.base} />
                  <span className="block text-muted-foreground">
                    não rodou aqui: respostas e tempos da referência ({textoMaquina(analise.base.maquina_referencia)}). Para comparar tempo com a base, rode-a ao
                    vivo numa rodada nova.
                  </span>
                </dd>
              </>
            )}
            <dt className="text-muted-foreground">configuração</dt>
            <dd className="break-words">
              base <b>{data.config?.base || '—'}</b> · {data.config?.por_tipo ? `${data.config.por_tipo} por tipo` : 'todos os cenários'} ·{' '}
              {data.config?.pensar ? 'com raciocínio' : 'sem raciocínio'} · {(data.config?.tipos ?? []).map((t) => tituloTipo(t, titulos)).join(', ')}
            </dd>
            <dt className="text-muted-foreground">
              <RotuloComAjuda {...AJUDA_ARQUIVO}>arquivo</RotuloComAjuda>
            </dt>
            <dd>
              <code className="break-all font-mono">{caminho}</code>
              <span className="block text-muted-foreground">é o arquivo para levar para outra máquina ou trazer de lá (copie a pasta da rodada inteira)</span>
            </dd>
          </dl>
        )}
        <div className="flex flex-wrap items-center gap-x-3 gap-y-2 pt-1">
          <span className="inline-flex items-center gap-1">
            <Button variant="outline" size="sm" onClick={() => void api.abrirComparacoes().catch((e) => setMsg(mensagemDeErro(e)))}>
              <FolderOpen className="h-4 w-4" /> Abrir a pasta
            </Button>
            <Ajuda {...AJUDA_PASTA} />
          </span>
          <span className="inline-flex items-center gap-1">
            <Button
              variant="outline"
              size="sm"
              className="text-destructive hover:bg-destructive hover:text-destructive-foreground"
              onClick={() => setConfirmar(true)}
              disabled={apagando || emAndamento}
              title={emAndamento ? 'a rodada ainda está rodando: cancele antes' : undefined}
            >
              {apagando ? <Loader2 className="h-4 w-4 animate-spin" /> : <Trash2 className="h-4 w-4" />} Apagar rodada…
            </Button>
            <Ajuda {...AJUDA_APAGAR} />
          </span>
        </div>
        {msg && <p className="text-sm text-destructive">{msg}</p>}
      </div>

      {error && <p className="text-sm text-destructive">Não deu para ler a rodada: {mensagemDeErro(error)}</p>}
      {isLoading && <p className="text-sm text-muted-foreground">carregando a rodada…</p>}
      {emAndamento && <p className="text-sm text-muted-foreground">A rodada está rodando: os números de cada modelo aparecem aqui quando ele termina.</p>}

      {analise && analise.modelos.length === 0 && <p className="text-sm text-muted-foreground">Nenhum modelo terminou nesta rodada ainda.</p>}

      {analise && analise.modelos.length > 0 && (
        <>
          <CartoesModelos analise={analise} />

          <Card>
            <CardHeader className="pb-2">
              <CardTitle className="text-base">Por tipo de cenário</CardTitle>
            </CardHeader>
            <CardContent className="space-y-4">
              <LegendaSeries series={series} foraDoGrafico={foraDoGrafico} />
              <div className="grid gap-x-8 gap-y-6 2xl:grid-cols-2 toque:grid-cols-1">
                <GraficoPorTipo
                  titulo={<RotuloComAjuda {...AJUDA_ACERTO}>Acerto por tipo</RotuloComAjuda>}
                  descricao="Acerto de cada modelo por tipo de cenário, de 0 a 100%"
                  tipos={tipos}
                  series={series}
                  valor={(modelo, tipo) => porNome.get(modelo)?.por_tipo?.[tipo]?.acerto ?? null}
                  formato={pct}
                  maximo={1}
                  diferenca={(v, b) => `${pontosComSinal((v - b) * 100)} pontos`}
                />
                <GraficoPorTipo
                  titulo={<RotuloComAjuda {...AJUDA_P95}>Tempo da resposta completa por tipo (p95)</RotuloComAjuda>}
                  descricao="p95 do tempo até a resposta completa de cada modelo por tipo de cenário"
                  tipos={tipos}
                  series={series}
                  valor={(modelo, tipo) => {
                    const v = porNome.get(modelo)?.por_tipo?.[tipo]?.ms_total_p95
                    return v ? v : null
                  }}
                  formato={ms}
                  formatoEixo={(v) => (v === 0 ? '0' : ms(v))}
                  diferenca={(v, b) => (b > 0 ? `${v >= b ? '+' : '−'}${ms(Math.abs(v - b))}` : '')}
                />
              </div>
              <p className="text-xs text-muted-foreground">
                Passe o mouse (ou o Tab) num tipo para ver os números de todos os modelos. No tempo, barra mais baixa é melhor. Os mesmos números estão na tabela abaixo.
                {analise.base?.referencia &&
                  ` No tempo, a base vem da referência embutida, medida em outra máquina (${placaOuCpu(analise.base.maquina_referencia)}): compare com cuidado.`}
              </p>
            </CardContent>
          </Card>

          <Card>
            <CardHeader className="pb-2">
              <CardTitle className="text-base">Modelo × tipo</CardTitle>
            </CardHeader>
            <CardContent>
              <TabelaTipos analise={analise} titulos={titulos} />
            </CardContent>
          </Card>

          <Card>
            <CardHeader className="pb-2">
              <CardTitle className="text-base">
                <RotuloComAjuda {...AJUDA_CENARIOS}>Cenários</RotuloComAjuda>
              </CardTitle>
            </CardHeader>
            <CardContent>
              {/* `key`: trocar de rodada recomeça os filtros (o modelo escolhido pode não existir na outra) */}
              <ListaCenarios key={id} analise={analise} titulos={titulos} />
            </CardContent>
          </Card>
        </>
      )}

      <Dialog open={confirmar} onOpenChange={setConfirmar}>
        <DialogContent className="w-[32rem] max-w-[calc(100vw-2rem)]">
          <DialogHeader>
            <DialogTitle>Apagar a rodada {id}?</DialogTitle>
            <DialogDescription>
              Apaga a pasta da rodada, com o resultado.json, deste computador
              {data ? ` (${data.modelos.length} ${data.modelos.length === 1 ? 'modelo' : 'modelos'}, ${dataCurta(data.inicio_unix_ms)})` : ''}. Não tem volta — para
              guardar uma cópia, use Abrir a pasta e copie a pasta {id} antes.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter className="gap-2">
            <Button variant="outline" onClick={() => setConfirmar(false)}>
              Manter
            </Button>
            <Button variant="destructive" onClick={() => void apagar()}>
              <Trash2 className="h-4 w-4" /> Apagar
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  )
}
