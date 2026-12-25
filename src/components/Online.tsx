// Os modelos ONLINE (docs/ONLINE.md), na parte "Online" da tela Modelos: os modelos e as chaves dos provedores de cada função, e o
// consentimento (cartão e diálogo). A regra mora no motor: sem o aceite, ele
// recusa tudo o que é online (412 `consentimento_online`); a tela só mostra e pede.
import { useState, type ReactNode } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { CircleCheck, CloudUpload, Globe, KeyRound, ListPlus, Loader2, Plus, RefreshCw, ShieldAlert, Trash2 } from 'lucide-react'
import {
  Badge,
  Button,
  Card,
  CardContent,
  CardHeader,
  CardTitle,
  CheckboxField,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Field,
  Input,
  SelectField,
} from '@evmach/ui'
import { abrirNoNavegador, api, mensagemDeErro } from '@/api/cliente'
import { useOnline, useVoz } from '@/api/consultas'
import type { ConsentimentoOnline, EstadoOnline, Modelo, ModeloListadoOnline, ProvedorOnline } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import type { Aba } from '@/components/modelos/abas'
import { textoCusto } from '@/components/tresd/custo'
import { useComConsentimento } from '@/components/useComConsentimento'
import { NOME_SITUACAO, nomeProvedor } from '@/lib/formato'

function preco(e: number, s: number): string {
  if (!e && !s) return 'preço: veja no provedor'
  const f = (v: number) => v.toLocaleString('pt-BR', { maximumFractionDigits: 3 })
  return `US$ ${f(e)} / ${f(s)} por milhão de tokens (entrada/saída)`
}

/** Quanto o modelo aceita de uma vez, quando o provedor diz. */
function contexto(n: number): string {
  return n > 0 ? ` · até ${n.toLocaleString('pt-BR')} tokens` : ''
}

/** O selo dos modelos online: o provedor e o aviso de que os dados saem do computador. */
export function SeloOnline({ provedor, online }: { provedor?: string; online?: EstadoOnline }) {
  return (
    <span className="inline-flex flex-wrap items-center gap-1">
      <Badge variant="info">
        <Globe className="h-3 w-3" /> {nomeProvedor(provedor, online) || 'online'}
      </Badge>
      <Badge variant="outline" className="border-warning text-warning" title="Cada pedido vai pela internet para o provedor: texto, imagens, contexto do jogo e ferramentas.">
        <CloudUpload className="h-3 w-3" /> dados saem do computador
      </Badge>
    </span>
  )
}

