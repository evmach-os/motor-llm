// Modo "Escolher" da Conversa: testa o nível 2 na mão. O modelo escolhe uma ação de uma lista sem escrever
// texto; a tela mostra o palpite do modelo × a chance final (com o aprendido) e deixa dar o retorno — deu
// certo, deu errado, um valor livre ou "não executada" — como o jogo faria. O que entra aparece no menu
// Aprendizado.
import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { Ban, ListChecks, Loader2, Plus, RotateCcw, Send, ThumbsDown, ThumbsUp, X } from 'lucide-react'
import { Badge, Button, Card, CardContent, CardHeader, CardTitle, Field, FieldGrid, Input, SelectField, Textarea } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import { useEstado } from '@/api/consultas'
import type { Escolha, ModoExploracao } from '@/api/tipos'
import { Ajuda, RotuloComAjuda } from '@/components/ajuda'
import { AJUDA_EXPERIENCIAS, AJUDA_EXPLORACAO } from '@/components/aprendizado/ajudas'
import { BarrasOpcoes } from '@/components/aprendizado/BarrasOpcoes'
import { MODOS_EXPLORACAO, comSinal, linkTarefa } from '@/components/aprendizado/formato'
import { ms, nomeDispositivo } from '@/lib/formato'

interface OpcaoEditavel {
  id: number
  nome: string
  descricao: string
}

let proximoId = 0
const nova = (nome = '', descricao = ''): OpcaoEditavel => ({ id: ++proximoId, nome, descricao })

const TAREFA_PADRAO = 'teste/conversa'
const EXEMPLO = {
  papel: 'Você é Bruno, guarda do portão leste do castelo. Leal ao rei, desconfiado de estranhos, mas não é cruel.',
  situacao:
    'Noite. Um estranho encapuzado se aproxima do portão e pede para entrar. Carrega uma espada embainhada e diz trazer uma mensagem urgente para o rei. Dois guardas estão na torre, a 50 metros.',
  opcoes: [
    ['atacar', 'atacar o estranho com a lança'],
    ['fugir', 'correr para dentro e trancar o portão'],
    ['chamar_guarda', 'chamar os guardas da torre para ajudar'],
    ['negociar', 'conversar e pedir para ver a mensagem antes de abrir'],
  ] as const,
}
const opcoesDoExemplo = () => EXEMPLO.opcoes.map(([n, d]) => nova(n, d))

