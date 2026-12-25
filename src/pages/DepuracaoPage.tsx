// Depuração: a lista das chamadas (todas, de qualquer programa, locais e online) e, clicando numa, o que aconteceu por
// dentro: o pedido em partes, a linha do tempo, template, tokens, cada camada, cada token com candidatos e entropia,
// precisão — e, nas online, a chamada ao provedor (rede, tentativas, cabeçalhos, eventos). Pedidos do painel vêm completos; os do gRPC externo, conforme o
// detalhe configurado (Configurações › Detalhe dos pedidos externos).
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { ArrowLeft } from 'lucide-react'
import { useSearchParams } from 'react-router-dom'
import { Badge, Button, Card, CardContent, SelectField, Tabs, TabsContent, TabsList, TabsTrigger, cn } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import { useRegistro, usosDoPedido, type Pedido, type UsoNoPedido } from '@/api/registro'
import type { Evento } from '@/api/tipos'
import { useEstado } from '@/api/consultas'
import { DetalheOnline } from '@/components/depuracao/DetalheOnline'
import { ListaChamadas } from '@/components/depuracao/ListaChamadas'
import { PartesDoPedido } from '@/components/depuracao/PartesDoPedido'
import { BotaoRetencao } from '@/components/depuracao/Retencao'
import { SeloResultado } from '@/components/depuracao/SeloResultado'
import { montarLinhas, type Linha } from '@/components/depuracao/linhas'
import { ExportarDepuracao } from '@/components/ExportarDepuracao'
import { UsoDeFerramenta } from '@/components/FerramentasInternas'
import { CATEGORIAS, CATEGORIAS_PADRAO } from '@/lib/depuracao'
import { bytes, custoOnline, informado, ms, num, sci, visivel } from '@/lib/formato'

function Cartoes({ p }: { p: Pedido }) {
  const f = p.fimDepuracao
  const m = p.fim?.metricas
  const o = m?.online
  const ult = p.tokens[p.tokens.length - 1]
  const itens: [string, string][] = [
    ['situação', p.erro ? 'erro' : (p.fim?.motivo ?? 'gerando…')],
    // online: só o que o provedor informou (as contagens antigas do contrato são estimadas quando ele não informa)
    ['tokens do prompt', o ? informado(o.tokens_entrada) : String(m?.tokens_prompt ?? f?.tokens_prompt ?? '—')],
    [o ? 'lidos do cache do provedor' : 'reaproveitados do KV', o ? informado(o.tokens_cache) : m ? String(m.tokens_reusados) : '—'],
    ['tokens gerados', o ? informado(o.tokens_saida) : String(m?.tokens_gerados ?? p.tokens.length)],
    ['1º token (TTFT)', ms(m?.ttft_ms ?? f?.ttft_ms)],
    ['resposta completa', ms(m?.total_ms)],
    ['dispositivo', m?.dispositivo ?? '—'],
  ]
  if (o) itens.push(['velocidade', informado(o.tokens_por_segundo, (v) => `${num(v, 1)} tok/s`)])
  else
    itens.push(
      ['prefill', m ? `${num(m.prefill_tok_s, 0)} tok/s` : '—'],
      ['decode', m ? `${num(m.decode_tok_s, 1)} tok/s` : '—'],
      ['memória de geração', ult ? bytes(ult.bytes_estado) : '—'],
    )
  if (m?.provedor) itens.push(['provedor online', m.provedor], ['custo', custoOnline(o?.custo_usd, o?.custo_origem ?? '')])
  if (p.precisao) itens.push([`precisão ${p.precisao.modo}`, `KL ${sci(p.precisao.kl)}`])
  const usos = usosDoPedido(p)
  if (usos.length) itens.push(['ferramentas internas', `${usos.length} ${usos.length === 1 ? 'uso' : 'usos'}${usos.some((u) => u.erro) ? ' (com erro)' : ''}`])
  return (
    <div className="grid grid-cols-2 gap-2 md:grid-cols-5">
      {itens.map(([n, v]) => (
        <div key={n} className="rounded-md border border-border bg-card px-3 py-2">
          <p className="text-lg font-semibold tabular-nums">{v}</p>
          <p className="text-xs text-muted-foreground">{n}</p>
        </div>
      ))}
    </div>
  )
}