/** O diálogo do consentimento (o texto vem do motor, igual ao do Studio). `aoAceitar` roda depois do aceite. */
export function DialogoConsentimento({ aberto, aoFechar, aoAceitar }: { aberto: boolean; aoFechar: () => void; aoAceitar?: () => void | Promise<void> }) {
  const qc = useQueryClient()
  const { data: online } = useOnline()
  const [li, setLi] = useState(false)
  const [ocupado, setOcupado] = useState(false)
  const [erro, setErro] = useState('')
  const c: ConsentimentoOnline | undefined = online?.consentimento
  const aceitar = async () => {
    if (!c) return
    setErro('')
    setOcupado(true)
    try {
      const r = await api.decidirConsentimento(true, c.versao_texto)
      qc.setQueryData(['online'], r)
      await qc.invalidateQueries({ queryKey: ['estado'] })
      aoFechar()
      setLi(false)
      await aoAceitar?.()
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setOcupado(false)
    }
  }
  return (
    <Dialog open={aberto} onOpenChange={(v) => !v && aoFechar()}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <ShieldAlert className="h-5 w-5 text-warning" /> {c?.titulo ?? 'Usar modelos online'}
          </DialogTitle>
          <DialogDescription>Leia antes de aceitar. Vale uma vez para todos os modelos online, até você revogar em Modelos › Online.</DialogDescription>
        </DialogHeader>
        <div className="max-h-[50vh] space-y-3 overflow-y-auto rounded-md border border-border bg-muted/40 p-3 text-sm">
          {(c?.texto ?? 'carregando…').split('\n\n').map((p) => (
            <p key={p}>{p}</p>
          ))}
        </div>
        <CheckboxField label="Li e entendi: os dados dos pedidos aos modelos online saem deste computador e os custos são meus." checked={li} onChange={setLi} />
        {erro && <p className="text-sm text-destructive">{erro}</p>}
        <DialogFooter>
          <Button variant="outline" onClick={aoFechar}>
            Agora não
          </Button>
          <Button onClick={() => void aceitar()} disabled={!li || !c || ocupado}>
            {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <CircleCheck className="h-4 w-4" />} Aceitar e usar modelos online
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

// ─── consentimento e chaves ──────────────────────────────────────────────────────────────────────

/** O cartão do consentimento: o estado, a data, revogar (ou aceitar). */
function CartaoConsentimento() {
  const qc = useQueryClient()
  const { data: online } = useOnline()
  const [dialogo, setDialogo] = useState(false)
  const [confirmar, setConfirmar] = useState(false)
  const [msg, setMsg] = useState('')
  const c = online?.consentimento
  const revogar = async () => {
    setMsg('')
    try {
      qc.setQueryData(['online'], await api.decidirConsentimento(false, c?.versao_texto ?? 0))
      await qc.invalidateQueries({ queryKey: ['estado'] })
      await qc.invalidateQueries({ queryKey: ['config'] })
    } catch (e) {
      setMsg(mensagemDeErro(e))
    }
    setConfirmar(false)
  }
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="flex items-center gap-2 text-base">
          <ShieldAlert className="h-4 w-4" /> Modelos online: consentimento
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-3 text-sm">
        {!c ? (
          <p className="text-muted-foreground">conferindo…</p>
        ) : c.aceito ? (
          <>
            <p className="text-success">
              Aceito em {new Date(c.aceito_em_ms).toLocaleString('pt-BR')} ({c.aceito_por === 'painel' ? 'nesta tela' : c.aceito_por}). Os modelos online podem ser usados
              e escolhidos como padrão.
            </p>
            {c.texto_mudou && <p className="text-muted-foreground">O texto foi atualizado depois do seu aceite, que continua valendo. Leia o atual abaixo; se não concordar, revogue.</p>}
            <div className="flex flex-wrap gap-2">
              <Button variant="outline" onClick={() => setDialogo(true)}>
                Ler o texto de novo
              </Button>
              <Button variant="destructive" onClick={() => setConfirmar(true)}>
                Revogar
              </Button>
            </div>
          </>
        ) : (
          <>
            <p>
              Não aceito: os modelos online ficam bloqueados (nada sai deste computador).
              {c.revogado_em_ms > 0 && ` Revogado em ${new Date(c.revogado_em_ms).toLocaleString('pt-BR')}.`}
            </p>
            <Button onClick={() => setDialogo(true)}>Ler e decidir</Button>
          </>
        )}
        {msg && <p className="text-destructive">{msg}</p>}
      </CardContent>
      <DialogoConsentimento aberto={dialogo && !c?.aceito} aoFechar={() => setDialogo(false)} />
      <Dialog open={dialogo && !!c?.aceito} onOpenChange={setDialogo}>
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle>{c?.titulo}</DialogTitle>
          </DialogHeader>
          <div className="max-h-[50vh] space-y-3 overflow-y-auto text-sm">
            {(c?.texto ?? '').split('\n\n').map((p) => (
              <p key={p}>{p}</p>
            ))}
          </div>
        </DialogContent>
      </Dialog>
      <Dialog open={confirmar} onOpenChange={setConfirmar}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Revogar o uso de modelos online?</DialogTitle>
            <DialogDescription>
              Os modelos online param na hora (até os pedidos em andamento). Se o padrão for online, o motor volta a usar a reserva local. As chaves continuam gravadas;
              para usar de novo, é preciso aceitar outra vez.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setConfirmar(false)}>
              Manter
            </Button>
            <Button variant="destructive" onClick={() => void revogar()}>
              Revogar
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </Card>
  )
}

