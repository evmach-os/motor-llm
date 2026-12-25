// As vozes salvas: criar, mudar, ouvir, escolher a padrão e guardar as gravações de referência (várias por emoção).
import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { FolderOpen, Loader2, Pencil, Plus, Search, Trash2, Upload } from 'lucide-react'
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
  Field,
  FieldGrid,
  Input,
  SelectField,
} from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { EstadoVoz, ProvedorVoz, RascunhoVoz, VozListada, VozSalva } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { ImportarGravacoes } from '@/components/voz/ImportarGravacoes'
import { CamposPerfil } from '@/components/voz/Perfil'
import { Referencias } from '@/components/voz/Referencias'
import { Tomadas } from '@/components/voz/Tomadas'
import { useComConsentimento } from '@/components/useComConsentimento'

const NOVA: RascunhoVoz = { id: '', nome: '', idioma: 'pt-BR', modelo: '', genero: null, faixa: null, online: {} }

/** A voz num provedor: da lista conhecida, da conta (buscando) ou colando o id. */
function VozNoProvedor({ p, idioma, valor, aoMudar }: { p: ProvedorVoz; idioma: string; valor: string; aoMudar: (v: string) => void }) {
  const [daConta, setDaConta] = useState<VozListada[] | null>(null)
  const [buscando, setBuscando] = useState(false)
  const [erro, setErro] = useState('')
  const { rodar, dialogo } = useComConsentimento()
  const buscar = async () => {
    setErro('')
    setBuscando(true)
    try {
      await rodar(async () => setDaConta(await api.vozesDoProvedor(p.id, idioma)))
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setBuscando(false)
    }
  }
  const lista = daConta ?? p.vozes
  return (
    <div className="space-y-2 rounded-md border border-border p-3">
      <p className="text-sm font-medium">{p.nome}</p>
      <div className="flex flex-wrap items-end gap-2">
        {lista.length > 0 && (
          <Field label="escolher" className="min-w-48 flex-1">
            <SelectField
              className="w-full"
              value={lista.some((v) => v.id === valor) ? valor : ''}
              onChange={aoMudar}
              emptyOption="(nenhuma)"
              options={lista.map((v) => ({ value: v.id, label: v.nome, hint: v.descricao }))}
              aria-label={`Voz na ${p.nome}`}
            />
          </Field>
        )}
        <Field label="id da voz" className="min-w-48 flex-1">
          <Input value={valor} onChange={(e) => aoMudar(e.target.value.trim())} placeholder="cole o id" aria-label={`Id da voz na ${p.nome}`} />
        </Field>
        <Button type="button" variant="outline" disabled={buscando || !p.chave} title={p.chave ? 'Lista as vozes da sua conta (não gera áudio)' : 'Grave a chave na aba Online'} onClick={() => void buscar()}>
          {buscando ? <Loader2 className="h-4 w-4 animate-spin" /> : <Search className="h-4 w-4" />} Buscar na conta
        </Button>
      </div>
      {daConta?.length === 0 && <p className="text-xs text-muted-foreground">O provedor não listou nenhuma voz para {idioma}.</p>}
      {erro && <p className="text-sm text-destructive">{erro}</p>}
      {dialogo}
    </div>
  )
}

