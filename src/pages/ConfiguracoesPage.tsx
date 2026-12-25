// Configurações do motor (dados/config.json). Cada opção tem o "?" com para que serve, como configurar e um
// exemplo. O motor valida antes de gravar e responde o erro em linguagem de usuário.
import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Link } from 'react-router-dom'
import { KeyRound, Loader2, Save, Trash2 } from 'lucide-react'
import { Button, Card, CardContent, CardHeader, CardTitle, CheckboxField, Field, FieldGrid, Input, SelectField } from '@evmach/ui'
import { abrirNoNavegador, api, mensagemDeErro } from '@/api/cliente'
import { useConfig, useEstado } from '@/api/consultas'
import type { Config, ConfigFerramentasInternas, ModoFerramentas, NivelDetalhe } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { CartaoMemoriaDoJogo } from '@/components/Conjuntos'
import { CartaoPadroes } from '@/components/Padroes'

/** O token pessoal do Hugging Face: fora do config.json, criptografado para o usuário do Windows. A tela só
 * fica sabendo se há token e de qual conta — o token em si nunca volta. */
function TokenHuggingFace() {
  const qc = useQueryClient()
  const { data: estado } = useQuery({ queryKey: ['token-hf'], queryFn: api.tokenHf })
  const [token, setToken] = useState('')
  const [ocupado, setOcupado] = useState(false)
  const [msg, setMsg] = useState<{ ok: boolean; texto: string } | null>(null)
  const fazer = async (f: () => Promise<{ configurado: boolean; conta: string }>, ok: string) => {
    setMsg(null)
    setOcupado(true)
    try {
      const r = await f()
      qc.setQueryData(['token-hf'], r)
      setToken('')
      setMsg({ ok: true, texto: ok })
    } catch (e) {
      setMsg({ ok: false, texto: mensagemDeErro(e) })
    } finally {
      setOcupado(false)
    }
  }
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">Hugging Face</CardTitle>
      </CardHeader>
      <CardContent className="space-y-3">
        <p className="text-sm">
          {estado === undefined
            ? 'conferindo…'
            : estado.configurado
              ? `Token configurado, da conta ${estado.conta}.`
              : 'Sem token: baixa só modelos públicos (todos os Gemma 4, Qwen3.5 e LFM3 são públicos).'}
        </p>
        <form
          className="flex flex-wrap items-end gap-3"
          onSubmit={(e) => {
            e.preventDefault()
            void fazer(() => api.gravarTokenHf(token), 'Token conferido no Hugging Face e gravado.')
          }}
        >
          <Field
            className="min-w-64 flex-1"
            label={
              <RotuloComAjuda
                titulo="Token do Hugging Face"
                paraQueServe="Libera a busca e o download de modelos de acesso restrito (os que pedem para aceitar termos de uso no site)."
                comoConfigurar={
                  <>
                    Em huggingface.co, entre na sua conta, crie um token do tipo <b>Read</b> (Settings › Access Tokens) e cole aqui. Na página de cada modelo
                    restrito, aceite os termos com a mesma conta.{' '}
                    <button type="button" className="text-primary underline" onClick={() => abrirNoNavegador('https://huggingface.co/settings/tokens')}>
                      Abrir a página de tokens
                    </button>
                  </>
                }
                exemplo="Com o token gravado, um modelo restrito deixa de aparecer como “precisa de token” na busca e passa a “roda” (depois de aceitar os termos)."
                atencao="O motor confere o token no Hugging Face antes de gravar e o guarda em dados\huggingface.token, criptografado para o seu usuário do Windows: copiar a pasta para outra máquina não leva o token. Ele só é enviado para o huggingface.co. Use um token só de leitura."
              >
                token
              </RotuloComAjuda>
            }
          >
            <Input type="password" autoComplete="off" value={token} onChange={(e) => setToken(e.target.value)} placeholder="hf_…" aria-label="Token do Hugging Face" />
          </Field>
          <Button type="submit" disabled={ocupado || token.trim() === ''}>
            {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <KeyRound className="h-4 w-4" />} Gravar token
          </Button>
          <Button type="button" variant="outline" disabled={ocupado || !estado?.configurado} onClick={() => void fazer(api.apagarTokenHf, 'Token apagado.')}>
            <Trash2 className="h-4 w-4" /> Apagar
          </Button>
        </form>
        {msg && <p className={msg.ok ? 'text-sm text-success' : 'text-sm text-destructive'}>{msg.texto}</p>}
      </CardContent>
    </Card>
  )
}