/** A chave e a URL base de um provedor. `testar`: como conferir a chave (o padrão lista os modelos de conversa).
 * `chaveDe`: o dono da chave, quando dois provedores usam a mesma. */
export function LinhaProvedor({ p, aceito, testar, chaveDe = p.id }: { p: Pick<ProvedorOnline, 'id' | 'nome' | 'chave' | 'url_base' | 'url_padrao' | 'site_chaves'>; aceito: boolean; testar?: () => Promise<string>; chaveDe?: string }) {
  const qc = useQueryClient()
  const [chave, setChave] = useState('')
  const [url, setUrl] = useState(p.url_base)
  const [ocupado, setOcupado] = useState(false)
  const [msg, setMsg] = useState<{ ok: boolean; texto: string } | null>(null)
  const { rodar, dialogo } = useComConsentimento()
  const fazer = async (f: () => Promise<string>) => {
    setMsg(null)
    setOcupado(true)
    try {
      setMsg({ ok: true, texto: await f() })
      await qc.invalidateQueries({ queryKey: ['online'] })
      await qc.invalidateQueries({ queryKey: ['estado'] })
      await qc.invalidateQueries({ queryKey: ['3d'] })
      await qc.invalidateQueries({ queryKey: ['voz'] })
    } catch (e) {
      setMsg({ ok: false, texto: mensagemDeErro(e) })
    } finally {
      setOcupado(false)
    }
  }
  return (
    <div className="space-y-2 rounded-md border border-border p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="font-medium">{p.nome}</p>
        <span className="text-xs text-muted-foreground">{p.chave ? `chave ${p.chave}` : 'sem chave'}</span>
      </div>
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault()
          void fazer(async () => {
            await api.gravarChaveOnline(chaveDe, chave)
            setChave('')
            return 'Chave gravada (criptografada para o seu usuário do Windows).'
          })
        }}
      >
        <Field className="min-w-56 flex-1" label="chave da API">
          <Input type="password" autoComplete="off" value={chave} onChange={(e) => setChave(e.target.value)} placeholder={p.chave ?? 'cole a chave'} aria-label={`Chave da API ${p.nome}`} />
        </Field>
        <Button type="submit" disabled={ocupado || chave.trim() === ''}>
          <KeyRound className="h-4 w-4" /> Gravar
        </Button>
        <Button
          type="button"
          variant="outline"
          disabled={ocupado || !p.chave}
          title={aceito ? 'Confere a chave no provedor' : 'Testar já fala com o provedor: pede o consentimento antes'}
          onClick={() =>
            void rodar(() =>
              fazer(async () => {
                if (testar) return testar()
                const r = await api.testarChaveOnline(p.id)
                return `Chave aceita (${r.como}${r.modelos ? `: ${r.modelos} modelos` : ''}, ${Math.round(r.ms)} ms).`
              }),
            )
          }
        >
          {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <CircleCheck className="h-4 w-4" />} Testar
        </Button>
        <Button type="button" variant="outline" disabled={ocupado || !p.chave} onClick={() => void fazer(async () => (await api.apagarChaveOnline(chaveDe), 'Chave apagada.'))}>
          <Trash2 className="h-4 w-4" />
        </Button>
        <Button type="button" variant="ghost" onClick={() => abrirNoNavegador(p.site_chaves)}>
          onde pegar a chave
        </Button>
      </form>
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault()
          void fazer(async () => (await api.gravarUrlOnline(p.id, url), url.trim() ? 'URL base gravada.' : 'Voltou para a URL padrão.'))
        }}
      >
        <Field className="min-w-56 flex-1" label="URL base (opcional: proxy, região)">
          <Input value={url} onChange={(e) => setUrl(e.target.value)} placeholder={p.url_padrao} aria-label={`URL base ${p.nome}`} />
        </Field>
        <Button type="submit" variant="outline" disabled={ocupado || url === p.url_base}>
          Gravar URL
        </Button>
      </form>
      {msg && <p className={msg.ok ? 'text-sm text-success' : 'text-sm text-destructive'}>{msg.texto}</p>}
      {dialogo}
    </div>
  )
}

