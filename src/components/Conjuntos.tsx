// "Preencher com uma sugestão": texto, transcrição e voz de uma vez, com a SOMA e a conta da memória livre de agora. Só
// preenche os padrões (`Padroes.tsx`), depois de mostrar o que muda. E a reserva de memória do jogo, que entra na conta.
import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Wand2 } from 'lucide-react'
import { Button, Card, CardContent, CardHeader, CardTitle, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Field, Input, SelectField, cn } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import { useConfig, useEstado, usePadroes, useVoz } from '@/api/consultas'
import type { Conjunto, LadoDaConta, ParteConjunto, ReservaMemoria } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { useComConsentimento } from '@/components/useComConsentimento'
import { bytes } from '@/lib/formato'

const FUNCAO = { texto: 'Texto', transcricao: 'Transcrição', voz: 'Voz' }

function memoria(p: ParteConjunto): string {
  if (p.online) return 'online: não usa memória daqui'
  return `${p.vram > 0 ? `${bytes(p.vram)} de VRAM + ` : ''}${bytes(p.ram)} de RAM${p.medido ? '' : ' (estimado)'}`
}

function Linha({ nome, l, usa }: { nome: string; l: LadoDaConta; usa: number }) {
  return (
    <p className={usa > l.sobra ? 'text-destructive' : undefined}>
      {nome}: livre agora {bytes(l.livre)}
      {l.do_motor > 0 && ` + ${bytes(l.do_motor)} já do motor`} − margem {bytes(l.margem)} − jogo {bytes(l.jogo)} = <b>{bytes(l.sobra)}</b>; a sugestão usa <b>{bytes(usa)}</b>
    </p>
  )
}

function Cartao({ c, marcado, aoMarcar }: { c: Conjunto; marcado: boolean; aoMarcar: () => void }) {
  const falta = c.partes.filter((p) => p.falta)
  const soCommit = !c.cabe && c.vram <= c.conta.vram.sobra && c.ram <= c.conta.ram.sobra
  return (
    <div className={cn('flex flex-col gap-3 rounded-md border p-3', marcado ? 'border-primary' : 'border-border')}>
      <div>
        <p className="text-sm font-medium">{c.nome}</p>
        <p className="text-xs text-muted-foreground">{c.para}</p>
      </div>
      <ul className="space-y-1.5 text-sm">
        {c.partes.map((p) => (
          <li key={p.funcao}>
            {FUNCAO[p.funcao]}: {p.modelo}
            <span className="block text-xs text-muted-foreground">{memoria(p)}</span>
          </li>
        ))}
      </ul>
      <div className="mt-auto space-y-2">
        <div className="space-y-1 text-xs text-muted-foreground">
          <Linha nome="VRAM" l={c.conta.vram} usa={c.vram} />
          <Linha nome="RAM" l={c.conta.ram} usa={c.ram} />
        </div>
        {c.cabe ? <p className="text-xs text-success">Cabe agora.</p> : <p className="text-xs text-destructive">Não cabe com a memória livre de agora.</p>}
        {soCommit && <p className="text-xs text-destructive">O limite de memória do Windows (RAM + arquivo de paginação) só deixa {bytes(c.conta.commit)}.</p>}
        {c.nota && <p className="text-xs text-warning">{c.nota}</p>}
        {c.tabela_no_disco && <p className="text-xs text-muted-foreground">Para economizar RAM, a tabela por camada do Gemma fica no disco.</p>}
        {falta.length > 0 && <p className="text-xs text-warning">Falta baixar: {falta.map((p) => p.modelo).join(', ')} (tela Modelos).</p>}
        <Button size="sm" variant={marcado ? 'default' : 'outline'} aria-pressed={marcado} disabled={falta.some((p) => p.funcao === 'texto')} onClick={aoMarcar}>
          {marcado ? 'Escolhida' : 'Escolher'}
        </Button>
      </div>
    </div>
  )
}

const CAMPOS = [
  ['jogo_vram_mb', 'VRAM do jogo (GB)'],
  ['jogo_ram_mb', 'RAM do jogo (GB)'],
  ['margem_vram_mb', 'margem de VRAM (GB)'],
  ['margem_ram_mb', 'margem de RAM (GB)'],
] as const

