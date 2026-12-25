// Ajustes manuais de uma tarefa (somar, travar, forçar, proibir, limitar a exploração) e as sugestões do motor. Os ajustes
// ficam à parte das experiências: "voltar ao aprendido" devolve o valor de antes.
import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Check, Lightbulb, Undo2, X } from 'lucide-react'
import { Badge, Button, Card, CardContent, Field, Input, SelectField } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { AjustesTarefa, ColunaMatriz, TipoAjuste } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { AJUDA_AJUSTES, AJUDA_SUGESTOES } from './ajudas'
import { comSinal, dataHora } from './formato'
import { SeloAjuste } from './SeloAjuste'

const TIPOS: { value: TipoAjuste; label: string; hint: string }[] = [
  { value: 'somar', label: 'somar', hint: 'soma um valor à nota; o aprendizado continua por baixo' },
  { value: 'travar', label: 'travar', hint: 'a nota passa a ser este valor, sempre' },
  { value: 'forcar', label: 'forçar', hint: 'escolhida sempre que for uma das opções' },
  { value: 'proibir', label: 'proibir', hint: 'nunca escolhida' },
]

/** "−1,5" → −1.5; vazio ou inválido → null. */
function lerNumero(t: string): number | null {
  const n = Number(t.trim().replace('−', '-').replace(',', '.'))
  return t.trim() !== '' && Number.isFinite(n) ? n : null
}

function LinhaOpcao({ o, ajustes, aoMudar }: { o: ColunaMatriz; ajustes: AjustesTarefa; aoMudar: (tipo: TipoAjuste | null, valor?: number) => Promise<void> }) {
  const atual = ajustes.opcoes[o.nome]
  const [tipo, setTipo] = useState<TipoAjuste | ''>(atual?.tipo ?? '')
  const [valor, setValor] = useState(atual && (atual.tipo === 'somar' || atual.tipo === 'travar') ? String(atual.valor).replace('.', ',') : '')
  const comValor = tipo === 'somar' || tipo === 'travar'
  const n = lerNumero(valor)
  return (
    <div className="flex flex-wrap items-end gap-3 border-t border-border/60 py-2">
      <div className="min-w-40 flex-1">
        <code className="font-mono text-sm">{o.nome}</code>
        <p className="text-xs text-muted-foreground">
          escolhida {o.vezes}×{o.recompensa_media !== null && ` · recompensa média ${comSinal(o.recompensa_media)}`}
        </p>
        <SeloAjuste opcao={o.nome} ajustes={ajustes} />
        {atual && (
          <span className="ml-1 text-xs text-muted-foreground">
            {atual.origem === 'sugestao' ? 'veio de uma sugestão' : 'feito por você'} em {dataHora(atual.instante_ms)}
          </span>
        )}
      </div>
      <Field label="ajuste" className="w-40">
        <SelectField value={tipo} onChange={(v) => setTipo(v as TipoAjuste | '')} emptyOption="nenhum" options={TIPOS} aria-label={`Ajuste de ${o.nome}`} />
      </Field>
      {comValor && (
        <Field label="valor (−6 a +6)" className="w-32">
          <Input value={valor} onChange={(e) => setValor(e.target.value)} inputMode="decimal" placeholder="ex.: −1,5" aria-label={`Valor do ajuste de ${o.nome}`} />
        </Field>
      )}
      <Button disabled={tipo === '' || (comValor && n === null)} onClick={() => void aoMudar(tipo || null, comValor ? (n ?? 0) : undefined)}>
        Aplicar
      </Button>
      <Button variant="outline" disabled={!atual} title="Tira o ajuste: volta o valor aprendido" onClick={() => void aoMudar(null).then(() => (setTipo(''), setValor('')))}>
        <Undo2 className="h-4 w-4" /> Voltar ao aprendido
      </Button>
    </div>
  )
}