/** As chaves dos provedores (uma por provedor). A chave nunca volta do motor: a tela só vê a máscara. */
function CartaoProvedores() {
  const { data: online } = useOnline()
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">
          <RotuloComAjuda
            titulo="Provedores online"
            paraQueServe="As chaves das APIs externas (Claude, GPT, Grok, Nemotron, Gemini, DeepSeek, MiniMax, GLM, OpenRouter). Com a chave e o consentimento, os modelos desses provedores entram na lista de Modelos e podem ser usados pelo jogo como os locais."
            comoConfigurar="Crie a chave no site do provedor (botão “onde pegar a chave”), cole e grave; “Testar” confere a chave listando os modelos. A URL base só muda para usar um proxy próprio."
            exemplo="Com a chave da Anthropic gravada, “anthropic:claude-sonnet-5-5” aparece para escolher nesta aba."
            atencao="As chaves ficam em dados\online, criptografadas para o seu usuário do Windows; nunca vão para o registro, para a tela (só mascaradas) nem para os programas conectados. Cada pedido é cobrado na sua conta do provedor."
          >
            Provedores online
          </RotuloComAjuda>
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-3">
        {!online ? (
          <p className="text-sm text-muted-foreground">carregando…</p>
        ) : (
          online.provedores.map((p) => <LinhaProvedor key={p.id} p={p} aceito={online.consentimento.aceito} />)
        )}
      </CardContent>
    </Card>
  )
}

// ─── Modelos ─────────────────────────────────────────────────────────────────────────────────────

function CartaoModeloOnline({ m, online, rodar }: { m: Modelo; online?: EstadoOnline; rodar: (f: () => Promise<void>) => Promise<void> }) {
  const qc = useQueryClient()
  const [erro, setErro] = useState('')
  const [ocupado, setOcupado] = useState(false)
  const acao = async (f: () => Promise<void>) => {
    setErro('')
    setOcupado(true)
    try {
      await rodar(f)
      await qc.invalidateQueries({ queryKey: ['estado'] })
      await qc.invalidateQueries({ queryKey: ['config'] })
      await qc.invalidateQueries({ queryKey: ['online'] })
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setOcupado(false)
    }
  }
  const caps = m.capacidades
  return (
    <Card>
      <CardHeader className="pb-2">
        <div className="flex flex-wrap items-start justify-between gap-2">
          <div className="space-y-1">
            <CardTitle className="flex items-center gap-2 text-base">
              {m.nome} {m.padrao && <Badge variant="info">padrão</Badge>}
            </CardTitle>
            <SeloOnline provedor={m.provedor} online={online} />
          </div>
          <Badge variant={m.situacao === 'erro' ? 'destructive' : 'outline'}>{NOME_SITUACAO[m.situacao]}</Badge>
        </div>
      </CardHeader>
      <CardContent className="space-y-3">
        {m.erro && <p className="text-sm text-destructive">{m.erro}</p>}
        <div className="flex flex-wrap gap-1.5">
          {caps &&
            (
              [
                ['texto', caps.texto],
                ['imagem', caps.imagem],
                ['raciocínio', caps.pensamento],
                ['ferramentas', caps.ferramentas],
                ['JSON por esquema', caps.json],
              ] as [string, boolean][]
            )
              .filter(([, v]) => v)
              .map(([n]) => (
                <Badge key={n} variant="outline">
                  {n}
                </Badge>
              ))}
        </div>
        <div className="flex flex-wrap gap-2">
          <Button onClick={() => void acao(() => api.carregar(m.nome))} disabled={ocupado || m.situacao === 'carregando'} title="Confere a chave e o modelo no provedor">
            <CircleCheck className="h-4 w-4" /> Validar
          </Button>
          <Button variant="outline" disabled={ocupado || m.padrao} onClick={() => void acao(() => api.removerOnline(m.nome))} title={m.padrao ? 'É o modelo padrão: escolha outro em Configurações antes de remover' : 'Tira da lista'}>
            <Trash2 className="h-4 w-4" /> Remover
          </Button>
        </div>
        {erro && <p className="text-sm text-destructive">{erro}</p>}
      </CardContent>
    </Card>
  )
}

