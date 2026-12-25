// Conexões: por onde outros programas falam com o motor (gRPC externo), quem está conectado e as sessões
// abertas — com um teste que prova que a porta de entrada funciona e um exemplo de código.
import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Copy, Download, PlugZap, X } from 'lucide-react'
import { Badge, Button, Card, CardContent, CardHeader, CardTitle } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import { useEstado, useOnline } from '@/api/consultas'
import type { ResultadoTeste } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { bytes, hora, ms } from '@/lib/formato'

const EXEMPLO = `// C# (.NET) com Grpc.Net.Client + o contrato motorllm.proto (protocolo/proto/motorllm.proto).
// O guia completo, com uma biblioteca pronta: docs/INTEGRACAO_MODBRIDGE.md
using var canal = GrpcChannel.ForAddress("http://127.0.0.1:47950");
var motor = new Motor.MotorClient(canal);
using var conversa = motor.Canal();
await conversa.RequestStream.WriteAsync(new DoCliente { Ola = new Ola { Cliente = "meu-jogo", VersaoProtocolo = 1 } });
await conversa.RequestStream.WriteAsync(new DoCliente { AbrirSessao = new AbrirSessao {
    PedidoId = "a1", SessaoId = "companheiro", System = "Você é o companheiro do jogador.", Reaproveitar = true } });
await conversa.RequestStream.WriteAsync(new DoCliente { Gerar = new Gerar {
    PedidoId = "g1", SessaoId = "companheiro", Partes = { new Parte { Texto = "Oi! Tudo bem?" } } } });
await foreach (var m in conversa.ResponseStream.ReadAllAsync()) {
    if (m.Delta is { } d) Console.Write(d.Texto);          // o texto chega token a token
    if (m.Fim is { } f && f.PedidoId == "g1") break;       // f.Metricas: TTFT, tok/s, reaproveitados
}`

function Resultado({ nome, r }: { nome: string; r?: ResultadoTeste }) {
  if (!r) return null
  return (
    <p className="text-sm">
      {nome}: {r.ok ? <Badge>ok · {ms(r.ms)} por chamada</Badge> : <span className="text-destructive">{r.erro}</span>}
    </p>
  )
}

/** O chat do VS Code usando os modelos daqui: instalar a extensão é tudo. */
function CartaoVscode({ http, pastaDados }: { http?: string | null; pastaDados?: string }) {
  const qc = useQueryClient()
  const { data: s, isLoading } = useQuery({ queryKey: ['vscode'], queryFn: api.vscode, staleTime: 60_000 })
  const [instalando, setInstalando] = useState(false)
  const [erro, setErro] = useState('')
  const emDia = !!s?.instalada && s.instalada === s.versao
  const instalar = async () => {
    setErro('')
    setInstalando(true)
    try {
      qc.setQueryData(['vscode'], await api.instalarVscode())
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setInstalando(false)
    }
  }
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">
          <RotuloComAjuda
            titulo="VS Code"
            paraQueServe="Usa os modelos daqui no chat e no agente do VS Code, com arquivos, imagens, as ferramentas dele e os seus MCPs."
            comoConfigurar="Instale a extensão, recarregue o VS Code e escolha o modelo no seletor do chat (se não aparecer, abra “Gerenciar modelos”). O tamanho do contexto vem do modelo e da memória livre."
            exemplo="Outros programas que falam o formato da OpenAI (Continue, Cline) usam o mesmo endereço, com /v1 no fim e qualquer chave."
            atencao="Só local (127.0.0.1), sem chave. Conversas longas são compactadas sozinhas, e o plano de onde parou fica na pasta de memórias."
          >
            VS Code
          </RotuloComAjuda>
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-2 text-sm">
        <p>
          API: <code>{http ? `http://${http}/v1` : 'desligada'}</code>
        </p>
        {pastaDados && (
          <p>
            memórias das conversas: <code>{pastaDados}\memorias</code>
          </p>
        )}
        <p>
          extensão:{' '}
          {isLoading ? 'verificando…' : emDia ? <Badge>instalada · {s?.instalada}</Badge> : s?.instalada ? `há uma versão nova (${s.instalada} → ${s.versao})` : 'não instalada'}
        </p>
        <div className="flex flex-wrap gap-2">
          <Button size="sm" variant={emDia ? 'outline' : 'default'} disabled={instalando || isLoading || !s?.vscode} onClick={() => void instalar()}>
            <PlugZap className="h-4 w-4" /> {instalando ? 'Instalando…' : emDia ? 'Reinstalar' : s?.instalada ? 'Atualizar' : 'Instalar no VS Code'}
          </Button>
          <Button size="sm" variant="outline" asChild>
            <a href="/api/vscode/extensao" download>
              <Download className="h-4 w-4" /> Baixar a extensão (.vsix)
            </a>
          </Button>
        </div>
        {s && !s.vscode && <p className="text-muted-foreground">Não achei o VS Code nesta máquina. Baixe a extensão e use “Instalar do VSIX…” nele.</p>}
        {erro && <p className="text-destructive">{erro}</p>}
      </CardContent>
    </Card>
  )
}

