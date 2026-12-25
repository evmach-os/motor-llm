// Desempenho: como os pedidos estão saindo — locais e online juntos (tempo até o 1º token, até a resposta completa,
// tokens por segundo, tokens, custo, repetições) —, a comparação por modelo e provedor, as placas e o clock da memória
// da placa. A fonte é o histórico do motor (dados\desempenho), que sobrevive ao fechar o app.
import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Badge, Button, Card, CardContent, CardHeader, CardTitle, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Field, SelectField } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { Medida } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { NAO_INFORMADO, bytes, custoOnline, informado, ms, num } from '@/lib/formato'
import { RESULTADOS, cache, comparar, ehOnline, entrada, percentil, raciocinio, saida, total, ttft, velocidade, type Comparacao, type Soma } from '@/lib/medidas'

/** Pedidos que entram no p95 e no máximo/mínimo do título (as barras mostram só os últimos 40). */
const JANELA_P95 = 128

/** Barras de UMA medida (sem eixo duplo: cada medida tem o seu gráfico). Passar o mouse mostra o valor; parado,
 * o título mostra o p95 dos últimos `JANELA_P95` pedidos e o extremo do lado ruim — o máximo num tempo, o mínimo
 * numa velocidade (`maiorEhMelhor`: aí o p95 é o lado lento, o valor que 95% dos pedidos alcançaram). */
function Barras({
  titulo,
  valores,
  janela,
  formato,
  maiorEhMelhor = false,
}: {
  titulo: string
  valores: { id: string; v: number; rotulo: string }[]
  janela: number[]
  formato: (v: number) => string
  maiorEhMelhor?: boolean
}) {
  const [foco, setFoco] = useState<number | null>(null)
  const max = Math.max(...valores.map((x) => x.v), 1e-9)
  const p95 = percentil(janela, maiorEhMelhor ? 0.05 : 0.95) ?? 0
  const extremo = maiorEhMelhor ? Math.min(...janela) : Math.max(...janela)
  const resumo = `p95 ${formato(p95)} · ${maiorEhMelhor ? 'mín.' : 'máx.'} ${formato(extremo)} · últimos ${janela.length}`
  const explicacao = maiorEhMelhor
    ? `p95: 95% dos últimos ${janela.length} pedidos ficaram em pelo menos este valor`
    : `p95: 95% dos últimos ${janela.length} pedidos ficaram em até este valor`
  const atual = foco !== null ? valores[foco] : undefined
  return (
    <div>
      <div className="mb-1 flex items-baseline justify-between text-sm">
        <span className="font-medium">{titulo}</span>
        <span className="text-xs text-muted-foreground" title={explicacao}>
          {atual ? `${atual.rotulo}: ${formato(atual.v)}` : resumo}
        </span>
      </div>
      <div className="flex h-32 items-end gap-[2px] border-b border-border" role="img" aria-label={`${titulo} dos últimos ${valores.length} pedidos`} onMouseLeave={() => setFoco(null)}>
        {valores.map((x, i) => (
          // o alvo é a coluna inteira (maior que a barra); a barra fica ancorada na base
          <div key={x.id} className="flex h-full min-w-0 max-w-5 flex-1 cursor-default items-end" onMouseEnter={() => setFoco(i)}>
            <div className={foco === i ? 'w-full rounded-t-[4px] bg-primary' : 'w-full rounded-t-[4px] bg-primary/70'} style={{ height: `${Math.max(2, (x.v / max) * 100)}%` }} />
          </div>
        ))}
      </div>
    </div>
  )
}