function Adicionar({ online, rodar, soVisao }: { online: EstadoOnline; rodar: (f: () => Promise<void>) => Promise<void>; soVisao: boolean }) {
  const qc = useQueryClient()
  const comChave = online.provedores.filter((p) => p.chave)
  const [prov, setProv] = useState(comChave[0]?.id ?? online.provedores[0]?.id ?? '')
  const [modelo, setModelo] = useState('')
  const [lista, setLista] = useState<ModeloListadoOnline[] | null>(null)
  const [msg, setMsg] = useState('')
  const [ocupado, setOcupado] = useState(false)
  const p = online.provedores.find((x) => x.id === prov)
  const adicionar = (id: string) =>
    rodar(async () => {
      setMsg('')
      await api.adicionarOnline(id)
      setModelo('')
      await qc.invalidateQueries({ queryKey: ['estado'] })
      await qc.invalidateQueries({ queryKey: ['online'] })
    }).catch((e: unknown) => setMsg(mensagemDeErro(e)))
  const listar = () =>
    rodar(async () => {
      setMsg('')
      setOcupado(true)
      try {
        setLista(await api.modelosDoProvedor(prov, true))
      } finally {
        setOcupado(false)
      }
    }).catch((e: unknown) => setMsg(mensagemDeErro(e)))
  const recomendados = (p?.recomendados ?? []).filter((r) => !soVisao || r.imagem)
  const outros: ModeloListadoOnline[] = (lista ?? []).filter((m) => (!soVisao || m.imagem) && !recomendados.some((r) => r.modelo === m.id))
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-end gap-2">
        <Field className="w-56" label="provedor">
          <SelectField
            value={prov}
            onChange={(v) => {
              setProv(v)
              setLista(null)
            }}
            options={online.provedores.map((x) => ({ value: x.id, label: x.nome, hint: x.chave ? 'com chave' : 'sem chave (grave abaixo)' }))}
            aria-label="Provedor"
          />
        </Field>
        <Field className="min-w-56 flex-1" label="modelo (o nome no provedor)">
          <Input value={modelo} onChange={(e) => setModelo(e.target.value)} placeholder={recomendados[0]?.modelo ?? 'nome do modelo'} aria-label="Nome do modelo no provedor" />
        </Field>
        <Button disabled={!modelo.trim()} onClick={() => void adicionar(`${prov}:${modelo.trim()}`)}>
          <Plus className="h-4 w-4" /> Adicionar
        </Button>
        {p?.lista_modelos && (
          <Button variant="outline" disabled={!p.chave || ocupado} onClick={() => void listar()} title={p.chave ? 'Pede a lista ao provedor' : 'Grave a chave em Provedores, nesta aba, antes'}>
            {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <RefreshCw className="h-4 w-4" />} Listar os do provedor
          </Button>
        )}
      </div>
      {p && !p.chave && <p className="text-xs text-muted-foreground">Sem chave de {p.nome}: grave em Provedores online, nesta aba.</p>}
      {msg && <p className="text-sm text-destructive">{msg}</p>}
      <div className="grid gap-2 md:grid-cols-2">
        {recomendados.map((r) => (
          <OpcaoModelo key={r.id} titulo={r.descricao} sub={`${r.modelo} · ${preco(r.preco_entrada, r.preco_saida)}${contexto(r.contexto)}${r.imagem ? ' · aceita imagem' : ''}`} ja={online.modelos.includes(r.id)} aoAdicionar={() => void adicionar(r.id)} />
        ))}
        {outros.slice(0, 60).map((m) => (
          <OpcaoModelo key={m.id} titulo={m.nome} sub={`${m.id} · ${preco(m.preco[0], m.preco[1])}${contexto(m.contexto)}${m.imagem ? ' · aceita imagem' : ''}`} ja={online.modelos.includes(`${prov}:${m.id}`)} aoAdicionar={() => void adicionar(`${prov}:${m.id}`)} />
        ))}
      </div>
      {outros.length > 60 && <p className="text-xs text-muted-foreground">+{outros.length - 60} outros: digite o nome acima.</p>}
    </div>
  )
}

