// Conversa com qualquer modelo carregado, com a mesma sessão (o KV fica vivo no motor entre um turno e
// outro: só a mensagem nova é processada). Cada resposta mostra as métricas e leva à depuração do pedido.
import { useEffect, useMemo, useRef, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { useQuery } from '@tanstack/react-query'
import { Brain, CornerDownLeft, ImagePlus, ListChecks, MessageSquare, MessageSquarePlus, Send, Square, Wrench, X } from 'lucide-react'
import { Badge, Button, Card, CardContent, CheckboxField, Field, FieldGrid, Input, SelectField, Tabs, TabsList, TabsTrigger, Textarea, cn } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import { useEstado } from '@/api/consultas'
import { useRegistro, usosDoPedido, type Pedido } from '@/api/registro'
import type { ChamadaFerramenta, Ferramenta, ModoFerramentas, NivelDetalhe, Parametros } from '@/api/tipos'
import { Ajuda, RotuloComAjuda } from '@/components/ajuda'
import { EscolherTeste } from '@/components/EscolherTeste'
import { SeletorFerramentasInternas, UsosDeFerramentas } from '@/components/FerramentasInternas'
import { custo, ms, nomeDispositivo, num } from '@/lib/formato'

interface Turno {
  pedidoId: string
  texto: string
  imagens: string[]
  /** turno que devolveu o resultado de uma ferramenta */
  resultado?: { nome: string; conteudo: string }
}

/** Ferramenta de exemplo para testar o ciclo: o modelo pede, você responde no lugar do programa. */
const FERRAMENTAS_EXEMPLO = JSON.stringify(
  [
    {
      nome: 'clima',
      descricao: 'Consulta o tempo agora numa cidade.',
      parametros: { type: 'object', properties: { cidade: { type: 'string', description: 'nome da cidade' } }, required: ['cidade'] },
    },
  ],
  null,
  2,
)

/** O texto do campo → a lista de ferramentas (erro em português se não for a lista esperada). */
function lerFerramentas(texto: string): Ferramenta[] {
  if (!texto.trim()) return []
  let v: object
  try {
    v = JSON.parse(texto) as object
  } catch {
    throw new Error('Ferramentas: o texto não é JSON válido.')
  }
  if (!Array.isArray(v)) throw new Error('Ferramentas: use uma lista, [ { "nome": …, "descricao": …, "parametros": { … } } ].')
  return (v as Ferramenta[]).map((f, i) => {
    if (typeof f?.nome !== 'string' || !f.nome.trim()) throw new Error(`Ferramentas: a ${i + 1}ª não tem "nome".`)
    return { nome: f.nome, descricao: typeof f.descricao === 'string' ? f.descricao : '', parametros: f.parametros ?? { type: 'object', properties: {} } }
  })
}

/** A chamada que o modelo pediu, com o campo para devolver o resultado (o papel do programa). */
function ResponderChamada({ c, onResponder, ocupado }: { c: ChamadaFerramenta; onResponder: (conteudo: string) => void; ocupado: boolean }) {
  const [conteudo, setConteudo] = useState('')
  return (
    <div className="space-y-2 rounded-md border border-border bg-muted/40 p-3">
      <p className="flex items-center gap-1.5 text-sm font-medium">
        <Wrench className="h-4 w-4" /> o modelo chamou <code className="font-mono">{c.nome}</code>
      </p>
      <pre className="whitespace-pre-wrap rounded bg-background px-2 py-1 font-mono text-xs">{c.argumentos_json}</pre>
      <div className="flex gap-2">
        <Input
          value={conteudo}
          onChange={(e) => setConteudo(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && conteudo.trim() && !ocupado) onResponder(conteudo)
          }}
          placeholder='o que a ferramenta devolveu, ex.: {"temperatura_c": 13, "condicao": "garoa"}'
          className="font-mono text-xs"
          aria-label={`Resultado de ${c.nome}`}
        />
        <Button size="sm" onClick={() => onResponder(conteudo)} disabled={!conteudo.trim() || ocupado}>
          <CornerDownLeft className="h-4 w-4" /> Devolver
        </Button>
      </div>
    </div>
  )
}