function linha(ev: Evento, filtro: Set<string>) {
  const [tipo, d] = Object.entries(ev.tipo ?? {})[0] ?? []
  let cat = ''
  let titulo: React.ReactNode = null
  let corpo: React.ReactNode = null
  if (tipo === 'Etapa') {
    const e = d as { categoria: string; nome: string; detalhe: string; duracao_ms: number }
    cat = e.categoria
    titulo = (
      <>
        <b>{e.nome}</b>
        {e.duracao_ms > 0 && <span className="text-muted-foreground"> · {ms(e.duracao_ms)}</span>}
      </>
    )
    if (e.detalhe)
      corpo =
        e.detalhe.length > 160 || e.detalhe.includes('\n') ? (
          <details open={['template', 'pedido'].includes(e.categoria)}>
            <summary className="cursor-pointer text-xs text-muted-foreground">detalhe</summary>
            <pre className="mt-1 max-h-80 overflow-auto whitespace-pre-wrap rounded bg-muted p-2 text-xs">{e.detalhe}</pre>
          </details>
        ) : (
          <p className="text-xs text-muted-foreground">{e.detalhe}</p>
        )
  } else if (tipo === 'Camada') {
    const c = d as { fase: string; passo: number; indice: number; tipo: string; ms: number; norma: number }
    cat = 'camada'
    titulo = `${c.fase}${c.fase === 'decode' ? ` #${c.passo}` : ''} · camada ${c.indice === 0 ? 'emb' : c.indice - 1} ${c.tipo} · ${ms(c.ms)} · ‖h‖ ${num(c.norma, 1)}`
  } else if (tipo === 'Token') {
    const t = d as { passo: number; texto: string; prob: number; entropia: number; forward_ms: number; pensamento: boolean }
    cat = 'token'
    titulo = (
      <>
        #{t.passo} <code className={cn('rounded bg-muted px-1', t.pensamento && 'italic text-muted-foreground')}>{visivel(t.texto)}</code> · p {num(t.prob * 100, 1)}% · H{' '}
        {num(t.entropia, 2)} bits · {ms(t.forward_ms)}
      </>
    )
  } else if (tipo === 'Precisao') {
    const q = d as { modo: string; kl: number; top1_igual: boolean; top5_comuns: number }
    cat = 'precisao'
    titulo = `f32 × ${q.modo} · KL ${sci(q.kl)} · top-1 ${q.top1_igual ? 'igual' : 'DIFERENTE'} · top-5 em comum ${q.top5_comuns}/5`
  } else if (tipo === 'Fim') {
    const f = d as { motivo: string; tokens_gerados: number; decode_tok_s: number }
    cat = 'fim'
    titulo = (
      <>
        <b>{f.motivo}</b> · {f.tokens_gerados} tokens · {num(f.decode_tok_s, 1)} tok/s
      </>
    )
  } else if (tipo === 'Erro') {
    cat = 'erro'
    titulo = (d as { mensagem: string }).mensagem
  }
  if (!filtro.has(cat)) return null
  return (
    <div key={ev.seq} className="grid grid-cols-[80px_100px_1fr] gap-2 border-b border-border/60 py-1.5 text-sm">
      <span className="text-right text-xs tabular-nums text-muted-foreground">{ms(ev.t_ms)}</span>
      <span>
        <Badge variant="outline">{cat}</Badge>
      </span>
      <div className="min-w-0">
        {titulo}
        {corpo}
      </div>
    </div>
  )
}

/** Um uso de ferramenta interna na linha do tempo (o tempo é contado do registro do pedido; aproximado). */
function linhaUso(u: UsoNoPedido, i: number, p: Pedido) {
  return (
    <div key={`uso-${i}`} className="grid grid-cols-[80px_100px_1fr] gap-2 border-b border-border/60 py-1.5 text-sm">
      <span className="text-right text-xs tabular-nums text-muted-foreground">{u.t !== undefined && p.t ? ms(Math.max(0, u.t - p.t)) : '—'}</span>
      <span>
        <Badge variant="outline">ferramenta</Badge>
      </span>
      <UsoDeFerramenta u={u} className="min-w-0 text-sm" />
    </div>
  )
}