function OpcaoModelo({ titulo, sub, ja, aoAdicionar }: { titulo: string; sub: ReactNode; ja: boolean; aoAdicionar: () => void }) {
  return (
    <div className="flex items-center justify-between gap-2 rounded-md border border-border px-3 py-2">
      <div className="min-w-0">
        <p className="truncate text-sm font-medium">{titulo}</p>
        <p className="truncate text-xs text-muted-foreground">{sub}</p>
      </div>
      <Button size="sm" variant="outline" disabled={ja} onClick={aoAdicionar}>
        {ja ? 'na lista' : <ListPlus className="h-4 w-4" />}
      </Button>
    </div>
  )
}

/** Os modelos online adicionados e o que dá para adicionar. `soVisao`: só os que aceitam imagem. */
function SecaoOnline({ modelos, soVisao }: { modelos: Modelo[]; soVisao: boolean }) {
  const { data: online } = useOnline()
  const { rodar, pedir, dialogo } = useComConsentimento()
  const aceito = online?.consentimento.aceito ?? false
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="flex flex-wrap items-center gap-2 text-base">
          <Globe className="h-4 w-4" /> Modelos online
          <Badge variant="outline" className="border-warning text-warning">
            <CloudUpload className="h-3 w-3" /> dados saem do computador
          </Badge>
        </CardTitle>
        <p className="text-sm text-muted-foreground">
          Modelos que rodam nas APIs da Anthropic, OpenAI, xAI, NVIDIA, Google, DeepSeek, MiniMax, Z.ai e OpenRouter, pela sua chave. Funcionam como os locais (conversa,
          imagens, JSON, ferramentas), mas cada pedido sai pela internet e é cobrado pelo provedor.
        </p>
      </CardHeader>
      <CardContent className="space-y-4">
        {!online ? (
          <p className="text-sm text-muted-foreground">carregando…</p>
        ) : !aceito ? (
          <div className="flex flex-wrap items-center gap-3">
            <p className="text-sm">Bloqueados até você aceitar o envio de dados para fora.</p>
            <Button onClick={pedir}>Ler e decidir</Button>
          </div>
        ) : (
          <>
            {modelos.length > 0 && (
              <div className="grid gap-4 xl:grid-cols-2">
                {modelos.map((m) => (
                  <CartaoModeloOnline key={m.nome} m={m} online={online} rodar={rodar} />
                ))}
              </div>
            )}
            {soVisao && !modelos.length && <p className="text-sm text-muted-foreground">Nenhum dos modelos online da sua lista aceita imagem.</p>}
            <Adicionar online={online} rodar={rodar} soVisao={soVisao} />
          </>
        )}
      </CardContent>
      {dialogo}
    </Card>
  )
}