/** O modo que o motor informou (motor sem ferramentas internas: undefined). */
function modoDe(m: string | undefined): ModoFerramentas | undefined {
  return m === 'desativado' || m === 'sob_demanda' || m === 'padrao' ? m : undefined
}

const PADRAO: Required<Pick<Parametros, 'max_tokens' | 'temperatura' | 'top_k' | 'top_p' | 'semente' | 'candidatos'>> & { pensar: boolean } = {
  max_tokens: 256,
  temperatura: 0,
  top_k: 0,
  top_p: 0,
  semente: 0,
  candidatos: 5,
  pensar: false,
}

function Resposta({ p, responder }: { p: Pedido | undefined; responder?: (c: ChamadaFerramenta, conteudo: string) => void }) {
  if (!p) return <p className="text-sm text-muted-foreground">enviando…</p>
  const resposta = p.fim ? p.fim.texto : p.resposta
  const pensamento = p.fim ? p.fim.pensamento : p.pensamento
  const m = p.fim?.metricas
  const usos = usosDoPedido(p)
  return (
    <div className="space-y-2">
      {pensamento && (
        <details className="rounded-md border border-border bg-muted/40 px-3 py-2 text-sm text-muted-foreground" open={!p.fim}>
          <summary className="flex cursor-pointer items-center gap-1.5 font-medium">
            <Brain className="h-4 w-4" /> Raciocínio
          </summary>
          <p className="mt-2 whitespace-pre-wrap">{pensamento}</p>
        </details>
      )}
      {resposta ? (
        <p className="whitespace-pre-wrap leading-relaxed">{resposta}</p>
      ) : (
        !p.erro &&
        !p.fim && (
          <p className="text-sm text-muted-foreground">
            {usos.length ? 'continuando com o resultado da ferramenta…' : p.etapas.length ? 'processando o prompt…' : 'na fila…'}
          </p>
        )
      )}
      <UsosDeFerramentas usos={usos} />
      {p.fim?.chamadas?.map((c) =>
        responder ? (
          <ResponderChamada key={c.chamada_id} c={c} onResponder={(conteudo) => responder(c, conteudo)} ocupado={false} />
        ) : (
          <pre key={c.chamada_id} className="rounded-md bg-muted px-3 py-2 text-xs">
            ferramenta {c.nome}({c.argumentos_json})
          </pre>
        ),
      )}
      {p.erro && <p className="text-sm text-destructive">{p.erro}</p>}
      {m && (
        <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
          <span>1º token em {ms(m.ttft_ms)}</span>
          <span>resposta completa em {ms(m.total_ms)}</span>
          <span>{num(m.decode_tok_s, 1)} tok/s</span>
          <span>
            {m.tokens_reusados} de {m.tokens_prompt} tokens do prompt reaproveitados
          </span>
          <span>{m.provedor ? `online · ${m.provedor} · ${custo(m.custo_usd)}` : m.dispositivo}</span>
          {p.fim && p.fim.motivo !== 'fim' && <Badge variant="outline">{p.fim.motivo}</Badge>}
          <Link to={`/depuracao?pedido=${encodeURIComponent(p.id)}`} className="text-primary underline-offset-4 hover:underline">
            depuração
          </Link>
        </p>
      )}
    </div>
  )
}