export default function ConexoesPage() {
  const qc = useQueryClient()
  const { data: estado } = useEstado()
  const { data: conexoes } = useQuery({ queryKey: ['conexoes'], queryFn: api.conexoes, refetchInterval: 2000 })
  const { data: sessoes } = useQuery({ queryKey: ['sessoes'], queryFn: api.sessoes, refetchInterval: 2000 })
  const [teste, setTeste] = useState<{ tcp?: ResultadoTeste; pipe?: ResultadoTeste } | null>(null)
  const [erro, setErro] = useState('')
  const [copiado, setCopiado] = useState(false)
  const pipe = estado?.acessos.pipe
  const tcp = estado?.acessos.tcp
  return (
    <div className="space-y-4">
      <h1 className="text-xl font-semibold">Conexões</h1>
      <CartaoVscode http={estado?.acessos.http} pastaDados={estado?.pasta_dados} />
      <Card>
        <CardHeader className="pb-2">
          <CardTitle className="text-base">
            <RotuloComAjuda
              titulo="gRPC externo"
              paraQueServe="A porta de entrada para outros programas desta máquina (o jogo, o modbridge) usarem os modelos: conversa em fluxo, sessões, imagem."
              comoConfigurar="O cliente tenta o named pipe primeiro (mais rápido) e depois o TCP. A variável MOTORLLM_ENDERECO (pipe://nome ou tcp://host:porta) força um. Endereços em Configurações."
              exemplo="O script do companheiro abre o canal uma vez, abre a sessão “companheiro” e pede uma fala a cada interação."
              atencao="Só local (127.0.0.1 e pipe), sem chave: qualquer programa desta máquina pode usar."
            >
              Acessos do gRPC externo
            </RotuloComAjuda>
          </CardTitle>
        </CardHeader>
        <CardContent className="space-y-2 text-sm">
          <p>
            named pipe: <code>{pipe ?? 'desligado'}</code>
          </p>
          <p>
            TCP: <code>{tcp ?? 'desligado'}</code>
          </p>
          <p>
            contrato: <code>motorllm.v1</code> (versão {estado?.versao_protocolo ?? '—'}) — <code>protocolo/proto/motorllm.proto</code>
          </p>
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              setErro('')
              api
                .testarGrpc()
                .then(setTeste)
                .catch((e) => setErro(mensagemDeErro(e)))
            }}
          >
            <PlugZap className="h-4 w-4" /> Testar a conexão
          </Button>
          {teste && (
            <div className="space-y-1">
              <Resultado nome="pipe" r={teste.pipe} />
              <Resultado nome="TCP" r={teste.tcp} />
            </div>
          )}
          {erro && <p className="text-destructive">{erro}</p>}
        </CardContent>
      </Card>

      <div className="grid gap-4 xl:grid-cols-2">
        <Card>
          <CardHeader className="pb-2">
            <CardTitle className="text-base">Clientes conectados ({conexoes?.length ?? 0})</CardTitle>
          </CardHeader>
          <CardContent>
            {!conexoes?.length ? (
              <p className="text-sm text-muted-foreground">Nenhum programa conectado agora.</p>
            ) : (
              <table className="w-full text-sm">
                <thead className="text-left text-xs text-muted-foreground">
                  <tr>
                    <th>cliente</th>
                    <th>por</th>
                    <th>desde</th>
                    <th>pedidos</th>
                  </tr>
                </thead>
                <tbody>
                  {conexoes.map((c) => (
                    <tr key={c.id} className="border-t border-border/60">
                      <td className="py-1">{c.cliente}</td>
                      <td>{c.transporte}</td>
                      <td className="tabular-nums">{hora(c.desde_ms)}</td>
                      <td className="tabular-nums">{c.pedidos}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </CardContent>
        </Card>
        <Card>
          <CardHeader className="pb-2">
            <CardTitle className="text-base">
              <RotuloComAjuda
                titulo="Sessões"
                paraQueServe="Cada sessão guarda a conversa e o KV (a memória do que o modelo já leu): o próximo turno processa só a mensagem nova."
                comoConfigurar="Os programas abrem sessões pelo nome (ex.: “companheiro”). Fechar aqui libera a memória; o programa reabre quando precisar."
                exemplo="Um script recarregado a quente reabre “companheiro” e continua a conversa sem reprocessar nada."
              >
                Sessões abertas ({sessoes?.length ?? 0})
              </RotuloComAjuda>
            </CardTitle>
          </CardHeader>
          <CardContent>
            {!sessoes?.length ? (
              <p className="text-sm text-muted-foreground">Nenhuma sessão aberta.</p>
            ) : (
              <table className="w-full text-sm">
                <thead className="text-left text-xs text-muted-foreground">
                  <tr>
                    <th>sessão</th>
                    <th>modelo</th>
                    <th>mensagens</th>
                    <th>tokens no KV</th>
                    <th>memória</th>
                    <th>ociosa</th>
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {sessoes.map((s, i) => (
                    <tr key={s.id ?? i} className="border-t border-border/60">
                      <td className="py-1 font-mono text-xs">{s.ocupada ? '(gerando…)' : s.id}</td>
                      <td className="text-xs">{s.modelo}</td>
                      <td className="tabular-nums">{s.mensagens}</td>
                      <td className="tabular-nums">{s.tokens}</td>
                      <td className="tabular-nums">{bytes(s.kv)}</td>
                      <td className="tabular-nums">{s.ociosa_s} s</td>
                      <td>
                        {!s.ocupada && (
                          <button
                            type="button"
                            aria-label={`Fechar a sessão ${s.id}`}
                            className="text-muted-foreground hover:text-destructive"
                            onClick={() => void api.fecharSessao(s.id).then(() => qc.invalidateQueries({ queryKey: ['sessoes'] }))}
                          >
                            <X className="h-4 w-4" />
                          </button>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </CardContent>
        </Card>
      </div>

      <Reservas />
      <Card>
        <CardHeader className="flex-row items-center justify-between pb-2">
          <CardTitle className="text-base">Exemplo de cliente (C#)</CardTitle>
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              void navigator.clipboard.writeText(EXEMPLO).then(() => {
                setCopiado(true)
                setTimeout(() => setCopiado(false), 1500)
              })
            }}
          >
            <Copy className="h-4 w-4" /> {copiado ? 'copiado' : 'copiar'}
          </Button>
        </CardHeader>
        <CardContent>
          <pre className="overflow-x-auto rounded-md bg-muted p-3 text-xs leading-relaxed">{EXEMPLO}</pre>
        </CardContent>
      </Card>
      <ResumoOnline />
    </div>
  )
}

/** A memória que um jogo ou programa reservou: enquanto ele estiver conectado, o motor não a ocupa. */
function Reservas() {
  const { data } = useEstado()
  if (!data?.reservas.length) return null
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">
          <RotuloComAjuda
            titulo="Memória reservada"
            paraQueServe="Um jogo pode reservar memória da placa e da RAM (rpc Reservar). O motor não ocupa o que foi reservado e tira da memória o que estiver parado."
            comoConfigurar="Nada a fazer aqui: a reserva some sozinha quando o programa fecha."
            exemplo="O evengia-runtime reserva 6 GB: o modelo de conversa passa a responder pela RAM até o jogo fechar."
          >
            Memória reservada
          </RotuloComAjuda>
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-1 text-sm">
        {data.reservas.map((r) => (
          <p key={r.id}>
            <b>{r.cliente}</b>: {[r.vram > 0 && `${bytes(r.vram)} da ${data.placas.find((p) => p.indice === r.placa)?.nome ?? 'placa'}`, r.ram > 0 && `${bytes(r.ram)} de RAM`].filter(Boolean).join(' e ')} ·{' '}
            <span className={r.atendida ? 'text-success' : 'text-warning'}>{r.atendida ? 'livre' : r.esperando || 'liberando'}</span>
          </p>
        ))}
      </CardContent>
    </Card>
  )
}

/** Os modelos online vistos pelos programas conectados: o consentimento (o mesmo que o Studio mostra) e os
 * provedores com chave. */
function ResumoOnline() {
  const { data: online } = useOnline()
  if (!online) return null
  const c = online.consentimento
  const comChave = online.provedores.filter((p) => p.chave)
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">
          <RotuloComAjuda
            titulo="Modelos online pelo gRPC"
            paraQueServe="Os programas conectados podem pedir um modelo online (provedor:modelo) como pedem um local. O motor é a fonte única do consentimento: o Studio mostra o mesmo texto (rpc Online) e registra o aceite aqui (rpc DecidirConsentimento)."
            comoConfigurar="Aceite e grave as chaves em Modelos › Online. Sem o aceite, o pedido falha com FAILED_PRECONDITION e o motivo consentimento_online."
            exemplo="O jogo pede modelo anthropic:claude-haiku-5-5 no AbrirSessao; a conversa segue igual, com o texto saindo pela API da Anthropic."
            atencao="As chaves nunca vão para os programas conectados: eles só sabem se há chave."
          >
            Modelos online pelo gRPC
          </RotuloComAjuda>
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-1 text-sm">
        <p>
          Consentimento:{' '}
          {c.aceito ? (
            <span className="text-success">
              aceito em {new Date(c.aceito_em_ms).toLocaleString('pt-BR')} ({c.aceito_por})
            </span>
          ) : (
            <span className="text-muted-foreground">não aceito (pedidos online recusados)</span>
          )}
        </p>
        <p>Provedores com chave: {comChave.length ? comChave.map((p) => p.nome).join(', ') : 'nenhum'}</p>
        <p>Padrão que vale agora: {online.padrao_efetivo}</p>
      </CardContent>
    </Card>
  )
}