function Placa() {
  const qc = useQueryClient()
  const { data } = useQuery({ queryKey: ['placa'], queryFn: api.placa, refetchInterval: 5000 })
  const [erro, setErro] = useState('')
  const [instalando, setInstalando] = useState(false)
  if (!data) return null
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">Placas</CardTitle>
      </CardHeader>
      <CardContent className="space-y-3 text-sm">
        {data.placas.length === 0 && <p className="text-muted-foreground">Nenhuma placa NVIDIA compatível (RTX 20xx/GTX 16xx ou mais nova): os modelos rodam na CPU.</p>}
        {data.placas.map((p) => (
          <p key={p.indice}>
            <b>GPU {p.indice}</b> · {p.nome} ({p.arquitetura}) · {bytes(p.vram_total - p.vram_livre)} em uso de {bytes(p.vram_total)}
          </p>
        ))}
        <div className="flex flex-wrap items-center gap-2">
          <RotuloComAjuda
            titulo="Clock da memória da placa"
            paraQueServe="Por padrão o driver deixa a memória da placa num clock mais baixo durante a geração. Travando no clock de desempenho, o decode fica ~40% mais rápido."
            comoConfigurar="Instale as tarefas uma vez (pede administrador) e ligue em Configurações › Travar o clock da memória. O app trava ao abrir e solta ao sair."
            exemplo="Gemma 4 E2B na RTX 3080 Ti: ~42 → ~60 tokens/s no caminho antigo (medido em 03/11/2026)."
            atencao="Com o clock travado a placa não economiza energia em repouso enquanto o app estiver aberto."
          >
            Clock da memória:
          </RotuloComAjuda>
          {data.tarefas_instaladas ? <Badge variant={data.travado ? 'default' : 'outline'}>{data.travado ? 'travado' : 'livre'}</Badge> : <Badge variant="outline">tarefas não instaladas</Badge>}
          {!data.tarefas_instaladas && data.placas.length > 0 && (
            <Button
              size="sm"
              variant="outline"
              disabled={instalando}
              onClick={() => {
                setErro('')
                setInstalando(true)
                api
                  .instalarPlaca()
                  .then(() => qc.invalidateQueries({ queryKey: ['placa'] }))
                  .catch((e) => setErro(mensagemDeErro(e)))
                  .finally(() => setInstalando(false))
              }}
            >
              {instalando ? 'aguardando o administrador…' : 'Instalar (pede administrador)'}
            </Button>
          )}
        </div>
        {erro && <p className="text-destructive">{erro}</p>}
      </CardContent>
    </Card>
  )
}

const PERIODOS = [
  { value: '0', label: 'tudo o que há guardado' },
  { value: '1', label: 'última hora' },
  { value: '24', label: 'últimas 24 h' },
  { value: '168', label: 'últimos 7 dias' },
]

/** Uma soma de tokens, dizendo quantos pedidos não informaram. */
function CelulaSoma({ s, online }: { s: Soma; online: boolean }) {
  if (s.valor === null) return <span className="text-muted-foreground">{online ? NAO_INFORMADO : '—'}</span>
  return (
    <span title={s.faltam ? `${s.faltam} ${s.faltam === 1 ? 'pedido não informou' : 'pedidos não informaram'} e ${s.faltam === 1 ? 'ficou' : 'ficaram'} fora da soma` : undefined}>
      {s.valor.toLocaleString('pt-BR')}
      {s.faltam > 0 && <span className="text-muted-foreground"> (faltam {s.faltam})</span>}
    </span>
  )
}