function Reserva({ atual, aoErrar }: { atual: ReservaMemoria; aoErrar: (e: string) => void }) {
  const qc = useQueryClient()
  const [gb, setGb] = useState(() => CAMPOS.map(([k]) => String(atual[k] / 1024).replace('.', ',')))
  const [jogos, setJogos] = useState(atual.jogos.join(', '))
  const mb = gb.map((t) => (t.trim() === '' ? NaN : Math.round(Number(t.replace(',', '.')) * 1024)))
  const gravar = async () => {
    aoErrar('')
    try {
      await api.gravarReservaDeMemoria({
        jogo_vram_mb: mb[0],
        jogo_ram_mb: mb[1],
        margem_vram_mb: mb[2],
        margem_ram_mb: mb[3],
        jogos: jogos
          .split(',')
          .map((j) => j.trim())
          .filter(Boolean),
      })
      await Promise.all([['config'], ['conjuntos'], ['estado']].map((queryKey) => qc.invalidateQueries({ queryKey })))
    } catch (e) {
      aoErrar(mensagemDeErro(e))
    }
  }
  return (
    <div className="space-y-3">
      <RotuloComAjuda
        titulo="Memória guardada para o jogo"
        paraQueServe="A conta parte da memória livre de verdade na hora de carregar. Dela saem a margem de segurança e, se o jogo ainda não estiver aberto, o que ele vai usar."
        comoConfigurar="Com o jogo aberto, veja no Gerenciador de Tarefas quanto ele usa e ponha um pouco mais. Nos executáveis, liste os que dizem que o jogo está aberto."
        exemplo="10 GB de RAM livres, menos 1,5 de margem e 2,5 do jogo: sobram 6 GB para os três modelos somados."
        atencao="Se o executável do jogo não estiver na lista, a reserva é descontada mesmo com ele aberto."
      >
        quanto deixar livre
      </RotuloComAjuda>
      <div className="flex flex-wrap items-end gap-3">
        {CAMPOS.map(([k, rotulo], i) => (
          <Field key={k} label={rotulo} className="w-40">
            <Input value={gb[i]} inputMode="decimal" onChange={(e) => setGb(gb.map((x, j) => (j === i ? e.target.value : x)))} aria-label={rotulo} />
          </Field>
        ))}
        <Field label="executáveis dos jogos, separados por vírgula" className="min-w-64 flex-1">
          <Input value={jogos} onChange={(e) => setJogos(e.target.value)} aria-label="Executáveis dos jogos" />
        </Field>
        <Button variant="outline" disabled={!mb.every((x) => x >= 0)} onClick={() => void gravar()}>
          Gravar
        </Button>
      </div>
    </div>
  )
}

/** Quanta memória o motor deixa livre. Não escolhe modelo: só entra na conta do que cabe. */
export function CartaoMemoriaDoJogo() {
  const { data: config } = useConfig()
  const [erro, setErro] = useState('')
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">Memória guardada para o jogo</CardTitle>
        <p className="text-sm text-muted-foreground">Não escolhe modelo: diz quanto deixar livre ao calcular o que cabe, nas sugestões e nos níveis de memória.</p>
      </CardHeader>
      <CardContent className="space-y-3">
        {config && <Reserva key={JSON.stringify(config.memoria)} atual={config.memoria} aoErrar={setErro} />}
        {erro && <p className="text-sm text-destructive">{erro}</p>}
      </CardContent>
    </Card>
  )
}

/** O que a sugestão troca nos padrões de agora. */
function Mudancas({ c }: { c: Conjunto }) {
  const { data: padroes } = usePadroes()
  if (!padroes) return null
  const linhas = c.partes.flatMap((p) => {
    const atual = padroes.find((x) => x.funcao === p.funcao)
    return atual && atual.modelo !== p.principal ? [{ funcao: FUNCAO[p.funcao], de: atual.modelo || 'automático', para: p.modelo || 'sem modelo', reserva: atual.reserva !== '' && atual.reserva === p.principal }] : []
  })
  return (
    <div className="rounded-md border border-border p-3 text-sm" aria-label="O que muda">
      {linhas.length === 0 ? (
        <p>{c.ativo ? 'Nada muda: os seus padrões já são estes.' : 'Os modelos já são estes. Muda só como o de texto ocupa a memória.'}</p>
      ) : (
        <ul className="space-y-1">
          {linhas.map((l) => (
            <li key={l.funcao}>
              {l.funcao}: <span className="text-muted-foreground">{l.de}</span> → <b>{l.para}</b>
              {l.reserva && <span className="text-muted-foreground"> (era a reserva, que fica vazia)</span>}
            </li>
          ))}
        </ul>
      )}
      <p className="mt-2 text-xs text-muted-foreground">As outras reservas, a personagem e os modelos 3D ficam como estão. As conversas abertas continuam com o modelo delas.</p>
    </div>
  )
}