export function Ajustes({ modelo, tarefa, ajustes }: { modelo: string; tarefa: string; ajustes: AjustesTarefa }) {
  const qc = useQueryClient()
  const { data: m } = useQuery({ queryKey: ['aprendizado', 'matriz', modelo, tarefa], queryFn: () => api.aprendizadoMatriz(modelo, tarefa) })
  const [erro, setErro] = useState('')
  const [teto, setTeto] = useState(ajustes.exploracao_max === null ? '' : String(Math.round(ajustes.exploracao_max * 100)))
  const fazer = async (f: () => Promise<unknown>) => {
    setErro('')
    try {
      await f()
      await qc.invalidateQueries({ queryKey: ['aprendizado'] })
    } catch (e) {
      setErro(mensagemDeErro(e))
    }
  }
  const n = lerNumero(teto)
  // uma opção ajustada continua na lista mesmo que as experiências tenham sido zeradas
  const nomes = new Set(m?.opcoes.map((o) => o.nome))
  const opcoes: ColunaMatriz[] = [...(m?.opcoes ?? []), ...Object.keys(ajustes.opcoes).filter((o) => !nomes.has(o)).map((nome) => ({ nome, vezes: 0, recompensa_media: null }))]
  return (
    <div className="space-y-3">
      <p className="text-sm text-muted-foreground">
        <RotuloComAjuda {...AJUDA_AJUSTES}>Mudam as decisões do motor na hora</RotuloComAjuda>, por cima do que ele aprendeu, em qualquer situação desta tarefa. As experiências não são tocadas, e um
        ponto de restauração é criado antes da primeira mudança.
      </p>
      {erro && <p className="text-sm text-destructive">{erro}</p>}
      {!m && <p className="text-sm text-muted-foreground">carregando…</p>}
      {opcoes.map((o) => (
        <LinhaOpcao
          // o ajuste novo (de uma sugestão, de um ponto) refaz o formulário da linha
          key={`${o.nome}:${ajustes.opcoes[o.nome]?.instante_ms ?? 0}`}
          o={o}
          ajustes={ajustes}
          aoMudar={(tipo, valor) => fazer(() => api.ajustarAprendizado({ modelo, tarefa, opcao: o.nome, tipo, valor }))}
        />
      ))}
      <div className="flex flex-wrap items-end gap-3 border-t border-border/60 pt-3">
        <Field label="limite da exploração (%)" className="w-48">
          <Input value={teto} onChange={(e) => setTeto(e.target.value)} inputMode="numeric" placeholder="sem limite" aria-label="Limite da exploração" />
        </Field>
        <Button disabled={n === null || n < 0 || n > 100} onClick={() => void fazer(() => api.ajustarAprendizado({ modelo, tarefa, opcao: '', tipo: null, valor: (n ?? 0) / 100 }))}>
          Aplicar
        </Button>
        <Button variant="outline" disabled={ajustes.exploracao_max === null} onClick={() => void fazer(() => api.ajustarAprendizado({ modelo, tarefa, opcao: '', tipo: null })).then(() => setTeto(''))}>
          <Undo2 className="h-4 w-4" /> Sem limite
        </Button>
        <p className="text-xs text-muted-foreground">O programa pede o modo (automática, treino, desligada); isto só corta a chance máxima.</p>
      </div>
    </div>
  )
}

export function Sugestoes({ modelo, tarefa }: { modelo: string; tarefa: string }) {
  const qc = useQueryClient()
  const { data, error } = useQuery({ queryKey: ['aprendizado', 'sugestoes', modelo, tarefa], queryFn: () => api.aprendizadoSugestoes(modelo, tarefa), refetchInterval: 15_000 })
  const [msg, setMsg] = useState<{ ok: boolean; texto: string } | null>(null)
  const decidir = async (id: string, aceitar: boolean) => {
    setMsg(null)
    try {
      await api.decidirSugestao({ modelo, tarefa, id, aceitar })
      setMsg({ ok: true, texto: aceitar ? 'Aplicada como ajuste manual. Para desfazer: aba Ajustes, “voltar ao aprendido”.' : 'Recusada: só volta com pelo menos 20 experiências novas sobre isso.' })
      await qc.invalidateQueries({ queryKey: ['aprendizado'] })
    } catch (e) {
      setMsg({ ok: false, texto: mensagemDeErro(e) })
    }
  }
  return (
    <div className="space-y-3">
      <p className="text-sm text-muted-foreground">
        <RotuloComAjuda {...AJUDA_SUGESTOES}>Calculadas das experiências gravadas</RotuloComAjuda>. Nada se aplica sozinho.
      </p>
      {msg && <p className={msg.ok ? 'text-sm text-success' : 'text-sm text-destructive'}>{msg.texto}</p>}
      {error && <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>}
      {data?.length === 0 && (
        <p className="text-sm">
          Nenhuma sugestão com os dados de agora. Elas aparecem quando uma opção dá errado de forma constante (20 vezes ou mais), quando uma opção oferecida 50 vezes quase nunca foi tentada, ou quando a
          exploração está alta e rendendo mal.
        </p>
      )}
      {data?.map((s) => (
        <Card key={s.id}>
          <CardContent className="space-y-2 p-4 text-sm">
            <p className="flex items-start gap-2 font-medium">
              <Lightbulb className="mt-0.5 h-4 w-4 shrink-0 text-warning" /> {s.motivo}
            </p>
            <div className="flex flex-wrap gap-1.5">
              {s.numeros.map(([nome, v]) => (
                <Badge key={nome} variant="outline">
                  {nome}: {v}
                </Badge>
              ))}
            </div>
            <p>
              Sugestão: <b>{s.proposta}</b>.
            </p>
            <div className="flex gap-2">
              <Button size="sm" onClick={() => void decidir(s.id, true)}>
                <Check className="h-4 w-4" /> Aceitar
              </Button>
              <Button size="sm" variant="outline" onClick={() => void decidir(s.id, false)}>
                <X className="h-4 w-4" /> Recusar
              </Button>
            </div>
          </CardContent>
        </Card>
      ))}
    </div>
  )
}