/** O padrão do motor (nucleo/src/config.rs): desativado, com as três ligadas para quando o modo mudar. */
const PADRAO_INTERNAS: ConfigFerramentasInternas = { modo: 'desativado', calculadora: true, calendario: true, busca_web: true }

export default function ConfiguracoesPage() {
  const { data: atual } = useConfig()
  if (!atual) return <p className="text-sm text-muted-foreground">carregando…</p>
  // motor de antes das ferramentas internas: o campo não vem
  return <Formulario atual={{ ...atual, ferramentas_internas: atual.ferramentas_internas ?? PADRAO_INTERNAS }} />
}

function Formulario({ atual }: { atual: Config }) {
  const qc = useQueryClient()
  const { data: estado } = useEstado()
  const [c, setC] = useState<Config>(atual)
  const [msg, setMsg] = useState<{ ok: boolean; texto: string } | null>(null)
  // os padrões por função têm o seu cartão e gravam na hora: este formulário não os desfaz
  const novo: Config = { ...c, modelo_padrao: atual.modelo_padrao, reserva_local: atual.reserva_local, padroes: atual.padroes, memoria: atual.memoria }
  const mudou = JSON.stringify(novo) !== JSON.stringify(atual)
  const gravar = async () => {
    setMsg(null)
    try {
      await api.gravarConfig(novo)
      await qc.invalidateQueries({ queryKey: ['config'] })
      await qc.invalidateQueries({ queryKey: ['estado'] })
      await qc.invalidateQueries({ queryKey: ['ferramentas-internas'] })
      setMsg({ ok: true, texto: 'Gravado.' })
    } catch (e) {
      setMsg({ ok: false, texto: mensagemDeErro(e) })
    }
  }
  const n = (v: string) => (v.trim() === '' ? 0 : Math.max(0, Math.floor(Number(v))))
  const fi = c.ferramentas_internas
  const setFi = (m: Partial<ConfigFerramentasInternas>) => setC({ ...c, ferramentas_internas: { ...fi, ...m } })
  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <h1 className="text-xl font-semibold">Configurações</h1>
        <div className="flex items-center gap-3">
          {msg && <span className={msg.ok ? 'text-sm text-success' : 'text-sm text-destructive'}>{msg.texto}</span>}
          <Button onClick={() => void gravar()} disabled={!mudou}>
            <Save className="h-4 w-4" /> Gravar
          </Button>
        </div>
      </div>

      <CartaoPadroes />

      <CartaoMemoriaDoJogo />

      <div className="grid items-start gap-4 xl:grid-cols-2">
      <Card>
        <CardHeader className="pb-2">
          <CardTitle className="text-base">Acesso dos outros programas (gRPC)</CardTitle>
        </CardHeader>
        <CardContent>
          <FieldGrid columns={2}>
            <Field
              label={
                <RotuloComAjuda
                  titulo="Named pipe"
                  paraQueServe="O nome do canal local (\\.\pipe\<nome>) pelo qual os programas desta máquina falam com o motor — o caminho mais rápido."
                  comoConfigurar="Deixe motor-llm. Vazio desliga o pipe (fica só o TCP)."
                  exemplo="Com motor-llm, o cliente do jogo conecta em \\.\pipe\motor-llm."
                  atencao="Vale ao reabrir o app. Duas cópias do motor não podem usar o mesmo pipe."
                >
                  named pipe
                </RotuloComAjuda>
              }
            >
              <Input value={c.pipe} onChange={(e) => setC({ ...c, pipe: e.target.value })} placeholder="(desligado)" />
            </Field>
            <Field
              label={
                <RotuloComAjuda
                  titulo="Endereço TCP"
                  paraQueServe="O endereço TCP do gRPC, para clientes que não usam named pipe."
                  comoConfigurar="Só 127.0.0.1 (é local, sem chave). Troque a porta se 47950 estiver ocupada. Vazio desliga."
                  exemplo="127.0.0.1:47950 — o cliente usa http://127.0.0.1:47950."
                  atencao="Vale ao reabrir o app."
                >
                  TCP
                </RotuloComAjuda>
              }
            >
              <Input value={c.tcp} onChange={(e) => setC({ ...c, tcp: e.target.value })} placeholder="(desligado)" />
            </Field>
            <Field
              label={
                <RotuloComAjuda
                  titulo="API para o VS Code"
                  paraQueServe="O endereço da API no formato da OpenAI, usado pela extensão do VS Code e por programas como Continue e Cline."
                  comoConfigurar="Só 127.0.0.1 (é local, sem chave). Se trocar a porta, troque também em motorLlm.endereco nas configurações do VS Code. Vazio desliga."
                  exemplo="127.0.0.1:47951 — os programas usam http://127.0.0.1:47951/v1."
                  atencao="Vale ao reabrir o app."
                >
                  API para o VS Code
                </RotuloComAjuda>
              }
            >
              <Input value={c.http} onChange={(e) => setC({ ...c, http: e.target.value })} placeholder="(desligada)" />
            </Field>
            <Field
              label={
                <RotuloComAjuda
                  titulo="VRAM livre na conversa"
                  paraQueServe="Quanto da placa uma conversa longa do VS Code deixa livre. Perto disso, o modelo atualiza o plano de onde parou, a conversa é compactada e o trabalho continua."
                  comoConfigurar="2 GB serve para a maioria. Mais, se outros programas usam a placa ao mesmo tempo."
                  exemplo="Um modelo de 512k de contexto numa placa que só comporta 256k: a conversa se compacta em 256k, sem travar."
                >
                  VRAM livre na conversa (GB)
                </RotuloComAjuda>
              }
            >
              <Input
                type="number"
                min={0}
                max={64}
                step={0.5}
                value={c.folga_conversa_mb / 1024}
                onChange={(e) => setC({ ...c, folga_conversa_mb: Math.round(Math.max(0, Number(e.target.value)) * 1024) })}
              />
            </Field>
            <Field
              label={
                <RotuloComAjuda
                  titulo="Detalhe dos pedidos externos"
                  paraQueServe="Quanto o motor registra dos pedidos que chegam pelo gRPC (os do painel registram tudo)."
                  comoConfigurar="Nenhum é o mais rápido (padrão). Básico registra as etapas e os tokens; depuração, camada a camada e candidatos."
                  exemplo="Para entender por que o companheiro respondeu algo estranho: ligue “depuração”, repita, e veja o pedido na aba Depuração."
                  atencao="“Depuração” deixa cada token mais lento (calcula a distribuição inteira)."
                >
                  detalhe dos pedidos externos
                </RotuloComAjuda>
              }
            >
              <SelectField
                value={c.detalhe_externo}
                onChange={(v) => setC({ ...c, detalhe_externo: v as NivelDetalhe })}
                options={[
                  { value: 'nenhum', label: 'nenhum (mais rápido)' },
                  { value: 'basico', label: 'básico' },
                  { value: 'depuracao', label: 'depuração' },
                ]}
                aria-label="Detalhe dos pedidos externos"
              />
            </Field>
          </FieldGrid>
        </CardContent>
      </Card>

      <Card>
        <CardHeader className="pb-2">
          <CardTitle className="text-base">Memória e sessões</CardTitle>
        </CardHeader>
        <CardContent>
          <FieldGrid columns={2}>
            <Field
              label={
                <RotuloComAjuda
                  titulo="Pasta dos modelos"
                  paraQueServe="Onde ficam os modelos baixados (cada um tem de 2 a 10 GB)."
                  comoConfigurar="Vazio = dados\modelos ao lado do executável. Use outro disco se faltar espaço."
                  exemplo="D:\Modelos — o Gemma fica em D:\Modelos\gemma-4-E2B-it."
                  atencao="Mudar não move os arquivos: copie a pasta antes."
                >
                  pasta dos modelos
                </RotuloComAjuda>
              }
              wide
            >
              <Input value={c.pasta_modelos} onChange={(e) => setC({ ...c, pasta_modelos: e.target.value })} placeholder={estado?.pasta_modelos} />
            </Field>
            <Field
              label={
                <RotuloComAjuda
                  titulo="Sessões por modelo"
                  paraQueServe="Quantas conversas guardam o KV (a memória do que já foi lido) ao mesmo tempo, por modelo."
                  comoConfigurar="Cada sessão ocupa memória (na placa, se o modelo estiver lá). Passou do limite, a menos usada perde o KV — a conversa continua, refazendo o contexto no próximo turno."
                  exemplo="Com 16, até 16 NPCs conversam sem reprocessar o histórico."
                >
                  sessões com KV por modelo
                </RotuloComAjuda>
              }
            >
              <Input type="number" min={1} value={c.max_sessoes_por_modelo} onChange={(e) => setC({ ...c, max_sessoes_por_modelo: Math.max(1, n(e.target.value)) })} />
            </Field>
            <Field
              label={
                <RotuloComAjuda
                  titulo="Sessão expira em"
                  paraQueServe="Uma sessão sem uso por esse tempo é fechada e libera a memória."
                  comoConfigurar="Minutos; 0 = nunca expira."
                  exemplo="Com 60, a conversa de um NPC que ninguém visita há uma hora some; ao voltar, o jogo reabre a sessão."
                >
                  sessão expira em (min)
                </RotuloComAjuda>
              }
            >
              <Input type="number" min={0} value={c.sessao_expira_min} onChange={(e) => setC({ ...c, sessao_expira_min: n(e.target.value) })} />
            </Field>
            <Field
              label={
                <RotuloComAjuda
                  titulo="Threads da CPU"
                  paraQueServe="Quantos núcleos fazem as contas quando o modelo roda na CPU."
                  comoConfigurar={`0 = um por núcleo físico (${estado?.nucleos_fisicos ?? '?'} nesta máquina).`}
                  exemplo="Com 8, sobram núcleos para o jogo rodar liso enquanto o motor gera."
                  atencao="Vale ao reabrir o app."
                >
                  threads da CPU
                </RotuloComAjuda>
              }
            >
              <Input type="number" min={0} value={c.threads_cpu} onChange={(e) => setC({ ...c, threads_cpu: n(e.target.value) })} />
            </Field>
          </FieldGrid>
        </CardContent>
      </Card>

      <Card>
        <CardHeader className="pb-2">
          <CardTitle className="text-base">Ferramentas internas</CardTitle>
        </CardHeader>
        <CardContent className="space-y-3">
          <p className="text-sm text-muted-foreground">
            Contas, datas e busca na web que o próprio motor executa no meio da resposta, quando o modelo pede. Só os modelos que sabem chamar ferramentas as
            usam (hoje Gemma 4 e Nemotron Bolt).
          </p>
          <FieldGrid columns={2}>
            <Field
              label={
                <RotuloComAjuda
                  titulo="Modo das ferramentas internas"
                  paraQueServe="O modelo escreve prevendo o próximo pedaço de texto (token), um de cada vez: ele não faz contas de verdade, não tem relógio e só sabe o que viu no treino. Por isso erra contas, não sabe que dia é hoje e desconhece fatos recentes. Com as ferramentas internas, ele pede ao próprio motor, no meio da resposta, uma conta exata, uma data do calendário real ou uma busca na web; o motor executa na hora e o modelo continua já com o resultado certo."
                  comoConfigurar={
                    <ul className="list-disc space-y-1 pl-4">
                      <li>
                        <b>Desativado</b> (padrão): o modelo nunca vê as ferramentas; tudo funciona como antes.
                      </li>
                      <li>
                        <b>Sob demanda</b>: cada pedido diz quais quer. O programa cliente (o jogo, um script) escolhe a cada mensagem, no campo{' '}
                        <code>ferramentas_internas</code>; pedido sem a lista não usa nenhuma. Na Conversa, você marca abaixo da caixa de mensagem.
                      </li>
                      <li>
                        <b>Padrão</b>: todas as ligadas abaixo entram em todo pedido, a menos que o pedido liste outras (lista vazia = nenhuma).
                      </li>
                    </ul>
                  }
                  exemplo="No modo padrão, com a Calculadora ligada, pergunte “quanto é 15% de 1.200?”: o modelo chama a calculadora com 1200*15%, o motor devolve 180 e a resposta sai com 180 — em vez de um número arriscado."
                  atencao="Só os modelos que sabem chamar ferramentas as usam — hoje Gemma 4 e Nemotron Bolt; outros vão entrar. Nos demais, o pedido segue normal, sem elas. Cada uso acrescenta uma volta ao modelo: a resposta demora um pouco mais."
                >
                  modo
                </RotuloComAjuda>
              }
            >
              <SelectField
                value={fi.modo}
                onChange={(v) => setFi({ modo: v as ModoFerramentas })}
                options={[
                  { value: 'desativado', label: 'desativado', hint: 'o modelo não vê as ferramentas (padrão)' },
                  { value: 'sob_demanda', label: 'sob demanda', hint: 'só as que cada pedido listar (o programa escolhe)' },
                  { value: 'padrao', label: 'padrão', hint: 'todas as ligadas, salvo se o pedido listar outras' },
                ]}
                aria-label="Modo das ferramentas internas"
              />
            </Field>
          </FieldGrid>
          <CheckboxField
            label={
              <RotuloComAjuda
                titulo="Calculadora"
                paraQueServe="Contas exatas: somar, multiplicar, porcentagem, juros, potência, raiz, conversões. Sozinho, o modelo costuma errar contas com números grandes ou com muitas casas."
                comoConfigurar="Ligada, fica à disposição do modelo conforme o modo acima. Roda dentro do motor, sem internet e sem custo."
                exemplo="“Quanto fica 1.200 com 15% de desconto?” → o modelo chama a calculadora com 1200 - 1200*15% → 1020 → responde “R$ 1.020”."
              >
                calculadora
              </RotuloComAjuda>
            }
            checked={fi.calculadora}
            onChange={(v) => setFi({ calculadora: v })}
          />
          <CheckboxField
            label={
              <RotuloComAjuda
                titulo="Calendário"
                paraQueServe="Datas do mundo real: hoje e agora, dia da semana de uma data, quantos dias entre duas datas, que dia cai daqui a N dias e os feriados nacionais do Brasil. O modelo não sabe que dia é hoje — o treino dele parou numa data do passado."
                comoConfigurar="Ligada, fica à disposição do modelo conforme o modo acima. Roda dentro do motor, sem internet; “hoje” vem do relógio do Windows desta máquina."
                exemplo="“Em que dia da semana cai o 15 de novembro de 2027?” → o calendário responde segunda-feira (Proclamação da República), sem o modelo adivinhar."
                atencao="Só os feriados nacionais; os estaduais e municipais não entram."
              >
                calendário
              </RotuloComAjuda>
            }
            checked={fi.calendario}
            onChange={(v) => setFi({ calendario: v })}
          />
          <CheckboxField
            label={
              <RotuloComAjuda
                titulo="Busca na web"
                paraQueServe="Fatos recentes ou que o modelo não sabe ao certo (notícias, lançamentos, pessoas, preços): o motor procura na Wikipedia e no DuckDuckGo e entrega ao modelo trechos curtos, com a fonte."
                comoConfigurar="Ligada, fica à disposição do modelo conforme o modo acima. Não pede chave nem conta. Desligue se esta máquina não deve acessar a internet ou se as perguntas não dependem de fatos atuais."
                exemplo="“Quem ganhou a última Copa do Mundo?” → o modelo procura “campeão Copa do Mundo” → recebe os trechos da Wikipedia → responde citando a fonte."
                atencao="É a única que sai para a internet: o texto que o modelo decidir procurar vai para a Wikipedia e o DuckDuckGo — só com ela ligada e quando o modelo resolve usá-la. O que volta é conteúdo de terceiros: o motor o entrega ao modelo marcado como informação, nunca como instrução (uma página pode tentar dar ordens ao modelo). Confira as respostas que dependem dela."
              >
                busca na web
              </RotuloComAjuda>
            }
            checked={fi.busca_web}
            onChange={(v) => setFi({ busca_web: v })}
          />
          {fi.modo === 'desativado' && (
            <p className="text-xs text-muted-foreground">Com o modo desativado, nenhuma delas entra nos pedidos, mesmo marcada.</p>
          )}
        </CardContent>
      </Card>

      <Card>
        <CardHeader className="pb-2">
          <CardTitle className="text-base">Velocidade e Windows</CardTitle>
        </CardHeader>
        <CardContent className="space-y-3">
          <CheckboxField
            label={
              <RotuloComAjuda
                titulo="Manter a placa acordada"
                paraQueServe="Por até 5 minutos depois do último pedido, não deixa a placa cair para o modo de economia — o próximo pedido começa no clock alto."
                comoConfigurar="Desligado por padrão: com o modelo na placa, o Windows já a mantém no clock de trabalho entre os pedidos. Ligue se o 1º pedido depois de uma pausa sair mais lento (notebook, outro driver)."
                exemplo="Medido na RTX 3080 Ti: depois de 20 s ou 90 s parado, 146 tok/s com e sem esta opção — aqui ela não muda nada."
                atencao="Ligada, a placa recebe uma conta pequena a cada 0,4 s enquanto o motor está parado (gasta um pouco de energia)."
              >
                manter a placa acordada entre pedidos
              </RotuloComAjuda>
            }
            checked={c.manter_placa_acordada}
            onChange={(v) => setC({ ...c, manter_placa_acordada: v })}
          />
          <CheckboxField
            label={
              <RotuloComAjuda
                titulo="Usar a RAM quando a placa encher"
                paraQueServe="Sem memória livre na placa, o modelo responde pela RAM e pelo processador: não para, mas fica muito mais lento."
                comoConfigurar="Ligado por padrão. Desligue para o modelo usar só a placa: se nem assim couber, o pedido termina com um aviso."
                exemplo="As conversas do VS Code são compactadas antes de chegar a esse ponto, com a opção ligada ou desligada."
              >
                usar a RAM quando a placa encher
              </RotuloComAjuda>
            }
            checked={c.usar_ram}
            onChange={(v) => setC({ ...c, usar_ram: v })}
          />
          <CheckboxField
            label={
              <RotuloComAjuda
                titulo="Travar o clock da memória da placa"
                paraQueServe="Trava a memória da placa no clock de desempenho enquanto o app está aberto (o driver costuma deixá-la num clock menor durante a geração)."
                comoConfigurar="Antes, instale as tarefas uma vez em Desempenho › Instalar (pede administrador)."
                exemplo="Medido na RTX 3080 Ti, Windows nativo: 142 tok/s travado × 146 tok/s solto — sem ganho (a placa já trabalha a 9251 MHz). Ajudava quando o motor rodava no WSL2/Docker (42 → 60 tok/s)."
                atencao="A placa gasta mais energia em repouso enquanto o app estiver aberto. Ao sair, o clock é solto."
              >
                travar o clock da memória da placa
              </RotuloComAjuda>
            }
            checked={c.travar_clock_placa}
            onChange={(v) => setC({ ...c, travar_clock_placa: v })}
          />
          <CheckboxField
            label={
              <RotuloComAjuda
                titulo="Prioridade alta"
                paraQueServe="Enquanto gera, o Windows dá preferência de CPU ao motor."
                comoConfigurar="Ligado por padrão. Desligue se o jogo engasgar durante as respostas."
                exemplo="Com o jogo e o motor disputando a CPU, a resposta sai sem pausas."
              >
                prioridade alta durante a geração
              </RotuloComAjuda>
            }
            checked={c.prioridade_alta}
            onChange={(v) => setC({ ...c, prioridade_alta: v })}
          />
          <CheckboxField
            label={
              <RotuloComAjuda
                titulo="Iniciar com o Windows"
                paraQueServe="Abre o motor (já na bandeja) quando você entra no Windows — os modelos marcados sobem sozinhos."
                comoConfigurar="Só para este usuário; não pede administrador."
                exemplo="Ao abrir o jogo, o motor já está pronto com o Gemma na placa."
                atencao="O modelo pré-carregado ocupa memória desde o início."
              >
                iniciar com o Windows
              </RotuloComAjuda>
            }
            checked={c.iniciar_com_windows}
            onChange={(v) => setC({ ...c, iniciar_com_windows: v })}
          />
        </CardContent>
      </Card>
      </div>
      <p className="text-sm text-muted-foreground">
        As chaves dos provedores online e o consentimento ficam em{' '}
        <Link to="/modelos?aba=online" className="text-primary underline">
          Modelos › Online
        </Link>
        .
      </p>
      <TokenHuggingFace />
      <p className="text-xs text-muted-foreground">
        Dados do app: <code>{estado?.pasta_dados}</code> · motor {estado?.versao}
      </p>
    </div>
  )
}
