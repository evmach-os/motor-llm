// O detalhe de uma chamada a um provedor online: a linha do tempo da rede, as tentativas, os cabeçalhos, os limites, o
// corpo do pedido, a resposta e os eventos do streaming. As chaves já vêm mascaradas do motor.
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Download, Loader2 } from 'lucide-react'
import { Button, Tabs, TabsContent, TabsList, TabsTrigger } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { ChamadaOnline, ConteudoChamada, TentativaOnline } from '@/api/tipos'
import { NAO_INFORMADO, bytes, custoOnline, informado, ms, num } from '@/lib/formato'
import { limitesDe } from '@/lib/medidas'
import { Bloco, PartesDaChamada, Texto } from './PartesDoPedido'
import { SeloResultado } from './SeloResultado'

function Pares({ itens, vazio }: { itens: [string, string][]; vazio: string }) {
  if (!itens.length) return <p className="text-sm text-muted-foreground">{vazio}</p>
  return (
    <dl className="grid grid-cols-[minmax(10rem,auto)_1fr] gap-x-4 gap-y-0.5 text-xs">
      {itens.map(([k, v], i) => (
        <div key={i} className="contents">
          <dt className="font-mono text-muted-foreground">{k}</dt>
          <dd className="break-all font-mono">{v}</dd>
        </div>
      ))}
    </dl>
  )
}

function Medidas({ c }: { c: ChamadaOnline }) {
  const m = c.medidas
  const itens: [string, string][] = [
    ['modelo pedido', m.modelo_pedido],
    ['modelo que respondeu', m.modelo_respondeu ?? NAO_INFORMADO],
    ['código HTTP', m.status_http === null ? 'sem resposta' : String(m.status_http)],
    ['tempo total', ms(m.total_ms)],
    ['1º token (do envio)', informado(m.ttft_ms, ms)],
    ['velocidade', informado(m.tokens_por_segundo, (v) => `${num(v, 1)} tok/s`)],
    ['tokens de entrada', informado(m.tokens_entrada)],
    ['lidos do cache', informado(m.tokens_cache)],
    ['gravados no cache', informado(m.tokens_cache_escrita)],
    ['tokens de saída', informado(m.tokens_saida)],
    ['de raciocínio', informado(m.tokens_raciocinio)],
    ['custo', custoOnline(m.custo_usd, m.custo_origem)],
    ['repetições', String(m.repeticoes)],
    ['id no provedor', m.id_no_provedor ?? NAO_INFORMADO],
  ]
  return (
    <div className="grid grid-cols-2 gap-2 md:grid-cols-4 xl:grid-cols-7">
      {itens.map(([n, v]) => (
        <div key={n} className="min-w-0 rounded-md border border-border bg-card px-3 py-2">
          <p className="truncate text-sm font-semibold tabular-nums" title={v}>
            {v}
          </p>
          <p className="text-xs text-muted-foreground">{n}</p>
        </div>
      ))}
    </div>
  )
}

/** Cada trecho entre dois marcos, numa escala só. */
function LinhaDoTempo({ c }: { c: ChamadaOnline }) {
  const total = Math.max(c.medidas.total_ms, ...c.linha_do_tempo.map((m) => m.ms), 1)
  return (
    <ul className="space-y-1">
      {c.linha_do_tempo.map((m, i) => {
        const antes = i ? c.linha_do_tempo[i - 1].ms : 0
        return (
          <li
            key={i}
            className="grid grid-cols-[minmax(10rem,18rem)_1fr_5rem_6rem] items-center gap-3 text-sm"
            title={`${m.nome}: ${ms(m.ms)} desde o começo, ${ms(m.ms - antes)} desde o marco anterior`}
          >
            <span className="truncate">{m.nome}</span>
            <span className="relative h-2 rounded-sm bg-muted">
              <span className="absolute h-2 rounded-sm bg-primary/70" style={{ left: `${(antes / total) * 100}%`, width: `max(2px, ${((m.ms - antes) / total) * 100}%)` }} />
            </span>
            <span className="text-right text-xs tabular-nums">{ms(m.ms)}</span>
            <span className="text-right text-xs tabular-nums text-muted-foreground">{i ? `+${ms(m.ms - antes)}` : ''}</span>
          </li>
        )
      })}
    </ul>
  )
}

function Tentativa({ t, corpo }: { t: TentativaOnline; corpo?: string }) {
  const d = (v: number | null, sem = '—') => (v === null ? sem : ms(v))
  const rede = t.conexao_reaproveitada ? 'conexão reaproveitada (sem DNS, TCP nem TLS)' : `DNS ${d(t.dns_ms)} · TCP ${d(t.tcp_ms)} · TLS ${d(t.tls_ms, 'não houve')}`
  return (
    <div className="space-y-2 rounded-md border border-border p-3">
      <p className="text-sm">
        <b>Tentativa {t.numero}</b> · {t.status === null ? 'sem resposta HTTP' : `HTTP ${t.status}`} · {t.motivo ? <span className="text-destructive">{t.motivo}</span> : 'deu certo'}
      </p>
      <p className="text-xs text-muted-foreground">
        começou em {ms(t.inicio_ms)} · {rede} · enviado em {d(t.enviado_ms)} · cabeçalhos em {d(t.resposta_ms)}
        {t.espera_ms !== null && ` · esperou ${ms(t.espera_ms)} antes de tentar de novo`}
      </p>
      {t.mensagem && <p className="text-sm text-destructive">{t.mensagem}</p>}
      {corpo !== undefined && <Texto className="max-h-56 text-xs">{corpo}</Texto>}
      <details>
        <summary className="cursor-pointer text-xs text-muted-foreground">cabeçalhos da resposta ({t.cabecalhos.length})</summary>
        <div className="pt-2">
          <Pares itens={t.cabecalhos} vazio="nenhum" />
        </div>
      </details>
    </div>
  )
}

