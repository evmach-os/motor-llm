// Adicionar um modelo: achar (no Hugging Face ou no disco), o motor lê e preenche sozinho, a pessoa confere e salva. Nada é
// baixado antes de salvar, e um arquivo do computador é usado de onde está, sem cópia.
import { useEffect, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import { ExternalLink, FileBox, FolderOpen, Loader2, Search } from 'lucide-react'
import { Badge, Button, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Field, Input, SelectField, cn } from '@evmach/ui'
import { abrirNoNavegador, api, mensagemDeErro } from '@/api/cliente'
import { useConfig, useEstado } from '@/api/consultas'
import type { Achado, Adicionado, AjustesCadastro, ConfigModelo, Funcao, LeituraCadastro, PedidoCadastro, RepositorioHf, Veredito } from '@/api/tipos'
import { bytes } from '@/lib/formato'
import { ABAS, NOME_FUNCAO, TEXTO_ABA, nomeDoFormato, type Aba } from './abas'
import { useAcaoDeModelo } from './atualizar'
import { CamposDoCadastro, ajustesDe, paraEnviar } from './CamposDoCadastro'
import { CamposDeFormato } from './Formatos'
import { CamposDeUso } from './CamposDeUso'
import { Erro } from './partes'

const VEREDITO: Record<Veredito, { texto: string; classe: string }> = {
  roda: { texto: 'roda', classe: 'border-success/30 bg-success-muted text-success' },
  nao_roda: { texto: 'não roda', classe: 'border-destructive/30 bg-destructive/10 text-destructive' },
  nao_cabe: { texto: 'não cabe', classe: 'border-warning/30 bg-warning-muted text-warning' },
  precisa_token: { texto: 'precisa de token', classe: 'border-warning/30 bg-warning-muted text-warning' },
  sem_acesso: { texto: 'sem acesso', classe: 'border-warning/30 bg-warning-muted text-warning' },
  indeterminado: { texto: 'não conferido', classe: 'border-border bg-muted text-muted-foreground' },
}

/** Vídeo e animação só têm os modelos do catálogo. */
const FUNCOES = ['texto', 'transcricao', 'imagem', 'voz', 'musica', 'efeito', '3d'] as const satisfies readonly Funcao[]

/** O que o motor aceita de cada função. */
const ACEITA: Record<(typeof FUNCOES)[number], string> = {
  texto: 'Gemma 4, Qwen3.5 e LFM, com os pesos em safetensors.',
  transcricao: 'Whisper no formato do whisper.cpp (ggml, .bin).',
  imagem: 'Z-Image, Qwen-Image, Qwen-Image-Edit e SDXL (a família do Pony), em GGUF ou safetensors.',
  voz: 'VoxCPM2 em GGUF.',
  musica: 'ACE-Step 1.5 Turbo em GGUF.',
  efeito: 'MOSS SoundEffect em GGUF.',
  '3d': 'TripoSR e TRELLIS.2.',
}

type Encontrado = RepositorioHf & Partial<Pick<Achado, 'veredito' | 'motivo' | 'bytes_download'>>

function Busca({ inicial, lendo, aoEscolher }: { inicial: Funcao; lendo: boolean; aoEscolher: (repositorio: string) => void }) {
  const [funcao, setFuncao] = useState<(typeof FUNCOES)[number]>(FUNCOES.find((f) => f === inicial) ?? 'texto')
  const [texto, setTexto] = useState('')
  const [achados, setAchados] = useState<Encontrado[] | null>(null)
  const [buscando, setBuscando] = useState(false)
  const [erro, setErro] = useState('')
  const procurar = async () => {
    // um nome exato ou um endereço não precisa de busca
    const direto = texto.trim().match(/^(?:https?:\/\/huggingface\.co\/)?([\w.-]+\/[\w.-]+)(?:[/?#].*)?$/)
    if (direto) return aoEscolher(texto.trim())
    setErro('')
    setBuscando(true)
    try {
      setAchados(funcao === 'texto' ? (await api.buscarHf(texto, true)).resultados : (await api.buscarHfDe(funcao, texto)).resultados)
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setBuscando(false)
    }
  }
  return (
    <div className="space-y-3">
      <form
        className="flex flex-wrap items-end gap-3"
        onSubmit={(e) => {
          e.preventDefault()
          void procurar()
        }}
      >
        <Field label="para" className="w-44">
          <SelectField
            className="w-full"
            value={funcao}
            onChange={(f) => {
              setFuncao(f as (typeof FUNCOES)[number])
              setAchados(null)
            }}
            options={FUNCOES.map((f) => ({ value: f, label: NOME_FUNCAO[f] }))}
            aria-label="Para que serve o modelo"
          />
        </Field>
        <Field label="nome, assunto ou link" className="min-w-56 flex-1">
          <Input value={texto} onChange={(e) => setTexto(e.target.value)} placeholder="ex.: qwen3.5 · dono/modelo · https://huggingface.co/…" aria-label="Procurar no Hugging Face" />
        </Field>
        <Button type="submit" disabled={buscando || lendo}>
          {buscando ? <Loader2 className="h-4 w-4 animate-spin" /> : <Search className="h-4 w-4" />} Procurar
        </Button>
      </form>
      <p className="text-xs text-muted-foreground">O motor aceita: {ACEITA[funcao]}</p>
      <Erro>{erro}</Erro>
      {achados && !buscando && (
        <div className="max-h-[45vh] overflow-y-auto">
          {!achados.length && <p className="text-sm text-muted-foreground">Nenhum modelo com esse nome.</p>}
          <ul>
            {achados.map((a) => (
              <li key={a.repositorio} className="flex flex-wrap items-start justify-between gap-2 border-b border-border py-2 last:border-b-0">
                <div className="min-w-0 flex-1">
                  <p className="flex flex-wrap items-center gap-2 text-sm">
                    <button type="button" className="inline-flex items-center gap-1 break-all text-left font-medium text-primary hover:underline" onClick={() => abrirNoNavegador(`https://huggingface.co/${a.repositorio}`)}>
                      {a.repositorio} <ExternalLink className="h-3 w-3 shrink-0" />
                    </button>
                    {a.veredito && (
                      <Badge variant="outline" className={cn('font-normal', VEREDITO[a.veredito].classe)}>
                        {VEREDITO[a.veredito].texto}
                      </Badge>
                    )}
                    {a.restrito && <Badge variant="outline">acesso restrito</Badge>}
                  </p>
                  <p className="text-xs text-muted-foreground">
                    {[a.bytes_download ? bytes(a.bytes_download) : '', a.licenca && `licença ${a.licenca}`, `${(a.downloads ?? 0).toLocaleString('pt-BR')} downloads`].filter(Boolean).join(' · ')}
                  </p>
                  {a.motivo && <p className="text-xs text-warning">{a.motivo}</p>}
                </div>
                <Button size="sm" variant="outline" disabled={lendo || a.veredito === 'nao_roda'} onClick={() => aoEscolher(a.repositorio)} aria-label={`Escolher ${a.repositorio}`}>
                  Escolher
                </Button>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  )
}

function DoDisco({ lendo, aoLer }: { lendo: boolean; aoLer: (caminho: string) => void }) {
  const [caminho, setCaminho] = useState('')
  const [erro, setErro] = useState('')
  const [escolhendo, setEscolhendo] = useState(false)
  const escolher = async (tipo: 'modelo-pasta' | 'modelo-arquivo') => {
    setErro('')
    setEscolhendo(true)
    try {
      const r = await api.escolherArquivo(tipo)
      if (r.caminho) setCaminho(r.caminho)
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setEscolhendo(false)
    }
  }
  return (
    <form
      className="space-y-2"
      onSubmit={(e) => {
        e.preventDefault()
        aoLer(caminho)
      }}
    >
      <div className="flex flex-wrap items-end gap-3">
        <Field label="caminho da pasta ou do arquivo" className="min-w-56 flex-1">
          <Input value={caminho} onChange={(e) => setCaminho(e.target.value)} placeholder="D:\modelos\meu-modelo" aria-label="Caminho da pasta ou do arquivo" />
        </Field>
        <Button type="submit" disabled={lendo || !caminho.trim()}>
          Ler
        </Button>
      </div>
      <div className="flex flex-wrap gap-2">
        <Button type="button" variant="outline" size="sm" disabled={lendo || escolhendo} onClick={() => void escolher('modelo-pasta')}>
          <FolderOpen className="h-4 w-4" /> Escolher pasta…
        </Button>
        <Button type="button" variant="outline" size="sm" disabled={lendo || escolhendo} onClick={() => void escolher('modelo-arquivo')}>
          <FileBox className="h-4 w-4" /> Escolher arquivo…
        </Button>
      </div>
      {erro && <p className="text-sm text-destructive">{erro}</p>}
      <p className="text-xs text-muted-foreground">
        Escolha a pasta do modelo ou um arquivo .gguf, .safetensors ou .bin, ou cole o caminho. O motor usa o modelo de onde ele está: não copia, não muda e nunca apaga os seus arquivos.
      </p>
    </form>
  )
}

function Conferir({ pedido, leitura, aoVoltar, aoSalvar }: { pedido: PedidoCadastro; leitura: LeituraCadastro; aoVoltar: () => void; aoSalvar: (novo: Adicionado) => void }) {
  const a = leitura.modelo!
  const { data: estado } = useEstado()
  const { data: config } = useConfig()
  const { fazer, erro, ocupado } = useAcaoDeModelo()
  const [v, setV] = useState<Required<AjustesCadastro>>(() => ajustesDe(a))
  const [mudado, setMudado] = useState<ConfigModelo | null>(null)
  const placa = estado?.placas[0]
  const cfg: ConfigModelo = mudado ??
    config?.modelos[a.id] ?? { dispositivo: placa ? `gpu:${placa.indice}` : 'cpu', residencia: placa ? 'vram' : 'ram', pre_carregar: false, precisao: 'q8', cache: 'f32', tabela: 'auto' }
  const doHf = a.origem === 'huggingface'
  const total = a.partes.reduce((n, p) => n + p.bytes, 0)
  const salvar = async () => {
    let novo: Adicionado | undefined
    // o download começa depois, com a licença à vista
    await fazer(async () => {
      novo = await api.adicionarModelo({ ...pedido, ajustes: paraEnviar(v), config: a.funcao === 'texto' ? cfg : null, baixar: false, licenca_aceita: '' })
    })
    if (novo) aoSalvar(novo)
  }
  return (
    <div className="space-y-4">
      <div className="space-y-1 rounded-md border border-border bg-muted/40 p-3 text-sm">
        <p>
          <b>{NOME_FUNCAO[a.funcao]}</b> · família {a.familia || 'não identificada'} · {bytes(total)}
          {a.partes[0]?.formato && ` · formato ${nomeDoFormato(a.partes[0].formato)}`}
        </p>
        <p className="text-xs text-muted-foreground">
          Memória estimada: {a.vram > 0 && `${bytes(a.vram)} da placa e `}
          {bytes(a.ram)} de RAM.
        </p>
        {a.partes.length > 1 && (
          <details className="text-xs">
            <summary className="cursor-pointer">Os arquivos ({a.partes.length})</summary>
            <ul className="mt-1 space-y-1 text-muted-foreground">
              {a.partes.map((p) => (
                <li key={`${p.papel}/${p.nome}/${p.caminho}`} className="break-all">
                  {p.papel}: {p.nome || p.caminho} ({bytes(p.bytes)}){p.do_catalogo && ', o mesmo do catálogo do motor'}
                </li>
              ))}
            </ul>
          </details>
        )}
      </div>
      {leitura.avisos.map((x) => (
        <p key={x} className="text-sm text-warning">
          {x}
        </p>
      ))}
      <CamposDoCadastro a={a} v={v} aoMudar={setV} emBranco={leitura.em_branco} />
      {a.funcao === 'texto' && (
        <>
          <CamposDeUso cfg={cfg} placas={estado?.placas ?? []} aoMudar={setMudado} />
          {leitura.formatos && (
            <div className="grid gap-3 sm:grid-cols-2">
              <CamposDeFormato cfg={cfg} formatos={leitura.formatos} aoMudar={setMudado} />
            </div>
          )}
        </>
      )}
      {doHf && a.licenca_url && (
        <button type="button" className="text-sm text-primary underline" onClick={() => abrirNoNavegador(a.licenca_url)}>
          Abrir a licença
        </button>
      )}
      <Erro>{erro}</Erro>
      <DialogFooter>
        <Button variant="outline" onClick={aoVoltar} disabled={ocupado}>
          Voltar
        </Button>
        <Button onClick={() => void salvar()} disabled={ocupado || !v.nome.trim()}>
          {ocupado && <Loader2 className="h-4 w-4 animate-spin" />} {doHf ? 'Salvar e ver o download' : 'Salvar na lista'}
        </Button>
      </DialogFooter>
    </div>
  )
}

/** `inicial`: já com o modelo escolhido (trocar de formato é baixar outra versão). */
export function DialogoAdicionar({ aba, inicial, aoFechar, aoSalvar }: { aba: Aba; inicial?: PedidoCadastro; aoFechar: () => void; aoSalvar: (aba: Aba, novo: Adicionado) => void }) {
  const [origem, setOrigem] = useState<PedidoCadastro['origem']>(inicial?.origem ?? 'huggingface')
  const [pedido, setPedido] = useState<PedidoCadastro | null>(null)
  const [leitura, setLeitura] = useState<LeituraCadastro | null>(null)
  const [lendo, setLendo] = useState(false)
  const [erro, setErro] = useState('')
  const vez = useRef(0)
  const ler = async (p: PedidoCadastro) => {
    const minha = ++vez.current
    setErro('')
    setLendo(true)
    setPedido(p)
    try {
      const l = await api.lerCadastro(p)
      if (minha === vez.current) setLeitura(l)
    } catch (e) {
      if (minha === vez.current) setErro(mensagemDeErro(e))
    } finally {
      if (minha === vez.current) setLendo(false)
    }
  }
  const primeiro = useRef(inicial)
  useEffect(() => {
    const p = primeiro.current
    primeiro.current = undefined
    if (p) void ler(p)
  }, [])
  const voltar = () => {
    // do formulário, volta para a lista de arquivos do mesmo lugar, se havia uma
    if (leitura?.modelo && pedido?.arquivo) return void ler({ ...pedido, arquivo: '' })
    vez.current++
    setLeitura(null)
    setLendo(false)
  }
  return (
    <Dialog open onOpenChange={(o) => !o && aoFechar()}>
      <DialogContent className="max-h-[90vh] max-w-3xl overflow-y-auto">
        <DialogHeader>
          <DialogTitle>Adicionar modelo</DialogTitle>
          <DialogDescription>{leitura?.modelo ? 'Confira o que o motor descobriu. Nada foi baixado ainda.' : 'O motor lê o modelo e preenche os campos. Se não puder rodar, diz o motivo antes de baixar.'}</DialogDescription>
        </DialogHeader>
        {!leitura && (
          <div className="space-y-4">
            <div role="group" aria-label="De onde vem o modelo" className="flex flex-wrap gap-2">
              {(
                [
                  ['huggingface', 'Do Hugging Face'],
                  ['local', 'Deste computador'],
                ] as const
              ).map(([o, nome]) => (
                <Button
                  key={o}
                  type="button"
                  size="sm"
                  variant={origem === o ? 'default' : 'outline'}
                  aria-pressed={origem === o}
                  onClick={() => {
                    setOrigem(o)
                    setErro('')
                  }}
                >
                  {nome}
                </Button>
              ))}
            </div>
            {origem === 'huggingface' ? (
              <Busca inicial={TEXTO_ABA[aba].funcoes[0]} lendo={lendo} aoEscolher={(endereco) => void ler({ origem, endereco, arquivo: '' })} />
            ) : (
              <DoDisco lendo={lendo} aoLer={(endereco) => void ler({ origem, endereco, arquivo: '' })} />
            )}
          </div>
        )}
        {lendo && (
          <p role="status" className="flex items-center gap-2 text-sm text-muted-foreground">
            <Loader2 className="h-4 w-4 animate-spin" /> lendo o modelo…
          </p>
        )}
        {erro && (
          <div className="space-y-1">
            <Erro>{erro}</Erro>
            {/token/i.test(erro) && (
              <Link to="/configuracoes" className="text-sm text-primary underline">
                Gravar o token do Hugging Face em Configurações
              </Link>
            )}
          </div>
        )}
        {leitura && !leitura.modelo && pedido && !lendo && (
          <div className="space-y-3">
            <p className="text-sm">Há mais de um modelo aí. Escolha qual:</p>
            <ul className="max-h-[45vh] space-y-1 overflow-y-auto">
              {leitura.escolhas.map((e) => (
                <li key={e.arquivo}>
                  <button
                    type="button"
                    className="flex w-full flex-wrap items-center justify-between gap-2 rounded-md border border-border px-3 py-2 text-left text-sm hover:bg-muted/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    onClick={() => void ler({ ...pedido, arquivo: e.arquivo })}
                  >
                    <span className="break-all">{e.arquivo}</span>
                    <span className="text-xs text-muted-foreground">
                      {e.formato && `${nomeDoFormato(e.formato)} · `}
                      {bytes(e.bytes)}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
            <Button variant="outline" onClick={voltar}>
              Voltar
            </Button>
          </div>
        )}
        {leitura?.modelo && pedido && !lendo && (
          <Conferir
            key={`${pedido.endereco}/${pedido.arquivo}`}
            pedido={pedido}
            leitura={leitura}
            aoVoltar={voltar}
            aoSalvar={(n) => aoSalvar(ABAS.find((x) => TEXTO_ABA[x].funcoes.includes(n.funcao)) ?? 'texto', n)}
          />
        )}
      </DialogContent>
    </Dialog>
  )
}