function Editor({ inicial, estado, aoFechar }: { inicial: RascunhoVoz; estado: EstadoVoz; aoFechar: () => void }) {
  const qc = useQueryClient()
  const [v, setV] = useState(inicial)
  const [erro, setErro] = useState('')
  const gravar = async () => {
    setErro('')
    try {
      await api.gravarVoz(v)
      await Promise.all([['voz'], ['padroes']].map((queryKey) => qc.invalidateQueries({ queryKey })))
      aoFechar()
    } catch (e) {
      setErro(mensagemDeErro(e))
    }
  }
  return (
    <Dialog open onOpenChange={(a) => !a && aoFechar()}>
      <DialogContent className="max-h-[85vh] max-w-3xl overflow-y-auto">
        <DialogHeader>
          <DialogTitle>{v.id ? `Mudar ${inicial.nome}` : 'Nova voz'}</DialogTitle>
          <DialogDescription>
            Uma voz é a mesma personagem em todo lugar. Diga qual é a voz dela em cada provedor que você usa: a reserva só fala se a personagem existir lá.
          </DialogDescription>
        </DialogHeader>
        <FieldGrid columns={2}>
          <Field label="nome">
            <Input value={v.nome} maxLength={60} onChange={(e) => setV({ ...v, nome: e.target.value })} placeholder="ex.: Lucy" aria-label="Nome da voz" />
          </Field>
          <Field label="idioma e sotaque">
            <Input value={v.idioma} onChange={(e) => setV({ ...v, idioma: e.target.value })} placeholder="pt-BR" aria-label="Idioma" />
          </Field>
          <CamposPerfil valor={v} aoMudar={({ genero, faixa }) => setV({ ...v, genero, faixa })} />
          <Field
            wide
            label={
              <RotuloComAjuda
                titulo="Modelo da voz"
                paraQueServe="O modelo para o qual a voz foi criada. É ele que fala quando não há um modelo de voz padrão."
                comoConfigurar="Escolha o modelo em que você testou a voz. Pode ficar vazio."
                exemplo="Uma voz feita na Azure com o modelo azure:MAI-Voice-2.1-Flash."
              >
                modelo
              </RotuloComAjuda>
            }
          >
            <SelectField className="w-full" value={v.modelo} onChange={(m) => setV({ ...v, modelo: m })} emptyOption="(nenhum: usa o padrão)" options={estado.modelos.map((m) => ({ value: m.nome, label: m.nome, hint: m.descricao }))} aria-label="Modelo da voz" />
          </Field>
        </FieldGrid>
        {estado.provedores.map((p) => (
          <VozNoProvedor key={p.id} p={p} idioma={v.idioma} valor={v.online[p.id] ?? ''} aoMudar={(x) => setV({ ...v, online: { ...v.online, [p.id]: x } })} />
        ))}
        {erro && <p className="text-sm text-destructive">{erro}</p>}
        <DialogFooter>
          <Button variant="outline" onClick={aoFechar}>
            Cancelar
          </Button>
          <Button disabled={v.nome.trim() === ''} onClick={() => void gravar()}>
            Gravar
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function CartaoVoz({ v, estado }: { v: VozSalva; estado: EstadoVoz }) {
  const qc = useQueryClient()
  const [janela, setJanela] = useState<'' | 'editar' | 'importar' | 'apagar'>('')
  const [erro, setErro] = useState('')
  const fazer = async (f: () => Promise<unknown>) => {
    setErro('')
    try {
      await f()
      await Promise.all([['voz'], ['padroes']].map((queryKey) => qc.invalidateQueries({ queryKey })))
    } catch (e) {
      setErro(mensagemDeErro(e))
    }
  }
  const referencias = estado.emocoes.flatMap((e) => (v.referencias[e] ?? []).map((r) => ({ ...r, emocao: e })))
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="flex flex-wrap items-center gap-2 text-base">
          {v.nome} {v.padrao && <Badge variant="info">padrão</Badge>}
          <span className="text-xs font-normal text-muted-foreground">{[v.idioma, v.genero, v.faixa].filter(Boolean).join(' · ')}</span>
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-3">
        <div className="flex flex-wrap gap-1.5">
          {estado.provedores
            .filter((p) => v.online[p.id])
            .map((p) => (
              <Badge key={p.id} variant="outline" title={v.online[p.id]}>
                {p.nome}
              </Badge>
            ))}
          {Object.keys(v.online).length === 0 && referencias.length === 0 && <p className="text-sm text-warning">Ainda não fala em nenhum modelo: diga a voz dela num provedor ou importe um áudio de referência.</p>}
        </div>
        {(referencias.length > 0 || Object.keys(v.online).length > 0) && <Tomadas voz={v} estado={estado} />}
        <Referencias v={v} estado={estado} />
        {erro && <p className="text-sm text-destructive">{erro}</p>}
        <div className="flex flex-wrap gap-2">
          <Button variant="outline" size="sm" onClick={() => setJanela('editar')}>
            <Pencil className="h-4 w-4" /> Mudar
          </Button>
          <Button variant="outline" size="sm" onClick={() => setJanela('importar')}>
            <Upload className="h-4 w-4" /> Importar gravações
          </Button>
          <Button variant="outline" size="sm" onClick={() => setJanela('apagar')}>
            <Trash2 className="h-4 w-4" /> Apagar
          </Button>
        </div>
      </CardContent>
      {janela === 'editar' && <Editor inicial={{ id: v.id, nome: v.nome, idioma: v.idioma, modelo: v.modelo, genero: v.genero, faixa: v.faixa, online: v.online }} estado={estado} aoFechar={() => setJanela('')} />}
      {janela === 'importar' && <ImportarGravacoes estado={estado} voz={v.id} pasta="" aoFechar={() => setJanela('')} />}
      <Dialog open={janela === 'apagar'} onOpenChange={(a) => !a && setJanela('')}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Apagar a voz {v.nome}?</DialogTitle>
            <DialogDescription>Apaga a voz e os áudios de referência deste computador. O que estiver no provedor continua lá.</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setJanela('')}>
              Manter
            </Button>
            <Button
              variant="destructive"
              onClick={() => {
                setJanela('')
                void fazer(() => api.apagarVoz(v.id))
              }}
            >
              Apagar
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </Card>
  )
}