/** O que impede de pedir: por opção (nome vazio, com aspas, repetido) e geral. */
function conferir(tarefa: string, situacao: string, opcoes: OpcaoEditavel[]): { porOpcao: Map<number, string>; geral: string[] } {
  const porOpcao = new Map<number, string>()
  const vistos = new Map<string, number>()
  for (const o of opcoes) {
    const nome = o.nome.trim()
    if (!nome) porOpcao.set(o.id, 'falta o nome')
    else if (/["'\\]/.test(nome)) porOpcao.set(o.id, 'sem aspas nem barra invertida')
    else if (/[\r\n]/.test(nome)) porOpcao.set(o.id, 'uma linha só')
    else if (vistos.has(nome)) porOpcao.set(o.id, 'nome repetido')
    vistos.set(nome, o.id)
  }
  const geral: string[] = []
  if (!tarefa.trim()) geral.push('Dê um nome à tarefa.')
  if (!situacao.trim()) geral.push('Escreva a situação.')
  if (opcoes.length < 2) geral.push('São precisas pelo menos 2 opções.')
  if (porOpcao.size) geral.push('Corrija os nomes das opções marcados.')
  return { porOpcao, geral }
}

/** "2", "-0,5", "−1" → número (undefined se não for). */
function lerNumero(t: string): number | undefined {
  const v = Number(t.trim().replace('−', '-').replace(',', '.'))
  return t.trim() !== '' && Number.isFinite(v) ? v : undefined
}

/** O retorno de uma decisão, como o jogo daria: o resultado final (o total) ou "não executada". */
function Retorno({ decisaoId, modelo, tarefa }: { decisaoId: string; modelo: string; tarefa: string }) {
  const [valor, setValor] = useState('')
  const [nota, setNota] = useState('')
  const [ocupado, setOcupado] = useState(false)
  const [erro, setErro] = useState('')
  const [enviado, setEnviado] = useState<{ executada: boolean; recompensa: number } | null>(null)

  async function enviar(recompensa: number, executada: boolean, detalhe: string) {
    setErro('')
    setOcupado(true)
    try {
      await api.resultadoDecisao({
        decisao_id: decisaoId,
        recompensa: executada ? recompensa : 0,
        final: true,
        executada,
        partes: executada ? [{ impacto: 'avaliacao_manual', valor: recompensa, detalhe }] : [],
        nota: nota.trim(),
      })
      setEnviado({ executada, recompensa })
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setOcupado(false)
    }
  }

  const livre = lerNumero(valor)

  if (enviado)
    return (
      <div className="space-y-1 rounded-md border border-success/30 bg-success-muted px-3 py-2 text-sm text-success">
        <p>
          {enviado.executada
            ? `Entrou: recompensa ${comSinal(enviado.recompensa)} como resultado final. A decisão virou experiência e já pesa nas próximas escolhas parecidas desta tarefa.`
            : 'Entrou como não executada: a decisão fechou sem aprender.'}
        </p>
        <p className="text-foreground">
          Peça a mesma escolha de novo para ver a chance final mudar, ou{' '}
          <Link to={linkTarefa(modelo, tarefa)} className="font-medium text-primary underline-offset-4 hover:underline">
            veja “{tarefa}” no menu Aprendizado
          </Link>
          .
        </p>
      </div>
    )

  return (
    <div className="space-y-3 rounded-md border border-border p-3">
      <p className="text-sm font-medium">
        <RotuloComAjuda
          titulo="Dizer como foi"
          paraQueServe="Aqui você faz o papel do jogo: diz se a escolha deu certo. É o resultado final da decisão — ela vira uma experiência da tarefa e passa a pesar nas próximas escolhas em situações parecidas."
          comoConfigurar="Deu certo = +1; deu errado = −1; ou um valor livre (ex.: 3 ou −0,5) e “enviar como final”. “Ignorar” diz que a ação não foi executada: fecha a decisão sem aprender. Cada decisão aceita um resultado final; a nota é opcional e aparece no menu Aprendizado."
          exemplo="O guarda escolheu atacar o mensageiro: mande −1 algumas vezes, pedindo a mesma escolha a cada vez, e veja a barra final de atacar diminuir — o palpite do modelo continua o mesmo."
          atencao="Sem resultado final em 10 minutos, a decisão expira e não aprende."
        >
          Dizer como foi
        </RotuloComAjuda>
      </p>
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="outline" disabled={ocupado} onClick={() => void enviar(1, true, 'deu certo')}>
          <ThumbsUp className="h-4 w-4" /> deu certo (+1)
        </Button>
        <Button size="sm" variant="outline" disabled={ocupado} onClick={() => void enviar(-1, true, 'deu errado')}>
          <ThumbsDown className="h-4 w-4" /> deu errado (−1)
        </Button>
        <Button size="sm" variant="ghost" disabled={ocupado} onClick={() => void enviar(0, false, '')}>
          <Ban className="h-4 w-4" /> ignorar (não executada)
        </Button>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Input
          value={valor}
          onChange={(e) => setValor(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && livre !== undefined && !ocupado) void enviar(livre, true, 'valor livre')
          }}
          inputMode="decimal"
          placeholder="ex.: 3 ou −0,5"
          aria-label="Recompensa livre"
          aria-invalid={valor.trim() !== '' && livre === undefined}
          className="w-36"
        />
        <Button size="sm" disabled={ocupado || livre === undefined} onClick={() => livre !== undefined && void enviar(livre, true, 'valor livre')}>
          {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <Send className="h-4 w-4" />} enviar como final
        </Button>
        {valor.trim() !== '' && livre === undefined && <span className="text-xs text-destructive">escreva um número, ex.: 2 ou −0,5</span>}
      </div>
      <Input value={nota} onChange={(e) => setNota(e.target.value)} placeholder="nota (opcional), ex.: era um mensageiro de verdade" aria-label="Nota do resultado" />
      {erro && <p className="text-sm text-destructive">{erro}</p>}
    </div>
  )
}

function Resultado({ e, tarefa }: { e: Escolha; tarefa: string }) {
  if (e.atrasada)
    return (
      <div className="rounded-md border border-warning/30 bg-warning-muted px-3 py-2 text-sm text-warning">
        O pedido venceu o prazo esperando na fila e não foi calculado (sem decisão para dar retorno). Tente de novo.
      </div>
    )
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-sm text-muted-foreground">escolhida</span>
        <code className="font-mono text-lg font-semibold">{e.escolhida}</code>
        {e.explorou && <Badge variant="info">explorou</Badge>}
        <Ajuda {...AJUDA_EXPLORACAO} />
      </div>
      <BarrasOpcoes final={e.probabilidades} llm={e.probabilidades_llm} escolhida={e.escolhida} explorou={e.explorou} />
      <div className="grid grid-cols-3 gap-2">
        <div className="rounded-md border border-border px-3 py-2">
          <p className="text-lg font-semibold tabular-nums">{e.experiencias}</p>
          <p className="text-xs text-muted-foreground">
            <RotuloComAjuda {...AJUDA_EXPERIENCIAS}>experiências parecidas</RotuloComAjuda>
          </p>
        </div>
        <div className="rounded-md border border-border px-3 py-2">
          <p className="text-lg font-semibold tabular-nums">{ms(e.ms_fila)}</p>
          <p className="text-xs text-muted-foreground">
            <RotuloComAjuda
              titulo="Fila"
              paraQueServe="Quanto o pedido esperou antes de ser atendido. O Escolher fura a fila: uma resposta longa em andamento pausa entre um token e outro, atende e continua."
              comoConfigurar="Não se configura."
              exemplo="Com o modelo livre, perto de 0 ms; durante uma resposta longa, no máximo o tempo de ~1 token."
            >
              na fila
            </RotuloComAjuda>
          </p>
        </div>
        <div className="rounded-md border border-border px-3 py-2">
          <p className="text-lg font-semibold tabular-nums">{ms(e.ms_calculo)}</p>
          <p className="text-xs text-muted-foreground">
            <RotuloComAjuda
              titulo="Cálculo"
              paraQueServe="O tempo de ler a situação e calcular a chance de cada opção (numa leitura só, sem gerar texto) mais a correção aprendida."
              comoConfigurar="Não se configura. Com a mesma lista de ações, só a frase da situação é lida de novo — as escolhas seguidas ficam mais rápidas."
              exemplo="Na placa, algo como 50–150 ms; a 1ª escolha num modelo descarregado inclui carregá-lo (alguns segundos)."
            >
              cálculo
            </RotuloComAjuda>
          </p>
        </div>
      </div>
      <p className="text-xs text-muted-foreground">
        modelo {e.modelo} · tarefa <code className="font-mono">{tarefa}</code> · decisão <code className="font-mono">{e.decisao_id}</code>
      </p>
      <Retorno key={e.decisao_id} decisaoId={e.decisao_id} modelo={e.modelo} tarefa={tarefa} />
    </div>
  )
}