function Tempo({ p }: { p: Pedido }) {
  const [filtro, setFiltro] = useState(() => new Set(CATEGORIAS_PADRAO))
  // os usos entram depois do evento que tinham visto chegar; os que vieram só no fim, no final
  const usos = filtro.has('ferramenta') ? usosDoPedido(p) : []
  const usosApos = (n: number) => usos.flatMap((u, i) => (u.aposEventos === n ? [linhaUso(u, i, p)] : []))
  const semPosicao = usos.flatMap((u, i) => (u.aposEventos === undefined || u.aposEventos > p.eventos.length ? [linhaUso(u, i, p)] : []))
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap gap-2 text-xs">
        mostrar:
        {CATEGORIAS.map((c) => (
          <label key={c} className="inline-flex items-center gap-1">
            <input
              type="checkbox"
              checked={filtro.has(c)}
              onChange={(e) => {
                const n = new Set(filtro)
                if (e.target.checked) n.add(c)
                else n.delete(c)
                setFiltro(n)
              }}
            />
            {c}
          </label>
        ))}
      </div>
      {p.mensagens.length > 0 && (
        <div className="rounded-md border border-border bg-muted/40 p-2 text-sm">
          {p.mensagens.map((m, i) => (
            <p key={i}>
              <b>{m.papel}:</b> {m.texto ?? '(conteúdo não guardado)'}
            </p>
          ))}
        </div>
      )}
      <div>
        {usosApos(0)}
        {p.eventos.flatMap((ev, i) => [linha(ev, filtro), ...usosApos(i + 1)])}
        {semPosicao}
      </div>
      {p.fim && (
        <div className="rounded-md border border-success/30 bg-success-muted p-2 text-sm">
          <b>Resposta:</b> <span className="whitespace-pre-wrap">{p.fim.texto}</span>
        </div>
      )}
    </div>
  )
}