export function Vozes({ estado }: { estado: EstadoVoz }) {
  const [criando, setCriando] = useState(false)
  /** a importação aberta: a voz de destino e a pasta de onde vem, se há */
  const [importando, setImportando] = useState<{ voz: string; pasta: string } | null>(null)
  const [erro, setErro] = useState('')
  return (
    <section className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-lg font-semibold">Vozes</h2>
        <div className="flex flex-wrap gap-2">
          <Button
            variant="outline"
            onClick={() => {
              setErro('')
              api.abrirPastaDasVozes().catch((e: unknown) => setErro(mensagemDeErro(e)))
            }}
          >
            <FolderOpen className="h-4 w-4" /> Abrir pasta das vozes
          </Button>
          <Button variant="outline" onClick={() => setImportando({ voz: '', pasta: '' })}>
            <Upload className="h-4 w-4" /> Importar gravações
          </Button>
          <Button onClick={() => setCriando(true)}>
            <Plus className="h-4 w-4" /> Nova voz
          </Button>
        </div>
      </div>
      {erro && <p className="text-sm text-destructive">{erro}</p>}
      {estado.pendentes.map((p) => (
        <div key={p.pasta} className="flex flex-wrap items-center gap-3 rounded-md border border-border bg-card p-3 text-sm">
          <span className="min-w-0 flex-1">
            Na pasta das vozes: {estado.vozes.find((v) => v.id === p.voz)?.nome ?? p.pasta}, com {p.arquivos} {p.arquivos === 1 ? 'arquivo novo' : 'arquivos novos'}.
          </span>
          <Button variant="outline" size="sm" onClick={() => setImportando({ voz: p.voz, pasta: p.pasta })}>
            Importar
          </Button>
        </div>
      ))}
      {estado.vozes.length === 0 ? (
        <p className="text-sm text-muted-foreground">Nenhuma voz ainda, e o programa não traz nenhuma. Crie a primeira ou importe gravações: ela vira a padrão. Você também pode pôr os áudios numa pasta com o nome da voz, em “Abrir pasta das vozes”.</p>
      ) : (
        <div className="grid gap-4 xl:grid-cols-2">
          {estado.vozes.map((v) => (
            <CartaoVoz key={v.id} v={v} estado={estado} />
          ))}
        </div>
      )}
      {criando && <Editor inicial={NOVA} estado={estado} aoFechar={() => setCriando(false)} />}
      {importando && <ImportarGravacoes estado={estado} voz={importando.voz} pasta={importando.pasta} aoFechar={() => setImportando(null)} />}
    </section>
  )
}