export default function ConversaPage() {
  const { data: estado } = useEstado()
  const reg = useRegistro()
  const disponiveis = useMemo(() => (estado?.modelos ?? []).filter((m) => m.situacao !== 'ausente'), [estado])
  const [modelo, setModelo] = useState('')
  const [system, setSystem] = useState('')
  const [par, setPar] = useState(PADRAO)
  const [precisao, setPrecisao] = useState('')
  const [camadasDecode, setCamadasDecode] = useState(false)
  const [esquema, setEsquema] = useState('')
  const [ferramentas, setFerramentas] = useState('')
  const [detalhe, setDetalhe] = useState<NivelDetalhe>('depuracao')
  const [sessao, setSessao] = useState<{ id: string; modelo: string; system: string; pensar: boolean; ferramentas: string } | null>(null)
  const [turnos, setTurnos] = useState<Turno[]>([])
  const [texto, setTexto] = useState('')
  const [imagens, setImagens] = useState<string[]>([])
  const [erro, setErro] = useState('')
  const [enviando, setEnviando] = useState(false)
  const fim = useRef<HTMLDivElement>(null)
  const arquivo = useRef<HTMLInputElement>(null)
  // Ferramentas internas: o modo e as ligadas vêm do motor; a escolha da pessoa vale enquanto o modo não muda.
  const { data: internas } = useQuery({ queryKey: ['ferramentas-internas'], queryFn: api.ferramentasInternas })
  const [escolhaInternas, setEscolhaInternas] = useState<{ modo: ModoFerramentas; nomes: string[] } | null>(null)
  // Modo da tela: a conversa (nível 3) ou o teste do Escolher (nível 2). Fica na URL (?modo=escolher) para o menu
  // Aprendizado poder mandar direto para ele. Depois de aberto, o Escolher fica montado (só escondido) para não
  // perder o que foi preenchido ao voltar para a conversa — e a conversa também.
  const [busca, setBusca] = useSearchParams()
  const modoTela: 'conversa' | 'escolher' = busca.get('modo') === 'escolher' ? 'escolher' : 'conversa'
  const [abriuEscolher, setAbriuEscolher] = useState(modoTela === 'escolher')
  const trocarModoTela = (v: string) => {
    if (v === 'escolher') {
      setAbriuEscolher(true)
      setBusca({ modo: 'escolher' }, { replace: true })
    } else setBusca({}, { replace: true })
  }

  const escolhido = modelo || disponiveis.find((m) => m.padrao)?.nome || disponiveis[0]?.nome || ''
  const info = disponiveis.find((m) => m.nome === escolhido)
  const ultimo = turnos.length ? reg.pedidos.get(turnos[turnos.length - 1].pedidoId) : undefined
  const gerando = Boolean(ultimo && !ultimo.fim && !ultimo.erro)
  const modoInternas = modoDe(internas?.modo)
  const usaInternas = modoInternas === 'sob_demanda' || modoInternas === 'padrao'
  const ligadas = useMemo(() => (internas?.ferramentas ?? []).filter((f) => f.ligada), [internas])
  // sob demanda começa sem nenhuma; padrão, com todas as ligadas
  const marcadas =
    escolhaInternas && escolhaInternas.modo === modoInternas
      ? escolhaInternas.nomes.filter((n) => ligadas.some((f) => f.nome === n))
      : modoInternas === 'padrao'
        ? ligadas.map((f) => f.nome)
        : []
  /** o que vai no pedido: a lista explícita fora do modo desativado; sem o campo, o motor segue a config */
  const internasDoPedido = usaInternas ? marcadas : undefined
  const mudou =
    sessao !== null && (sessao.modelo !== escolhido || sessao.system !== system || sessao.pensar !== par.pensar || sessao.ferramentas !== ferramentas)

  useEffect(() => {
    fim.current?.scrollIntoView({ block: 'end' })
  }, [reg.versao, turnos.length])

  const parametros = (): Parametros => ({ ...par, esquema_json: esquema.trim(), detalhe })

  async function enviar() {
    if (!texto.trim() && !imagens.length) return
    setErro('')
    setEnviando(true)
    try {
      let s = sessao
      if (!s || mudou) {
        const lista = lerFerramentas(ferramentas)
        if (s) void api.fecharSessao(s.id).catch(() => undefined)
        const { sessao_id } = await api.abrirSessao(escolhido, system, parametros(), lista)
        s = { id: sessao_id, modelo: escolhido, system, pensar: par.pensar, ferramentas }
        setSessao(s)
        setTurnos([])
      }
      const { pedido_id } = await api.enviar({
        sessao_id: s.id,
        texto,
        imagens,
        parametros: parametros(),
        comparar_precisao: precisao,
        camadas_no_decode: camadasDecode,
        ferramentas_internas: internasDoPedido,
      })
      setTurnos((t) => [...(mudou || !sessao ? [] : t), { pedidoId: pedido_id, texto, imagens }])
      setTexto('')
      setImagens([])
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setEnviando(false)
    }
  }

  /** Devolve ao modelo o resultado da ferramenta que ele chamou; ele continua a resposta com isso. */
  async function responder(c: ChamadaFerramenta, conteudo: string) {
    if (!sessao) return
    setErro('')
    setEnviando(true)
    try {
      const { pedido_id } = await api.enviar({
        sessao_id: sessao.id,
        texto: '',
        imagens: [],
        resultados: [{ chamada_id: c.chamada_id, nome: c.nome, conteudo }],
        parametros: parametros(),
        comparar_precisao: precisao,
        camadas_no_decode: camadasDecode,
        ferramentas_internas: internasDoPedido,
      })
      setTurnos((t) => [...t, { pedidoId: pedido_id, texto: '', imagens: [], resultado: { nome: c.nome, conteudo } }])
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setEnviando(false)
    }
  }

  function nova() {
    if (sessao) void api.fecharSessao(sessao.id).catch(() => undefined)
    setSessao(null)
    setTurnos([])
    setErro('')
  }

  function anexar(lista: FileList | null) {
    for (const f of Array.from(lista ?? [])) {
      const r = new FileReader()
      r.onload = () => setImagens((v) => [...v, String(r.result)])
      r.readAsDataURL(f)
    }
  }

  const num0 = (v: string) => (v.trim() === '' ? 0 : Number(v))

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <div className="flex items-center gap-2">
        <Tabs value={modoTela} onValueChange={trocarModoTela}>
          <TabsList>
            <TabsTrigger value="conversa">
              <MessageSquare className="h-4 w-4" /> Conversa
            </TabsTrigger>
            <TabsTrigger value="escolher">
              <ListChecks className="h-4 w-4" /> Escolher
            </TabsTrigger>
          </TabsList>
        </Tabs>
        <Ajuda
          titulo="Conversa ou Escolher"
          paraQueServe="Conversa: o modelo escreve uma resposta (o nível 3 do motor, com raciocínio e ferramentas). Escolher: o modelo só escolhe uma ação de uma lista, sem escrever texto, numa leitura rápida — e aprende com o retorno que você (ou o jogo) dá depois (o nível 2)."
          comoConfigurar="Troque aqui. Cada modo guarda o que foi preenchido enquanto você estiver nesta tela. O que o Escolher aprende aparece no menu Aprendizado."
          exemplo="No Escolher, o guarda do castelo escolhe entre atacar, fugir, chamar a guarda ou negociar; você diz se deu certo e, nas próximas vezes, a escolha muda."
        />
      </div>
      {(abriuEscolher || modoTela === 'escolher') && (
        <div className={cn(modoTela !== 'escolher' && 'hidden')}>
          <EscolherTeste />
        </div>
      )}
      <div className={cn('flex min-h-0 flex-1 gap-4', modoTela !== 'conversa' && 'hidden')}>
        <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-3">
          <div className="flex flex-wrap items-end gap-3">
            <div className="w-72">
              <Field label="Modelo (só nesta conversa)">
                <SelectField
                  value={escolhido}
                  onChange={setModelo}
                  options={disponiveis.map((m) => ({
                    value: m.nome,
                    label: m.padrao ? `${m.nome} (padrão)` : m.nome,
                    hint: m.online
                      ? `online (${m.provedor}) · os dados saem do computador`
                      : `${nomeDispositivo(m.dispositivo, estado?.placas)} · ${m.precisao.toUpperCase()}${m.situacao === 'no_disco' ? ' · carrega no 1º pedido' : ''}`,
                  }))}
                  aria-label="Modelo"
                />
              </Field>
            </div>
            <Button variant="outline" onClick={nova} disabled={!sessao && !turnos.length}>
              <MessageSquarePlus className="h-4 w-4" /> Nova conversa
            </Button>
            {sessao && <span className="text-xs text-muted-foreground">sessão {sessao.id}</span>}
            {disponiveis.find((m) => m.nome === escolhido)?.online && (
              <span className="text-xs text-warning">online: a conversa (texto, imagens, ferramentas) vai para o provedor</span>
            )}
            {mudou && <span className="text-xs text-warning">mudou modelo, system ou raciocínio: o próximo envio começa uma conversa nova</span>}
          </div>

          <Card className="flex min-h-0 flex-1 flex-col">
            <CardContent className="min-h-0 flex-1 space-y-5 overflow-y-auto p-5">
              {!turnos.length && (
                <p className="text-sm text-muted-foreground">
                  {disponiveis.length
                    ? 'Escreva uma mensagem. A conversa fica numa sessão do motor: a cada turno, só a mensagem nova passa pelo modelo.'
                    : 'Nenhum modelo baixado. Vá em Modelos e baixe o Gemma 4 E2B.'}
                </p>
              )}
              {turnos.map((t, i) => (
                <div key={t.pedidoId} className="space-y-3">
                  <div className="ml-auto w-fit max-w-[85%] rounded-lg bg-primary/10 px-4 py-2">
                    {t.imagens.map((src) => (
                      <img key={src.slice(-32)} src={src} alt="anexo" className="mb-2 max-h-48 rounded" />
                    ))}
                    {t.resultado ? (
                      <p className="text-sm">
                        <span className="text-muted-foreground">resultado de </span>
                        <code className="font-mono">{t.resultado.nome}</code>: <code className="font-mono text-xs">{t.resultado.conteudo}</code>
                      </p>
                    ) : (
                      <p className="whitespace-pre-wrap">{t.texto}</p>
                    )}
                  </div>
                  <Resposta p={reg.pedidos.get(t.pedidoId)} responder={i === turnos.length - 1 && !enviando ? (c, conteudo) => void responder(c, conteudo) : undefined} />
                </div>
              ))}
              <div ref={fim} />
            </CardContent>
            <div className="space-y-2 border-t border-border p-3">
              {usaInternas && (
                <SeletorFerramentasInternas
                  modo={modoInternas}
                  ligadas={ligadas}
                  marcadas={marcadas}
                  onChange={(nomes) => setEscolhaInternas({ modo: modoInternas, nomes })}
                  modeloChama={info?.capacidades ? info.capacidades.ferramentas : undefined}
                />
              )}
              {imagens.length > 0 && (
                <div className="flex gap-2">
                  {imagens.map((src, i) => (
                    <div key={src.slice(-32)} className="relative">
                      <img src={src} alt={`anexo ${i + 1}`} className="h-16 rounded" />
                      <button
                        type="button"
                        aria-label="Tirar a imagem"
                        className="absolute -right-2 -top-2 rounded-full bg-background p-0.5 shadow"
                        onClick={() => setImagens((v) => v.filter((_, j) => j !== i))}
                      >
                        <X className="h-3 w-3" />
                      </button>
                    </div>
                  ))}
                </div>
              )}
              <div className="flex items-end gap-2">
                <Textarea
                  value={texto}
                  onChange={(e) => setTexto(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && !e.shiftKey) {
                      e.preventDefault()
                      if (!gerando && !enviando) void enviar()
                    }
                  }}
                  placeholder="Mensagem (Enter envia, Shift+Enter quebra a linha)"
                  className="min-h-[44px] flex-1 resize-none"
                  rows={2}
                  aria-label="Mensagem"
                />
                {info?.capacidades?.imagem && (
                  <>
                    <input ref={arquivo} type="file" accept="image/*" multiple hidden onChange={(e) => anexar(e.target.files)} />
                    <Button variant="outline" size="icon" title="Anexar imagem" aria-label="Anexar imagem" onClick={() => arquivo.current?.click()}>
                      <ImagePlus className="h-4 w-4" />
                    </Button>
                  </>
                )}
                {gerando && ultimo ? (
                  <Button variant="outline" onClick={() => void api.cancelar(ultimo.id)}>
                    <Square className="h-4 w-4" /> Parar
                  </Button>
                ) : (
                  <Button onClick={() => void enviar()} disabled={enviando || !escolhido || (!texto.trim() && !imagens.length)}>
                    <Send className="h-4 w-4" /> Enviar
                  </Button>
                )}
              </div>
              {erro && <p className="text-sm text-destructive">{erro}</p>}
            </div>
          </Card>
        </div>

        <Card className={cn('w-80 shrink-0 overflow-y-auto')}>
          <CardContent className="space-y-4 p-4">
            <Field label={<RotuloComAjuda titulo="System prompt" paraQueServe="A instrução que define quem o modelo é e como responde, antes da conversa." comoConfigurar="Escreva em linguagem natural. Vale para a conversa inteira; mudar começa uma conversa nova." exemplo="“Você é o guarda do castelo. Responda em uma frase, desconfiado.”">System</RotuloComAjuda>}>
              <Textarea value={system} onChange={(e) => setSystem(e.target.value)} rows={4} placeholder="(sem instrução de sistema)" />
            </Field>
            <FieldGrid columns={2}>
              <Field label={<RotuloComAjuda titulo="Máximo de tokens" paraQueServe="Teto de tokens gerados na resposta (o prompt não conta)." comoConfigurar="256 serve para respostas curtas; aumente se a resposta sair cortada (motivo “limite”)." exemplo="Com 16, “Explique a fotossíntese” para no meio da primeira frase.">max tokens</RotuloComAjuda>}>
                <Input type="number" min={1} value={par.max_tokens} onChange={(e) => setPar({ ...par, max_tokens: num0(e.target.value) || 1 })} />
              </Field>
              <Field label={<RotuloComAjuda titulo="Temperatura" paraQueServe="Quanto o modelo sorteia. 0 = sempre o token mais provável (resposta reproduzível)." comoConfigurar="0 para comparar e testar; 0,6–0,8 para respostas variadas." exemplo="Com 0, a mesma pergunta dá sempre a mesma resposta; com 0,8, cada envio sai diferente." atencao="Acima de 1 a resposta fica mais criativa e mais sujeita a erro.">temperatura</RotuloComAjuda>}>
                <Input type="number" step="0.1" min={0} value={par.temperatura} onChange={(e) => setPar({ ...par, temperatura: num0(e.target.value) })} />
              </Field>
              <Field label={<RotuloComAjuda titulo="Top-k" paraQueServe="Com temperatura > 0, sorteia só entre os k tokens mais prováveis." comoConfigurar="0 = sem corte; 40 é um valor comum." exemplo="Com 40, um token absurdo da cauda nunca é sorteado.">top-k</RotuloComAjuda>}>
                <Input type="number" min={0} value={par.top_k} onChange={(e) => setPar({ ...par, top_k: num0(e.target.value) })} />
              </Field>
              <Field label={<RotuloComAjuda titulo="Top-p" paraQueServe="Com temperatura > 0, sorteia entre o menor grupo de tokens que soma essa probabilidade." comoConfigurar="0 ou 1 = sem corte; 0,9 é um ponto de partida." exemplo="Com 0,9 e o modelo seguro, sobram 1 ou 2 candidatos; em dúvida, muitos.">top-p</RotuloComAjuda>}>
                <Input type="number" step="0.05" min={0} max={1} value={par.top_p} onChange={(e) => setPar({ ...par, top_p: num0(e.target.value) })} />
              </Field>
              <Field label={<RotuloComAjuda titulo="Semente" paraQueServe="Ponto de partida do sorteio: mesma semente + mesmos parâmetros = mesma resposta." comoConfigurar="Troque o número (1, 2, 3…) para variar; 0 usa uma semente fixa." exemplo="Para reproduzir uma resposta sorteada que deu errado.">semente</RotuloComAjuda>}>
                <Input type="number" min={0} value={par.semente} onChange={(e) => setPar({ ...par, semente: num0(e.target.value) })} />
              </Field>
              <Field label={<RotuloComAjuda titulo="Candidatos" paraQueServe="Só depuração: quantas alternativas a aba Tokens mostra em cada passo." comoConfigurar="5 é o padrão; 10–20 para investigar um trecho em que o modelo errou." exemplo="Ver que “Brasília” estava com 98% e “São Paulo” com 1%.">candidatos</RotuloComAjuda>}>
                <Input type="number" min={1} value={par.candidatos} onChange={(e) => setPar({ ...par, candidatos: num0(e.target.value) || 1 })} />
              </Field>
            </FieldGrid>
            <CheckboxField
              label={<RotuloComAjuda titulo="Raciocínio" paraQueServe="Liga o raciocínio do modelo antes da resposta (os modelos que têm: Gemma 4, Qwen, LFM3)." comoConfigurar="Ligue para perguntas difíceis; desligado responde mais rápido." exemplo="Num problema de lógica, o modelo escreve o passo a passo (recolhível) antes da resposta." atencao="Mudar começa uma conversa nova: o template do modelo muda no começo do prompt.">raciocínio (pensar antes de responder)</RotuloComAjuda>}
              checked={par.pensar}
              onChange={(v) => setPar({ ...par, pensar: v })}
            />
            <Field label={<RotuloComAjuda titulo="Registro do pedido" paraQueServe="Quanto o motor registra deste pedido para a Depuração. “Depuração” calcula, a cada token, a distribuição inteira (candidatos, entropia) — mais lento." comoConfigurar="Depuração para investigar; “nenhum” para ver a velocidade real (a mesma que os outros programas têm pelo gRPC)." exemplo="Gemma na RTX 3080 Ti: ~75 tok/s com depuração; ~148 tok/s sem.">registro</RotuloComAjuda>}>
              <SelectField
                value={detalhe}
                onChange={(v) => setDetalhe(v as NivelDetalhe)}
                options={[
                  { value: 'depuracao', label: 'depuração (tudo)' },
                  { value: 'basico', label: 'básico' },
                  { value: 'nenhum', label: 'nenhum (velocidade real)' },
                ]}
                aria-label="Registro do pedido"
              />
            </Field>
            <Field label={<RotuloComAjuda titulo="Comparar precisão" paraQueServe="Só depuração: refaz a leitura do prompt num segundo formato e compara camada a camada (aba Precisão)." comoConfigurar="bf16/fp16/int8 simulam formatos; “gpu” compara a placa com a CPU (modelo numa GPU)." exemplo="Antes de converter um modelo: o top-1 continua igual? o KL fica baixo?" atencao="Custa um prefill a mais na CPU — o 1º token demora.">comparar precisão</RotuloComAjuda>}>
              <SelectField
                value={precisao}
                onChange={setPrecisao}
                emptyOption="não comparar"
                options={['bf16', 'fp16', 'int8', 'gpu'].map((v) => ({ value: v, label: v }))}
                aria-label="Comparar precisão"
              />
            </Field>
            <CheckboxField
              label={<RotuloComAjuda titulo="Camadas no decode" paraQueServe="Só depuração: tempo e saída de cada camada também a cada token gerado." comoConfigurar="Ligue só para investigar onde vai o tempo do decode." exemplo="A aba Camadas ganha a coluna “decode (média)”." atencao="Na GPU, desliga o grafo CUDA: o decode fica bem mais lento.">camadas no decode</RotuloComAjuda>}
              checked={camadasDecode}
              onChange={setCamadasDecode}
            />
            <Field
              label={
                <RotuloComAjuda
                  titulo="Ferramentas"
                  paraQueServe="Funções que o modelo pode pedir para o programa executar (consultar o tempo, abrir uma porta no jogo…). Aqui você faz o papel do programa: o modelo pede, você escreve o resultado e ele continua a resposta com isso."
                  comoConfigurar='Uma lista JSON: [{"nome": "clima", "descricao": "…", "parametros": {JSON Schema dos argumentos}}]. Vazio = sem ferramentas. Mudar começa uma conversa nova.'
                  exemplo="Com a ferramenta “clima”, pergunte “Como está o tempo em Curitiba?”: o modelo chama clima {cidade: Curitiba}; você devolve {“temperatura_c”: 13} e ele responde “Está 13 °C em Curitiba”."
                >
                  ferramentas
                </RotuloComAjuda>
              }
            >
              <Textarea value={ferramentas} onChange={(e) => setFerramentas(e.target.value)} rows={4} placeholder="(sem ferramentas)" className="font-mono text-xs" />
            </Field>
            {!ferramentas.trim() && (
              <Button variant="link" size="sm" className="h-auto px-0" onClick={() => setFerramentas(FERRAMENTAS_EXEMPLO)}>
                usar a ferramenta de exemplo (clima)
              </Button>
            )}
            <Field label={<RotuloComAjuda titulo="Esquema JSON" paraQueServe="A resposta SÓ pode ser JSON válido nesse esquema — para o programa transformar a resposta em ação sem falhar no parse." comoConfigurar="Cole um JSON Schema. Vazio = texto livre." exemplo='{"type":"object","properties":{"acao":{"enum":["atacar","fugir"]}},"required":["acao"]}'>esquema JSON</RotuloComAjuda>}>
              <Textarea value={esquema} onChange={(e) => setEsquema(e.target.value)} rows={3} placeholder="(texto livre)" className="font-mono text-xs" />
            </Field>
          </CardContent>
        </Card>
      </div>
    </div>
  )
}