export function EscolherTeste() {
  const { data: estado } = useEstado()
  const disponiveis = useMemo(() => (estado?.modelos ?? []).filter((m) => m.situacao !== 'ausente'), [estado])
  const padrao = disponiveis.find((m) => m.padrao)
  const [modelo, setModelo] = useState('')
  const [tarefa, setTarefa] = useState(TAREFA_PADRAO)
  const [papel, setPapel] = useState<string>(EXEMPLO.papel)
  const [situacao, setSituacao] = useState<string>(EXEMPLO.situacao)
  const [opcoes, setOpcoes] = useState<OpcaoEditavel[]>(opcoesDoExemplo)
  const [exploracao, setExploracao] = useState<ModoExploracao>('auto')
  const [ocupado, setOcupado] = useState(false)
  const [erro, setErro] = useState('')
  const [escolha, setEscolha] = useState<{ e: Escolha; tarefa: string } | null>(null)

  const { porOpcao, geral } = conferir(tarefa, situacao, opcoes)
  const podePedir = geral.length === 0 && !ocupado

  const mudar = (id: number, campo: 'nome' | 'descricao', v: string) => setOpcoes((lista) => lista.map((o) => (o.id === id ? { ...o, [campo]: v } : o)))

  async function escolher() {
    if (!podePedir) return
    setErro('')
    setOcupado(true)
    const t = tarefa.trim()
    try {
      const e = await api.escolher({
        modelo,
        tarefa: t,
        papel: papel.trim(),
        situacao: situacao.trim(),
        opcoes: opcoes.map((o) => ({ nome: o.nome.trim(), descricao: o.descricao.trim() })),
        exploracao,
      })
      setEscolha({ e, tarefa: t })
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setOcupado(false)
    }
  }

  function restaurarExemplo() {
    setPapel(EXEMPLO.papel)
    setSituacao(EXEMPLO.situacao)
    setOpcoes(opcoesDoExemplo())
  }

  return (
    <div className="grid items-start gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
      <Card className="min-w-0">
        <CardHeader className="flex flex-row items-center justify-between gap-2 space-y-0 pb-2">
          <CardTitle className="text-base">Pedido</CardTitle>
          <Button variant="link" size="sm" className="h-auto px-0" onClick={restaurarExemplo}>
            <RotateCcw className="h-4 w-4" /> restaurar o exemplo
          </Button>
        </CardHeader>
        <CardContent className="space-y-4">
          <FieldGrid columns={2}>
            <Field
              wide
              label={
                <RotuloComAjuda
                  titulo="Modelo"
                  paraQueServe="Qual modelo lê a situação e dá o palpite. O aprendizado é separado por modelo: o que uma tarefa aprendeu no E4B não vale no E2B."
                  comoConfigurar="Deixe no padrão do motor ou escolha um dos modelos baixados. Para treinar a mesma tarefa que o jogo usa, escolha o mesmo modelo que ele (o modbridge abre com o Gemma 4 E4B)."
                  exemplo="Padrão do motor (Gemma 4 E2B): a tarefa aparece no menu Aprendizado debaixo desse modelo."
                  atencao="A 1ª escolha num modelo que não está carregado demora alguns segundos (carrega o modelo)."
                >
                  modelo
                </RotuloComAjuda>
              }
            >
              <SelectField
                value={modelo}
                onChange={setModelo}
                emptyOption={padrao ? `padrão do motor (${padrao.nome})` : 'padrão do motor'}
                options={disponiveis.map((m) => {
                  const naoEscolhe = m.capacidades?.escolher === false
                  return {
                    value: m.nome,
                    label: m.nome,
                    disabled: naoEscolhe,
                    hint: naoEscolhe
                      ? 'este modelo não faz o Escolher'
                      : `${nomeDispositivo(m.dispositivo, estado?.placas)}${m.situacao === 'no_disco' ? ' · carrega no 1º pedido' : ''}`,
                  }
                })}
                aria-label="Modelo do Escolher"
              />
            </Field>
            <Field
              label={
                <RotuloComAjuda
                  titulo="Tarefa"
                  paraQueServe="O nome do que está sendo decidido. Cada tarefa aprende separada: todas as escolhas da mesma tarefa (todos os NPCs dela) aprendem juntas."
                  comoConfigurar="Um nome curto, com / para organizar: “guarda/portao”, “combate/tatica”. Para não misturar com o jogo, teste numa tarefa só sua — o padrão é teste/conversa."
                  exemplo="Ensinando aqui na tarefa que o jogo usa (mesmo nome e mesmo modelo), o NPC do jogo passa a escolher diferente."
                  atencao="Testar na tarefa do jogo muda o comportamento dele de verdade."
                >
                  tarefa
                </RotuloComAjuda>
              }
            >
              <Input value={tarefa} onChange={(e) => setTarefa(e.target.value)} placeholder={TAREFA_PADRAO} className="font-mono" aria-label="Tarefa" />
            </Field>
            <Field
              label={
                <RotuloComAjuda
                  titulo="Exploração"
                  paraQueServe={AJUDA_EXPLORACAO.paraQueServe}
                  comoConfigurar={AJUDA_EXPLORACAO.comoConfigurar}
                  exemplo="Para ensinar uma regra que o modelo não conhece (ex.: aqui, a água cura), use treino: a opção subestimada é tentada mais vezes."
                  atencao="Desligada nunca descobre nada novo: use só quando errar custa caro."
                >
                  exploração
                </RotuloComAjuda>
              }
            >
              <SelectField
                value={exploracao}
                onChange={(v) => setExploracao(MODOS_EXPLORACAO.find((m) => m.value === v)?.value ?? 'auto')}
                options={MODOS_EXPLORACAO}
                aria-label="Exploração"
              />
            </Field>
          </FieldGrid>
          <Field
            label={
              <RotuloComAjuda
                titulo="Papel"
                paraQueServe="Quem está decidindo. Vai na instrução de sistema, antes das ações, e ajuda o modelo a dar um palpite coerente com o personagem."
                comoConfigurar="Uma ou duas frases. Opcional."
                exemplo="“Você é Bruno, guarda do portão leste, leal ao rei e desconfiado de estranhos.”"
                atencao="O papel entra no “parecido”: mudar o texto faz as experiências antigas da tarefa pesarem menos."
              >
                papel (opcional)
              </RotuloComAjuda>
            }
          >
            <Textarea value={papel} onChange={(e) => setPapel(e.target.value)} rows={2} placeholder="(sem papel)" aria-label="Papel" />
          </Field>
          <Field
            label={
              <RotuloComAjuda
                titulo="Situação"
                paraQueServe="O que está acontecendo agora, em texto. É o que muda a cada escolha, e é dela que o motor tira o “resumo” que compara com as experiências da tarefa."
                comoConfigurar="Escreva sempre no mesmo formato, mudando só os fatos — o jogo usa uma frase padrão. Ctrl+Enter pede a escolha."
                exemplo="“Noite. Um estranho encapuzado pede para entrar dizendo trazer uma mensagem ao rei.”"
                atencao="Situações escritas de jeitos diferentes parecem diferentes para o motor, mesmo que digam o mesmo."
              >
                situação
              </RotuloComAjuda>
            }
          >
            <Textarea
              value={situacao}
              onChange={(e) => setSituacao(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && e.ctrlKey) {
                  e.preventDefault()
                  void escolher()
                }
              }}
              rows={3}
              placeholder="o que está acontecendo agora"
              aria-label="Situação"
            />
          </Field>
          <div className="space-y-2">
            <p className="text-sm font-medium">
              <RotuloComAjuda
                titulo="Opções"
                paraQueServe="As ações possíveis agora. O motor só escolhe entre elas — nunca inventa outra — e dá a chance de cada uma."
                comoConfigurar="Pelo menos 2. O nome é o que volta na escolha: curto, sem aspas, um diferente para cada opção. A descrição explica ao modelo o que a ação faz."
                exemplo="atacar — atacar o estranho com a lança · negociar — conversar e pedir para ver a mensagem."
                atencao="Opção nova começa só com o palpite do modelo; tirar uma opção não apaga o que ela aprendeu."
              >
                opções ({opcoes.length})
              </RotuloComAjuda>
            </p>
            <ul className="space-y-2">
              {opcoes.map((o, i) => {
                const problema = porOpcao.get(o.id)
                return (
                  <li key={o.id} className="grid grid-cols-[minmax(0,11rem)_minmax(0,1fr)_auto] items-start gap-2">
                    <div className="min-w-0">
                      <Input
                        value={o.nome}
                        onChange={(e) => mudar(o.id, 'nome', e.target.value)}
                        placeholder="nome"
                        className="font-mono"
                        aria-label={`Nome da opção ${i + 1}`}
                        aria-invalid={problema !== undefined}
                      />
                      {problema && <p className="mt-0.5 text-xs text-destructive">{problema}</p>}
                    </div>
                    <Input value={o.descricao} onChange={(e) => mudar(o.id, 'descricao', e.target.value)} placeholder="o que a ação faz" aria-label={`Descrição da opção ${i + 1}`} />
                    <Button
                      variant="ghost"
                      size="icon"
                      title={opcoes.length <= 2 ? 'São precisas pelo menos 2 opções' : 'Tirar esta opção'}
                      aria-label={`Tirar a opção ${o.nome.trim() || i + 1}`}
                      disabled={opcoes.length <= 2}
                      onClick={() => setOpcoes((lista) => lista.filter((x) => x.id !== o.id))}
                    >
                      <X className="h-4 w-4" />
                    </Button>
                  </li>
                )
              })}
            </ul>
            <Button variant="outline" size="sm" onClick={() => setOpcoes((lista) => [...lista, nova()])}>
              <Plus className="h-4 w-4" /> Adicionar opção
            </Button>
          </div>
          <div className="flex flex-wrap items-center gap-3 border-t border-border pt-3">
            <Button onClick={() => void escolher()} disabled={!podePedir}>
              {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <ListChecks className="h-4 w-4" />} {ocupado ? 'escolhendo…' : 'Escolher'}
            </Button>
            {ocupado && <span className="text-xs text-muted-foreground">a 1ª escolha num modelo descarregado leva alguns segundos (carrega o modelo)</span>}
            {!ocupado && geral.length > 0 && <span className="text-xs text-destructive">{geral.join(' ')}</span>}
          </div>
          {erro && <p className="text-sm text-destructive">{erro}</p>}
        </CardContent>
      </Card>

      <Card className="min-w-0">
        <CardHeader className="pb-2">
          <CardTitle className="text-base">Resultado</CardTitle>
        </CardHeader>
        <CardContent>
          {escolha ? (
            <Resultado e={escolha.e} tarefa={escolha.tarefa} />
          ) : (
            <div className="space-y-2 text-sm text-muted-foreground">
              <p>
                No modo Escolher o modelo não escreve: lê a situação e dá a chance de cada opção numa leitura só, e o motor corrige esse palpite com o que a tarefa já
                aprendeu.
              </p>
              <p>
                Clique em <b className="text-foreground">Escolher</b>. Depois diga como foi (deu certo, deu errado, um valor ou “não executada”) — é o que o jogo faz
                pelo modbridge. Repetindo, a barra final das opções muda com as recompensas, e a tarefa aparece no menu Aprendizado.
              </p>
            </div>
          )}
        </CardContent>
      </Card>
    </div>
  )
}