function Comparar({ linhas }: { linhas: Comparacao[] }) {
  const v = (x: number | null, f: (n: number) => string, online: boolean) => (x === null ? <span className="text-muted-foreground">{online ? NAO_INFORMADO : '—'}</span> : f(x))
  return (
    <table className="w-full whitespace-nowrap text-sm [&_td]:pr-4 [&_th]:pr-4">
      <thead className="text-left text-xs text-muted-foreground">
        <tr>
          <th className="py-1">modelo</th>
          <th>onde</th>
          <th>pedidos (ok)</th>
          <th>1º token (p50 · p95)</th>
          <th>completa (p50 · p95)</th>
          <th>velocidade (p50)</th>
          <th>entrada</th>
          <th>do cache</th>
          <th>saída</th>
          <th>raciocínio</th>
          <th>custo</th>
          <th>repetições</th>
        </tr>
      </thead>
      <tbody>
        {linhas.map((l) => {
          const online = l.provedor !== ''
          return (
            <tr key={l.chave} className="border-t border-border/60">
              <td className="py-1 pr-2 text-xs font-medium">{l.modelo}</td>
              <td className="text-xs">{online ? <Badge variant="info">online · {l.provedor}</Badge> : l.dispositivo}</td>
              <td className="tabular-nums">
                {l.pedidos} ({l.ok})
              </td>
              <td className="tabular-nums">
                {v(l.ttftP50, ms, false)} · {v(l.ttftP95, ms, false)}
              </td>
              <td className="tabular-nums">
                {v(l.totalP50, ms, false)} · {v(l.totalP95, ms, false)}
              </td>
              <td className="tabular-nums">{v(l.velocidadeP50, (n) => `${num(n, 1)} tok/s`, online)}</td>
              <td className="tabular-nums">
                <CelulaSoma s={l.entrada} online={online} />
              </td>
              <td className="tabular-nums">
                <CelulaSoma s={l.cache} online={online} />
              </td>
              <td className="tabular-nums">
                <CelulaSoma s={l.saida} online={online} />
              </td>
              <td className="tabular-nums">{online ? <CelulaSoma s={l.raciocinio} online /> : <span title="o motor não separa o raciocínio na contagem dos locais">—</span>}</td>
              <td className="tabular-nums">
                {!online ? '—' : custoOnline(l.custo.valor, l.custoEstimado ? 'estimado' : 'informado')}
                {online && l.custo.valor !== null && l.custo.faltam > 0 && <span className="text-muted-foreground"> (faltam {l.custo.faltam})</span>}
              </td>
              <td className="tabular-nums">{online ? l.repeticoes : '—'}</td>
            </tr>
          )
        })}
      </tbody>
    </table>
  )
}

function Historico({ medidas }: { medidas: Medida[] }) {
  return (
    <table className="w-full whitespace-nowrap text-sm [&_td]:pr-4 [&_th]:pr-4">
      <thead className="text-left text-xs text-muted-foreground">
        <tr>
          <th className="py-1">quando</th>
          <th>pedido</th>
          <th>origem</th>
          <th>modelo</th>
          <th>resultado</th>
          <th>entrada (cache)</th>
          <th>saída (raciocínio)</th>
          <th>fila</th>
          <th>1º token</th>
          <th>completa</th>
          <th>velocidade</th>
          <th>custo</th>
          <th>HTTP</th>
          <th>repetições</th>
        </tr>
      </thead>
      <tbody>
        {medidas.slice(0, 200).map((m) => {
          const online = ehOnline(m)
          const n = (x: number | null) => (online ? informado(x) : x === null ? '—' : x.toLocaleString('pt-BR'))
          const r = RESULTADOS[m.resultado]
          const respondeu = m.online?.modelo_respondeu
          return (
            <tr key={`${m.pedido_id}@${m.inicio_unix_ms}`} className="border-t border-border/60">
              <td className="whitespace-nowrap py-1 text-xs tabular-nums">{new Date(m.inicio_unix_ms).toLocaleString('pt-BR')}</td>
              <td className="font-mono text-xs">
                <Link className="text-primary underline-offset-4 hover:underline" to={`/depuracao?pedido=${encodeURIComponent(m.pedido_id)}&t=${m.inicio_unix_ms}`}>
                  {m.pedido_id}
                </Link>
              </td>
              <td className="text-xs">{m.origem}</td>
              <td className="text-xs">
                {m.modelo}
                {online && m.dispositivo && <p className="text-muted-foreground">respondeu: {respondeu ?? NAO_INFORMADO}</p>}
              </td>
              <td>
                <Badge variant="outline" className={r?.classe} title={m.erro || r?.explicacao}>
                  {r?.rotulo ?? m.resultado}
                </Badge>
              </td>
              {m.dispositivo ? (
                <>
                  <td className="tabular-nums">
                    {n(entrada(m))}
                    {entrada(m) !== null && ` (${n(cache(m))})`}
                  </td>
                  <td className="tabular-nums">
                    {n(saida(m))}
                    {online && saida(m) !== null && ` (${n(raciocinio(m))})`}
                  </td>
                  <td className="tabular-nums">{m.numeros ? ms(m.numeros.espera_fila_ms) : '—'}</td>
                  <td className="tabular-nums">{ms(ttft(m) ?? undefined)}</td>
                  <td className="tabular-nums">{ms(total(m) ?? m.duracao_ms)}</td>
                  <td className="tabular-nums">{velocidade(m) === null ? (online ? NAO_INFORMADO : '—') : `${num(velocidade(m) ?? 0, 1)} tok/s`}</td>
                  <td className="tabular-nums">{online ? custoOnline(m.online?.custo_usd, m.online?.custo_origem ?? '') : '—'}</td>
                  <td className="tabular-nums">{online ? (m.online?.status_http ?? 'sem resposta') : '—'}</td>
                  <td className="tabular-nums">{online ? (m.online?.repeticoes ?? 0) : '—'}</td>
                </>
              ) : (
                <td colSpan={9} className="whitespace-normal text-xs text-muted-foreground">
                  recusado antes de rodar: {m.erro}
                </td>
              )}
            </tr>
          )
        })}
      </tbody>
    </table>
  )
}