/** Os provedores de voz, com a chave e o preço conferido. */
function OnlineVoz() {
  const qc = useQueryClient()
  const { data, error } = useVoz()
  if (error) return <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>
  if (!data) return <p className="text-sm text-muted-foreground">carregando…</p>
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">Voz</CardTitle>
        <p className="text-sm text-muted-foreground">
          O texto de cada fala vai para o provedor, que cobra na sua conta. Preços conferidos em {data.tabela_de.split('-').reverse().join('/')}.
        </p>
      </CardHeader>
      <CardContent className="space-y-3">
        <div className="grid gap-3 xl:grid-cols-2">
          {data.modelos
            .filter((m) => m.online)
            .map((m) => (
              <div key={m.nome} className="space-y-1 rounded-md border border-border p-3">
                <p className="flex flex-wrap items-center gap-2 text-sm font-medium">
                  {m.nome}
                  <Badge variant={m.pronto ? 'default' : 'outline'}>{m.pronto ? 'pronto' : 'não está pronto'}</Badge>
                  {m.emocoes && <Badge variant="outline">interpreta emoções</Badge>}
                </p>
                <p className="text-sm text-muted-foreground">{m.descricao}</p>
                {m.motivo && <p className="text-xs text-warning">{m.motivo}</p>}
              </div>
            ))}
        </div>
        {data.provedores.map((p) => (
          <div key={p.id} className="space-y-1">
            <LinhaProvedor
              p={p}
              chaveDe={p.chave_de}
              aceito={data.aceito}
              testar={async () => {
                const r = await api.testarChaveOnline(p.id)
                await qc.invalidateQueries({ queryKey: ['voz'] })
                return `Chave aceita: ${r.modelos} vozes em português do Brasil ou da sua conta.`
              }}
            />
            <p className="px-3 text-xs text-muted-foreground">{p.aviso}</p>
          </div>
        ))}
      </CardContent>
    </Card>
  )
}

function Online3d() {
  const { data, error } = useQuery({ queryKey: ['3d'], queryFn: api.tresd })
  if (error) return <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>
  if (!data) return <p className="text-sm text-muted-foreground">carregando…</p>
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">Provedores 3D</CardTitle>
        <p className="text-sm text-muted-foreground">Cada modelo 3D é cobrado na sua conta. As chaves ficam criptografadas para o seu usuário do Windows.</p>
      </CardHeader>
      <CardContent className="space-y-3">
        {data.provedores.map((p) => (
          <LinhaProvedor
            key={p.id}
            p={p}
            aceito={data.aceito}
            testar={async () => {
              const { saldo } = await api.saldo3d(p.id)
              return `Chave aceita. Saldo: ${textoCusto(saldo)}.`
            }}
          />
        ))}
      </CardContent>
    </Card>
  )
}

const SEM_PROVEDOR: Partial<Record<Aba, string>> = {
  audicao: 'Nenhum provedor online de audição neste motor: a fala vira texto só neste computador.',
  imagem: 'Nenhum provedor online de imagem neste motor: as imagens são feitas só neste computador.',
  video: 'Nenhum provedor online de vídeo neste motor: os vídeos são feitos só neste computador.',
  animacao: 'Nenhum provedor online de animação neste motor: o movimento é tirado do vídeo só neste computador.',
}

/** A parte "Online" da tela Modelos, na aba da função. Sem o aceite, ele vem primeiro. */
export function AbaOnline({ modelos, aba }: { modelos: Modelo[]; aba: Aba }) {
  const { data: online } = useOnline()
  const vazio = SEM_PROVEDOR[aba]
  if (vazio) return <p className="text-sm text-muted-foreground">{vazio}</p>
  if (!online) return <p className="text-sm text-muted-foreground">carregando…</p>
  const soVisao = aba === 'visao'
  const conteudo =
    aba === 'audio' ? (
      <>
        <OnlineVoz />
        <p className="text-sm text-muted-foreground">Música e efeitos sonoros não têm provedor online neste motor: são feitos só neste computador.</p>
      </>
    ) : aba === '3d' ? (
      <Online3d />
    ) : (
      <>
        <SecaoOnline modelos={soVisao ? modelos.filter((m) => m.capacidades?.imagem) : modelos} soVisao={soVisao} />
        <CartaoProvedores />
      </>
    )
  return online.consentimento.aceito ? (
    <>
      {conteudo}
      <CartaoConsentimento />
    </>
  ) : (
    <>
      <CartaoConsentimento />
      {conteudo}
    </>
  )
}