function Eventos({ k }: { k: ConteudoChamada }) {
  const [quantos, setQuantos] = useState(200)
  if (!k.eventos.length) return <p className="text-sm text-muted-foreground">Nenhum evento: a resposta não chegou a começar, ou não veio em streaming.</p>
  return (
    <div className="space-y-2">
      <table className="w-full text-xs">
        <thead className="text-left text-muted-foreground">
          <tr>
            <th className="w-20 py-1">quando</th>
            <th className="w-40">evento</th>
            <th>dado</th>
          </tr>
        </thead>
        <tbody>
          {k.eventos.slice(0, quantos).map((e, i) => (
            <tr key={i} className="border-t border-border/60 align-top">
              <td className="py-1 tabular-nums">{ms(e.ms)}</td>
              <td className="font-mono">{e.evento || 'data'}</td>
              <td className="break-all font-mono">{e.dado}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {k.eventos.length > quantos && (
        <Button size="sm" variant="outline" onClick={() => setQuantos(quantos + 500)}>
          Mostrar mais ({k.eventos.length - quantos} restantes)
        </Button>
      )}
      {k.eventos_cortados > 0 && <p className="text-xs text-muted-foreground">+{k.eventos_cortados} eventos passaram do limite e não foram guardados.</p>}
    </div>
  )
}

export function DetalheOnline({ id }: { id: string }) {
  const { data, error } = useQuery({ queryKey: ['chamada-online', id], queryFn: () => api.chamadaOnline(id), staleTime: Infinity })
  const [msg, setMsg] = useState('')
  const [ocupado, setOcupado] = useState(false)
  if (error) return <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>
  if (!data) return <p className="text-sm text-muted-foreground">carregando…</p>
  const { chamada: c, conteudo: k } = data
  const exportar = async () => {
    setOcupado(true)
    try {
      const r = await api.exportarChamada(c.id)
      setMsg(`Salvo (${bytes(r.bytes)}): ${r.caminho}`)
    } catch (e) {
      setMsg(mensagemDeErro(e))
    } finally {
      setOcupado(false)
    }
  }
  const semConteudo = (
    <p className="text-sm text-muted-foreground">O conteúdo desta chamada não foi guardado (opção desligada) ou já foi apagado. Os tempos, os tokens e os cabeçalhos continuam nas outras abas.</p>
  )
  // os corpos de erro foram guardados na ordem das tentativas que falharam com resposta
  const comCorpo = c.tentativas.filter((t) => t.motivo !== '' && t.status !== null)
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-2 text-sm">
        <SeloResultado r={c.resultado} erro={c.erro} />
        <code className="break-all text-xs">
          {c.metodo} {c.url}
        </code>
        <Button size="sm" variant="outline" className="ml-auto" disabled={ocupado} onClick={() => void exportar()}>
          {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <Download className="h-4 w-4" />} Exportar esta chamada
        </Button>
      </div>
      {msg && <p className="break-all text-xs text-muted-foreground">{msg}</p>}
      {c.erro && <p className="text-sm text-destructive">{c.erro}</p>}
      <Medidas c={c} />
      <Tabs defaultValue="tempo">
        <TabsList>
          <TabsTrigger value="tempo">Linha do tempo</TabsTrigger>
          <TabsTrigger value="partes">Pedido e resposta</TabsTrigger>
          <TabsTrigger value="tentativas">Tentativas ({c.tentativas.length})</TabsTrigger>
          <TabsTrigger value="cabecalhos">Cabeçalhos e limites</TabsTrigger>
          <TabsTrigger value="eventos">Eventos{k ? ` (${k.eventos.length})` : ''}</TabsTrigger>
          <TabsTrigger value="corpo">Corpo enviado</TabsTrigger>
        </TabsList>
        <TabsContent value="tempo" className="pt-2">
          <LinhaDoTempo c={c} />
        </TabsContent>
        <TabsContent value="partes" className="pt-2">
          {k ? <PartesDaChamada k={k} /> : semConteudo}
        </TabsContent>
        <TabsContent value="tentativas" className="space-y-2 pt-2">
          {c.tentativas.length === 0 && <p className="text-sm text-muted-foreground">Nada chegou a sair do computador.</p>}
          {c.tentativas.map((t) => (
            <Tentativa key={t.numero} t={t} corpo={comCorpo.includes(t) ? k?.erros[comCorpo.indexOf(t)] : undefined} />
          ))}
        </TabsContent>
        <TabsContent value="cabecalhos" className="space-y-4 pt-2">
          <Bloco titulo="limites restantes">
            <Pares itens={limitesDe(c.medidas)} vazio={`${NAO_INFORMADO} pelo provedor`} />
          </Bloco>
          <Bloco titulo="cabeçalhos enviados (os de autorização, sempre mascarados)">
            <Pares itens={c.cabecalhos_pedido} vazio="nenhum" />
          </Bloco>
          <Bloco titulo="cabeçalhos da última resposta">
            <Pares itens={c.tentativas[c.tentativas.length - 1]?.cabecalhos ?? []} vazio="sem resposta" />
          </Bloco>
        </TabsContent>
        <TabsContent value="eventos" className="pt-2">
          {k ? <Eventos k={k} /> : semConteudo}
        </TabsContent>
        <TabsContent value="corpo" className="pt-2">
          {k ? <Texto className="max-h-[60vh] text-xs">{JSON.stringify(k.pedido, null, 2)}</Texto> : semConteudo}
        </TabsContent>
      </Tabs>
    </div>
  )
}