export function Sugestao() {
  const [aberta, setAberta] = useState(false)
  return (
    <>
      <Button variant="outline" size="sm" onClick={() => setAberta(true)}>
        <Wand2 className="h-4 w-4" /> Preencher com uma sugestão
      </Button>
      {aberta && <JanelaSugestao aoFechar={() => setAberta(false)} />}
    </>
  )
}

function JanelaSugestao({ aoFechar }: { aoFechar: () => void }) {
  const qc = useQueryClient()
  const { data: vozes } = useVoz()
  const { data: estado } = useEstado()
  const [texto, setTexto] = useState('')
  const [voz, setVoz] = useState('')
  const [id, setId] = useState('')
  const escolha = { texto, voz }
  const { data, error } = useQuery({ queryKey: ['conjuntos', texto, voz], queryFn: () => api.conjuntos(escolha), refetchInterval: 10_000 })
  const { rodar, dialogo } = useComConsentimento()
  const [erro, setErro] = useState('')
  const escolhida = data?.find((c) => c.id === id)
  const usar = async () => {
    setErro('')
    try {
      await rodar(async () => {
        await api.usarConjunto(id, escolha)
        await Promise.all([['conjuntos'], ['padroes'], ['config'], ['estado'], ['voz']].map((queryKey) => qc.invalidateQueries({ queryKey })))
        aoFechar()
      })
    } catch (e) {
      setErro(mensagemDeErro(e))
    }
  }
  const jogo = data?.[0]?.conta.jogo_aberto
  return (
    <Dialog open onOpenChange={(a) => !a && aoFechar()}>
      <DialogContent className="max-h-[90vh] max-w-5xl overflow-y-auto">
        <DialogHeader>
          <DialogTitle>Preencher os padrões com uma sugestão</DialogTitle>
          <DialogDescription>
            Combinações de texto, transcrição e voz pensadas para rodar junto do jogo. Nada muda antes de você confirmar, e depois dá para trocar cada um.
          </DialogDescription>
        </DialogHeader>
        <div className="grid gap-3 md:grid-cols-2">
          <Field label="texto">
            <SelectField
              className="w-full"
              value={texto}
              onChange={setTexto}
              emptyOption="manter o online, se já uso um"
              options={[
                { value: 'local', label: 'neste computador' },
                ...(estado?.modelos ?? []).filter((m) => m.online).map((m) => ({ value: m.nome, label: m.nome, group: 'Online (os dados saem daqui)' })),
              ]}
              aria-label="Texto da sugestão"
            />
          </Field>
          <Field label="voz">
            <SelectField
              className="w-full"
              value={voz}
              onChange={setVoz}
              emptyOption="manter a online, se já uso uma"
              options={[
                { value: 'local', label: 'neste computador' },
                ...(vozes?.modelos ?? []).filter((m) => m.online).map((m) => ({ value: m.nome, label: m.nome, hint: m.pronto ? undefined : m.motivo, group: 'Online (os dados saem daqui)' })),
              ]}
              aria-label="Voz da sugestão"
            />
          </Field>
        </div>
        {data && <p className="text-sm text-muted-foreground">{jogo ? `Jogo aberto (${jogo}): o uso dele já saiu da memória livre.` : 'Nenhum jogo aberto: a memória guardada para ele é descontada.'}</p>}
        <div className="grid gap-3 lg:grid-cols-3">
          {data?.map((c) => (
            <Cartao key={c.id} c={c} marcado={c.id === id} aoMarcar={() => setId(c.id)} />
          ))}
        </div>
        {escolhida && <Mudancas c={escolhida} />}
        {(erro || error) && <p className="text-sm text-destructive">{erro || mensagemDeErro(error)}</p>}
        <DialogFooter>
          <Button variant="outline" onClick={aoFechar}>
            Cancelar
          </Button>
          <Button disabled={!escolhida} onClick={() => void usar()}>
            Preencher
          </Button>
        </DialogFooter>
        {dialogo}
      </DialogContent>
    </Dialog>
  )
}