function Tokens({ p }: { p: Pedido }) {
  if (!p.tokens.length) return <p className="text-sm text-muted-foreground">Sem tokens registrados (pedidos externos só têm tokens com detalhe “básico” ou “depuração”).</p>
  const max = Math.max(...p.tokens.map((t) => t.forward_ms), 1)
  return (
    <table className="w-full text-sm">
      <thead className="text-left text-xs text-muted-foreground">
        <tr>
          <th className="py-1">#</th>
          <th>pos</th>
          <th>token</th>
          <th>id</th>
          <th>prob</th>
          <th>rank</th>
          <th>entropia</th>
          <th>candidatos</th>
          <th>forward</th>
          <th>memória</th>
        </tr>
      </thead>
      <tbody>
        {p.tokens.map((t) => (
          <tr key={t.passo} className="border-t border-border/60 align-top">
            <td className="py-1 tabular-nums">{t.passo}</td>
            <td className="tabular-nums">{t.posicao}</td>
            <td>
              <code className={cn('rounded bg-muted px-1', t.pensamento && 'italic text-muted-foreground')}>{visivel(t.texto)}</code>
            </td>
            <td className="font-mono text-xs">{t.id}</td>
            <td className="tabular-nums">{t.candidatos?.length ? `${num(t.prob * 100, 1)}%` : '—'}</td>
            <td className="tabular-nums">{t.candidatos?.length ? t.rank : '—'}</td>
            <td className="tabular-nums">{t.candidatos?.length ? num(t.entropia, 2) : '—'}</td>
            <td className="text-xs">
              {(t.candidatos ?? []).map((c) => (
                <span key={c.id} className="mr-2 whitespace-nowrap">
                  <code className="rounded bg-muted px-1">{visivel(c.texto)}</code> {num(c.prob * 100, 1)}%
                </span>
              ))}
            </td>
            <td className="min-w-28">
              <div className="h-1.5 rounded bg-primary/60" style={{ width: `${(t.forward_ms / max) * 80}px` }} />
              <span className="text-xs tabular-nums">{ms(t.forward_ms)}</span>
            </td>
            <td className="text-xs tabular-nums">{bytes(t.bytes_estado)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  )
}

function Camadas({ p }: { p: Pedido }) {
  const pre = p.camadas.filter((c) => c.fase === 'prefill')
  const dec = p.camadas.filter((c) => c.fase === 'decode')
  if (!pre.length) return <p className="text-sm text-muted-foreground">Sem dados de camadas (só pedidos do painel, com detalhe “depuração”).</p>
  const mediaDec = new Map<number, number[]>()
  dec.forEach((c) => mediaDec.set(c.indice, [...(mediaDec.get(c.indice) ?? []), c.ms]))
  const max = Math.max(...pre.map((c) => c.ms), 1e-9)
  const total = pre.reduce((s, c) => s + c.ms, 0)
  const porTipo = new Map<string, { n: number; ms: number }>()
  pre.forEach((c) => {
    const t = porTipo.get(c.tipo) ?? { n: 0, ms: 0 }
    porTipo.set(c.tipo, { n: t.n + 1, ms: t.ms + c.ms })
  })
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap gap-2">
        {[...porTipo].map(([t, v]) => (
          <Badge key={t} variant="outline">
            {t}: {v.n}× · {ms(v.ms)} ({num((100 * v.ms) / total, 0)}%)
          </Badge>
        ))}
      </div>
      <table className="w-full text-sm">
        <thead className="text-left text-xs text-muted-foreground">
          <tr>
            <th>camada</th>
            <th>tipo</th>
            <th>prefill</th>
            <th>partes</th>
            {dec.length > 0 && <th>decode (média)</th>}
            <th>‖h‖</th>
            <th>média</th>
            <th>desvio</th>
            <th>max |h|</th>
          </tr>
        </thead>
        <tbody>
          {pre.map((c) => {
            const md = mediaDec.get(c.indice)
            return (
              <tr key={c.indice} className="border-t border-border/60">
                <td className="py-1 tabular-nums">{c.indice === 0 ? 'emb' : c.indice - 1}</td>
                <td className="font-mono text-xs">{c.tipo}</td>
                <td className="min-w-36">
                  <div className="h-1.5 rounded bg-primary/60" style={{ width: `${(c.ms / max) * 100}px` }} />
                  <span className="text-xs tabular-nums">{ms(c.ms)}</span>
                </td>
                <td className="font-mono text-xs">{(c.partes ?? []).map((x) => `${x.nome} ${num(x.ms, 1)}`).join(' · ')}</td>
                {dec.length > 0 && <td className="tabular-nums">{md ? ms(md.reduce((a, b) => a + b, 0) / md.length) : '—'}</td>}
                <td className="tabular-nums">{num(c.norma, 1)}</td>
                <td className="tabular-nums">{num(c.media, 4)}</td>
                <td className="tabular-nums">{num(c.desvio, 3)}</td>
                <td className="tabular-nums">{num(c.max_abs, 1)}</td>
              </tr>
            )
          })}
        </tbody>
      </table>
    </div>
  )
}

function PrecisaoAba({ p }: { p: Pedido }) {
  const q = p.precisao
  if (!q) return <p className="text-sm text-muted-foreground">Sem comparação neste pedido. Na Conversa, escolha “comparar precisão” antes de enviar.</p>
  return (
    <div className="space-y-3">
      <div className="grid grid-cols-2 gap-2 md:grid-cols-4">
        {[
          ['modo comparado ao f32', q.modo],
          ['erro relativo dos logits', sci(q.erro_logits)],
          ['KL do próximo token (bits)', sci(q.kl)],
          ['token mais provável', q.top1_igual ? 'igual' : 'diferente'],
        ].map(([n, v]) => (
          <div key={n} className="rounded-md border border-border px-3 py-2">
            <p className={cn('text-lg font-semibold', n === 'token mais provável' && (q.top1_igual ? 'text-success' : 'text-destructive'))}>{v}</p>
            <p className="text-xs text-muted-foreground">{n}</p>
          </div>
        ))}
      </div>
      <table className="w-full text-sm">
        <thead className="text-left text-xs text-muted-foreground">
          <tr>
            <th>camada</th>
            <th>tipo</th>
            <th>erro relativo</th>
            <th>cosseno</th>
          </tr>
        </thead>
        <tbody>
          {q.camadas.map((c) => (
            <tr key={c.indice} className="border-t border-border/60">
              <td className="py-1 tabular-nums">{c.indice === 0 ? 'emb' : c.indice - 1}</td>
              <td className="font-mono text-xs">{c.tipo}</td>
              <td className="tabular-nums">{sci(c.erro_relativo)}</td>
              <td className="tabular-nums">{num(c.cosseno, 6)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

function Detalhe({ l }: { l: Linha }) {
  const { data: online } = useQuery({
    queryKey: ['chamadas-online', l.chave, l.resultado],
    queryFn: api.chamadasOnline,
    enabled: l.provedor !== '' && l.resultado !== null,
  })
  const [qual, setQual] = useState('')
  // as chamadas deste pedido: mesmo id, dentro do tempo dele (mais de uma com ferramentas internas)
  const ate = l.medida ? l.t + l.medida.duracao_ms + 1000 : Infinity
  const chamadas = (online?.chamadas ?? []).filter((c) => c.pedido_id === l.id && c.inicio_unix_ms >= l.t && c.inicio_unix_ms <= ate).reverse()
  const chamada = chamadas.find((c) => c.id === qual) ?? chamadas[0]
  const p = l.pedido
  if (!p && !chamada)
    return (
      <Card>
        <CardContent className="space-y-2 p-4 text-sm">
          {l.erro && <p className="text-destructive">{l.erro}</p>}
          <p className="text-muted-foreground">
            O pedido em si está <b>não registrado</b>: ele é de uma abertura anterior do motor, e dele só ficaram as medidas (tela Desempenho).
            {l.provedor !== '' && ' A chamada ao provedor já saiu da retenção, foi apagada ou nem chegou a sair.'}
          </p>
        </CardContent>
      </Card>
    )
  return (
    <>
      {p && !chamada && <Cartoes p={p} />}
      <Card className="min-h-0 flex-1 overflow-hidden">
        <CardContent className="h-full p-3">
          <Tabs defaultValue={p ? 'pedido' : 'online'} className="flex h-full flex-col">
            <TabsList className="w-fit">
              {p && <TabsTrigger value="pedido">Pedido</TabsTrigger>}
              {chamada && <TabsTrigger value="online">Chamada ao provedor</TabsTrigger>}
              {p && <TabsTrigger value="tempo">Linha do tempo</TabsTrigger>}
              {p && l.provedor === '' && (
                <>
                  <TabsTrigger value="tokens">Tokens</TabsTrigger>
                  <TabsTrigger value="camadas">Camadas</TabsTrigger>
                  <TabsTrigger value="precisao">Precisão</TabsTrigger>
                </>
              )}
              {p && <TabsTrigger value="json">JSON</TabsTrigger>}
            </TabsList>
            <div className="min-h-0 flex-1 overflow-auto pt-2">
              {chamada && (
                <TabsContent value="online" className="space-y-3">
                  {chamadas.length > 1 && (
                    <SelectField
                      value={chamada.id}
                      onChange={setQual}
                      options={chamadas.map((c, i) => ({ value: c.id, label: `rodada ${i + 1} de ${chamadas.length}`, hint: `${ms(c.medidas.total_ms)} · ${c.fim || c.motivo}` }))}
                      aria-label="Rodada"
                    />
                  )}
                  <DetalheOnline key={chamada.id} id={chamada.id} />
                </TabsContent>
              )}
              {p && (
                <>
                  <TabsContent value="pedido">
                    <PartesDoPedido p={p} />
                  </TabsContent>
                  <TabsContent value="tempo">
                    <Tempo p={p} />
                  </TabsContent>
                  <TabsContent value="tokens">
                    <Tokens p={p} />
                  </TabsContent>
                  <TabsContent value="camadas">
                    <Camadas p={p} />
                  </TabsContent>
                  <TabsContent value="precisao">
                    <PrecisaoAba p={p} />
                  </TabsContent>
                  <TabsContent value="json">
                    <pre className="whitespace-pre-wrap text-xs">{JSON.stringify(p, null, 2)}</pre>
                  </TabsContent>
                </>
              )}
            </div>
          </Tabs>
        </CardContent>
      </Card>
    </>
  )
}

export default function DepuracaoPage() {
  const reg = useRegistro()
  const { data: estado } = useEstado()
  const { data, error } = useQuery({ queryKey: ['desempenho'], queryFn: () => api.desempenho(5000), refetchInterval: 3000 })
  const [busca, setBusca] = useSearchParams()
  const pedidos = reg.ordem.map((id) => reg.pedidos.get(id)!).filter((p) => p.t || p.fim)
  const linhas = montarLinhas(data?.medidas ?? [], pedidos)
  const id = busca.get('pedido')
  const t = Number(busca.get('t') ?? 0)
  // o link da Conversa só traz o id: vale o mais novo com ele
  const atual = id === null ? undefined : linhas.find((l) => l.id === id && (!t || l.t === t))
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        {id === null ? (
          <h1 className="text-xl font-semibold">Depuração</h1>
        ) : (
          <Button variant="outline" size="sm" onClick={() => setBusca({})}>
            <ArrowLeft className="h-4 w-4" /> Todas as chamadas
          </Button>
        )}
        {atual && (
          <span className="flex flex-wrap items-center gap-2 text-sm">
            <code>{atual.id}</code> {atual.modelo} · {atual.origem} · {new Date(atual.t).toLocaleString('pt-BR')} <SeloResultado r={atual.resultado} erro={atual.erro} />
          </span>
        )}
        <span className="ml-auto flex flex-wrap gap-2">
          <BotaoRetencao />
          <ExportarDepuracao pedidos={[...pedidos].reverse()} atual={atual?.pedido?.id ?? ''} versaoMotor={estado?.versao ?? ''} />
        </span>
      </div>
      {error && <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>}
      {id === null ? (
        <Card>
          <CardContent className="p-3">
            <ListaChamadas linhas={linhas} aoAbrir={(l) => setBusca({ pedido: l.id, t: String(l.t) })} />
          </CardContent>
        </Card>
      ) : atual ? (
        <Detalhe key={atual.chave} l={atual} />
      ) : (
        <p className="text-sm text-muted-foreground">Esta chamada não está registrada (o histórico pode ter sido limpo).</p>
      )}
    </div>
  )
}