export default function DesempenhoPage() {
  const qc = useQueryClient()
  const { data, error } = useQuery({ queryKey: ['desempenho'], queryFn: () => api.desempenho(5000), refetchInterval: 3000 })
  const [onde, setOnde] = useState('todos')
  const [modelo, setModelo] = useState('')
  const [periodo, setPeriodo] = useState('0')
  const [confirmar, setConfirmar] = useState(false)
  const [erro, setErro] = useState('')
  const todas = useMemo(() => data?.medidas ?? [], [data])
  const provedores = [...new Set(todas.map((m) => m.provedor).filter(Boolean))].sort()
  const modelos = [...new Set(todas.map((m) => m.modelo))].sort()
  const medidas = useMemo(() => {
    const ultima = todas[0]?.inicio_unix_ms ?? 0
    const desde = periodo === '0' ? 0 : Math.max(ultima, data ? Date.now() : 0) - Number(periodo) * 3_600_000
    return todas.filter(
      (m) => m.inicio_unix_ms >= desde && (modelo === '' || m.modelo === modelo) && (onde === 'todos' || (onde === 'locais' ? !ehOnline(m) : onde === 'online' ? ehOnline(m) : m.provedor === onde)),
    )
  }, [todas, periodo, modelo, onde, data])
  const linhas = useMemo(() => comparar(medidas), [medidas])
  const feitos = medidas.filter((m) => m.resultado === 'ok' && m.numeros !== null).slice(0, JANELA_P95).reverse()
  const barras = (f: (m: Medida) => number | null) => {
    const com = feitos.flatMap((m) => {
      const v = f(m)
      return v === null ? [] : [{ id: `${m.pedido_id}@${m.inicio_unix_ms}`, v, rotulo: `${m.pedido_id} · ${m.modelo} (${m.dispositivo})` }]
    })
    return { valores: com.slice(-40), janela: com.map((x) => x.v) }
  }
  const graficos: { titulo: string; f: (m: Medida) => number | null; formato: (v: number) => string; maior?: boolean }[] = [
    { titulo: 'Tempo até o 1º token', f: ttft, formato: ms },
    { titulo: 'Tempo até a resposta completa', f: total, formato: ms },
    { titulo: 'Velocidade (tokens por segundo)', f: velocidade, formato: (v) => `${num(v, 1)} tok/s`, maior: true },
  ]
  return (
    <div className="space-y-4">
      <h1 className="text-xl font-semibold">
        <RotuloComAjuda
          titulo="Desempenho"
          paraQueServe="Quanto cada pedido demorou e quanto gastou, dos modelos locais e dos online, e a comparação entre eles."
          comoConfigurar="Filtre por onde rodou, modelo e período. O histórico fica 90 dias em dados\desempenho: só números e nomes, nunca o texto dos pedidos."
          exemplo="Escolha “últimas 24 h” e compare a linha do Gemma na placa com a do Claude: 1º token, resposta completa, velocidade e custo."
          atencao="“Não informado” quer dizer que o provedor não mandou aquele número: ele não entra em soma nenhuma. O custo “estimado” é tokens informados × tabela de preço, sem o desconto do cache; quem cobra é o provedor. A velocidade dos online é a saída dividida pelo tempo do 1º token ao fim."
        >
          Desempenho
        </RotuloComAjuda>
      </h1>
      <div className="flex flex-wrap items-end gap-3">
        <Field label="onde rodou" className="w-52">
          <SelectField
            value={onde}
            onChange={setOnde}
            options={[{ value: 'todos', label: 'todos' }, { value: 'locais', label: 'só locais' }, { value: 'online', label: 'só online' }, ...provedores.map((p) => ({ value: p, label: `online · ${p}` }))]}
            aria-label="Onde rodou"
          />
        </Field>
        <Field label="modelo" className="w-72">
          <SelectField value={modelo} onChange={setModelo} emptyOption="todos" options={modelos.map((m) => ({ value: m, label: m }))} aria-label="Modelo" />
        </Field>
        <Field label="período" className="w-56">
          <SelectField value={periodo} onChange={setPeriodo} options={PERIODOS} aria-label="Período" />
        </Field>
        <Button variant="outline" onClick={() => setConfirmar(true)} disabled={todas.length === 0}>
          Limpar o histórico
        </Button>
      </div>
      {(error || erro) && <p className="text-sm text-destructive">{erro || mensagemDeErro(error)}</p>}
      <Card>
        <CardContent className="grid gap-6 p-4 md:grid-cols-2 lg:grid-cols-3">
          {feitos.length === 0 ? (
            <p className="text-sm text-muted-foreground md:col-span-2 lg:col-span-3">{!data ? 'Carregando…' : `Nenhum pedido concluído ${todas.length > 0 ? 'com estes filtros' : 'ainda'}.`}</p>
          ) : (
            graficos.map((g) => {
              const { valores, janela } = barras(g.f)
              return valores.length ? (
                <Barras key={g.titulo} titulo={g.titulo} valores={valores} janela={janela} formato={g.formato} maiorEhMelhor={g.maior} />
              ) : (
                <p key={g.titulo} className="text-sm text-muted-foreground">
                  {g.titulo}: {NAO_INFORMADO} nestes pedidos.
                </p>
              )
            })
          )}
        </CardContent>
      </Card>
      {linhas.length > 0 && (
        <Card>
          <CardHeader className="pb-2">
            <CardTitle className="text-base">Comparação por modelo e provedor</CardTitle>
          </CardHeader>
          <CardContent className="overflow-x-auto">
            <Comparar linhas={linhas} />
          </CardContent>
        </Card>
      )}
      <Placa />
      <Card>
        <CardHeader className="pb-2">
          <CardTitle className="text-base">
            Histórico de pedidos ({medidas.length}
            {medidas.length > 200 ? ', mostrando os 200 mais novos' : ''})
          </CardTitle>
        </CardHeader>
        <CardContent className="overflow-x-auto">
          <Historico medidas={medidas} />
        </CardContent>
      </Card>
      <Dialog open={confirmar} onOpenChange={setConfirmar}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Limpar o histórico de desempenho?</DialogTitle>
            <DialogDescription>Apaga as medidas de todos os pedidos, locais e online ({todas.length}). A lista da Depuração também usa este histórico. Não dá para desfazer.</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setConfirmar(false)}>
              Manter
            </Button>
            <Button
              variant="destructive"
              onClick={() => {
                setConfirmar(false)
                setErro('')
                void api
                  .limparDesempenho()
                  .then(() => qc.invalidateQueries({ queryKey: ['desempenho'] }))
                  .catch((e: unknown) => setErro(mensagemDeErro(e)))
              }}
            >
              Limpar
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  )
}
