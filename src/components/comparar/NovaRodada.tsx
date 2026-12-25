// Nova rodada: os modelos (só os que estão no disco), a base, a referência embutida (a base sem rodar de novo),
// os tipos de cenário, quantos por tipo e o raciocínio. Quem monta passa os dados já carregados (o estado
// inicial sai deles, sem efeito).
import { useState } from 'react'
import { Loader2, Play, Timer } from 'lucide-react'
import { Button, CheckboxField, Field, FieldGrid, SelectField } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { CatalogoComparacao, Modelo } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { NOME_SITUACAO, num } from '@/lib/formato'
import { AJUDA_BASE, AJUDA_MODELOS, AJUDA_PENSAR, AJUDA_POR_TIPO, AJUDA_TIPOS, AJUDA_USAR_REFERENCIA } from './ajudas'
import { dataSo, duracaoAproximada, ordenarTipos, placaOuCpu } from './formato'

/** Faixa grosseira do tempo de UMA resposta (segundos), para a estimativa antes de começar. */
const SEG_POR_RESPOSTA = { min: 1, max: 5 }
/** Com raciocínio, a resposta longa multiplica o teto. */
const FATOR_PENSAR = 4

const OPCOES_POR_TIPO = [
  { value: '0', label: 'todos', hint: 'a comparação de verdade' },
  { value: '20', label: '20 por tipo', hint: 'uma olhada rápida' },
  { value: '10', label: '10 por tipo', hint: 'só para ver se o modelo responde' },
]

function noDisco(m: Modelo): boolean {
  return m.situacao !== 'ausente' && m.situacao !== 'desconhecida' && !m.interrompido
}

function dicaModelo(m: Modelo): string {
  if (m.interrompido) return 'download incompleto: termine na tela Modelos'
  if (!noDisco(m)) return 'não baixado: baixe na tela Modelos'
  const partes = [NOME_SITUACAO[m.situacao] ?? m.situacao]
  if (m.capacidades && !m.capacidades.imagem) partes.push('não lê imagem')
  if (m.capacidades?.escolher === false) partes.push('sem Escolher')
  if (m.erro) partes.push(`erro: ${m.erro}`)
  return partes.join(' · ')
}

const mesmoNome = (a: string, b: string) => a.toLowerCase() === b.toLowerCase()

/** A base de partida: a sugerida (E4B) se estiver entre as possíveis (no disco, ou com a referência embutida);
 * senão o padrão do motor; senão a 1ª. */
function basePadrao(catalogo: CatalogoComparacao, possiveis: string[], baixados: Modelo[]): string {
  return possiveis.find((n) => mesmoNome(n, catalogo.base_sugerida)) ?? baixados.find((m) => m.padrao)?.nome ?? possiveis[0] ?? ''
}

export function NovaRodada({
  catalogo,
  modelos,
  bloqueada,
  aoIniciar,
}: {
  catalogo: CatalogoComparacao
  modelos: Modelo[]
  /** já há uma rodada em andamento */
  bloqueada: boolean
  aoIniciar: (id: string) => void
}) {
  const ordenados = [...modelos].sort((a, b) => Number(noDisco(b)) - Number(noDisco(a)) || a.nome.localeCompare(b.nome))
  const baixados = ordenados.filter(noDisco)
  const tiposCatalogo = ordenarTipos(catalogo.tipos.map((t) => t.tipo))
    .map((tipo) => catalogo.tipos.find((t) => t.tipo === tipo))
    .filter((t) => t !== undefined)

  const ref = catalogo.referencia ?? null
  const eDaRef = (nome: string) => ref !== null && mesmoNome(nome, ref.modelo)
  // a base pode ser um baixado ou o modelo da referência, mesmo sem ele no disco (a máquina final não precisa dele)
  const nomeRef = ref ? (modelos.find((m) => eDaRef(m.nome))?.nome ?? ref.modelo) : null
  const possiveisBase = [...baixados.map((m) => m.nome), ...(nomeRef && !baixados.some((m) => eDaRef(m.nome)) ? [nomeRef] : [])]

  const [base, setBase] = useState(() => basePadrao(catalogo, possiveisBase, baixados))
  const [marcados, setMarcados] = useState<Set<string>>(() => new Set())
  const [tipos, setTipos] = useState<Set<string>>(() => new Set(catalogo.tipos.map((t) => t.tipo)))
  const [porTipo, setPorTipo] = useState('0')
  const [pensar, setPensar] = useState(false)
  /** null = automático: usa a referência sempre que dá */
  const [usarRef, setUsarRef] = useState<boolean | null>(null)
  const [enviando, setEnviando] = useState(false)
  const [erro, setErro] = useState('')

  const motivoSemRef = !ref
    ? 'este executável não traz referência embutida'
    : !eDaRef(base)
      ? `a referência é do ${ref.modelo}: escolha-o como base para usar`
      : pensar
        ? 'com raciocínio a base roda ao vivo (a referência foi medida sem raciocínio)'
        : ''
  const usandoRef = motivoSemRef === '' && (usarRef ?? true)
  const baseNoDisco = baixados.some((m) => m.nome === base)
  const faltaBase = base !== '' && !baseNoDisco && !usandoRef
  const naoCobertos = ref ? Math.max(0, ref.total - ref.cobre) : 0

  const escolhidos = [...new Set([base, ...ordenados.filter((m) => marcados.has(m.nome) && noDisco(m)).map((m) => m.nome)])].filter(Boolean)
  const limite = Number(porTipo)
  const porModelo = tiposCatalogo.filter((t) => tipos.has(t.tipo)).reduce((s, t) => s + (limite > 0 ? Math.min(limite, t.quantidade) : t.quantidade), 0)
  // com a referência, a base não roda: não entra na conta do tempo
  const queRodam = escolhidos.length - (usandoRef ? 1 : 0)
  const respostas = porModelo * queRodam
  const minimo = respostas * SEG_POR_RESPOSTA.min * 1000
  const maximo = respostas * SEG_POR_RESPOSTA.max * (pensar ? FATOR_PENSAR : 1) * 1000
  const pronto = !bloqueada && !enviando && base !== '' && !faltaBase && tipos.size > 0 && porModelo > 0

  const alternar = (conjunto: Set<string>, nome: string, sim: boolean) => {
    const n = new Set(conjunto)
    if (sim) n.add(nome)
    else n.delete(nome)
    return n
  }

  async function comparar() {
    setErro('')
    setEnviando(true)
    try {
      const r = await api.iniciarComparacao({
        modelos: escolhidos,
        base,
        tipos: tiposCatalogo.filter((t) => tipos.has(t.tipo)).map((t) => t.tipo),
        por_tipo: limite,
        pensar,
        usar_referencia: usandoRef,
      })
      aoIniciar(r.id)
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setEnviando(false)
    }
  }

  if (baixados.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        Nenhum modelo baixado ainda. Baixe pelo menos o modelo base ({catalogo.base_sugerida}) na tela Modelos para poder comparar.
      </p>
    )
  }

  return (
    <div className="space-y-4">
      <FieldGrid columns={2}>
        <Field label={<RotuloComAjuda {...AJUDA_BASE}>base</RotuloComAjuda>}>
          <SelectField
            value={base}
            onChange={setBase}
            className="w-full"
            options={possiveisBase.map((nome) => {
              const m = baixados.find((x) => x.nome === nome)
              const partes = [
                ...(mesmoNome(nome, catalogo.base_sugerida) ? ['a base sugerida (a que o projeto usa)'] : []),
                ...(eDaRef(nome) ? [m ? 'tem a referência embutida' : 'não baixado: só com a referência embutida'] : []),
                ...(m && !mesmoNome(nome, catalogo.base_sugerida) ? [dicaModelo(m)] : []),
              ]
              return { value: nome, label: nome, hint: partes.join(' · ') }
            })}
            aria-label="Modelo base"
          />
        </Field>
        <Field label={<RotuloComAjuda {...AJUDA_POR_TIPO}>quantos por tipo</RotuloComAjuda>}>
          <SelectField value={porTipo} onChange={setPorTipo} className="w-full" options={OPCOES_POR_TIPO} aria-label="Quantos cenários por tipo" />
        </Field>
      </FieldGrid>

      <div className="space-y-1">
        <CheckboxField
          label={<RotuloComAjuda {...AJUDA_USAR_REFERENCIA}>usar a referência embutida do {ref?.modelo ?? 'Gemma 4 E4B'}</RotuloComAjuda>}
          checked={usandoRef}
          disabled={bloqueada || motivoSemRef !== ''}
          onChange={setUsarRef}
          hint={
            ref ? (
              <>
                medida em {dataSo(ref.medido_em_unix_ms)} · {placaOuCpu(ref.maquina)}
                {ref.maquina.placas.length && ref.maquina.cpu ? ` · ${ref.maquina.cpu}` : ''} · cobre{' '}
                <span className="tabular-nums">
                  {num(ref.cobre, 0)} de {num(ref.total, 0)}
                </span>{' '}
                cenários de hoje
                {motivoSemRef ? (
                  <span className="block">indisponível: {motivoSemRef}</span>
                ) : usandoRef ? (
                  <span className="block">a base não roda: entra com as respostas e os tempos da referência (os tempos são da máquina da medição)</span>
                ) : (
                  <span className="block">desmarcada: a base roda ao vivo nesta máquina</span>
                )}
              </>
            ) : (
              `indisponível: ${motivoSemRef}`
            )
          }
        />
        {usandoRef && naoCobertos > 0 && (
          <p className="pl-6 text-xs text-warning">
            {naoCobertos} {naoCobertos === 1 ? 'cenário mudou' : 'cenários mudaram'} depois da medição: se {naoCobertos === 1 ? 'entrar' : 'entrarem'} na rodada, a base roda ao vivo{' '}
            {naoCobertos === 1 ? 'nele' : 'neles'} (aparece nos erros do andamento){baseNoDisco ? '' : ' — e, sem o modelo no disco, eles dão erro'}.
          </p>
        )}
      </div>

      <fieldset className="space-y-2">
        <legend className="text-sm font-medium">
          <RotuloComAjuda {...AJUDA_MODELOS}>modelos</RotuloComAjuda>
        </legend>
        <div className="grid gap-x-6 gap-y-2 sm:grid-cols-2 xl:grid-cols-3 toque:grid-cols-1">
          {ordenados.map((m) => {
            const eBase = m.nome === base
            return (
              <CheckboxField
                key={m.nome}
                label={
                  <span className="break-all">
                    {m.nome}
                    {eBase && <span className="text-muted-foreground"> (base)</span>}
                  </span>
                }
                checked={eBase || (noDisco(m) && marcados.has(m.nome))}
                disabled={eBase || !noDisco(m) || bloqueada}
                onChange={(v) => setMarcados((c) => alternar(c, m.nome, v))}
                hint={eBase ? (usandoRef ? 'a base: vem da referência embutida' : 'a base entra sempre') : dicaModelo(m)}
              />
            )
          })}
        </div>
      </fieldset>

      <fieldset className="space-y-2">
        <legend className="text-sm font-medium">
          <RotuloComAjuda {...AJUDA_TIPOS}>tipos de cenário</RotuloComAjuda>
        </legend>
        <div className="grid gap-x-6 gap-y-2 sm:grid-cols-2 xl:grid-cols-4 toque:grid-cols-1">
          {tiposCatalogo.map((t) => (
            <CheckboxField
              key={t.tipo}
              label={
                <span>
                  {t.titulo} <span className="tabular-nums text-muted-foreground">({num(t.quantidade, 0)})</span>
                </span>
              }
              checked={tipos.has(t.tipo)}
              disabled={bloqueada}
              onChange={(v) => setTipos((c) => alternar(c, t.tipo, v))}
              hint={`${t.descricao}${t.extras > 0 ? ` · ${t.extras} da pasta de extras` : ''}`}
            />
          ))}
        </div>
      </fieldset>

      <CheckboxField
        label={<RotuloComAjuda {...AJUDA_PENSAR}>permitir raciocínio (pensar)</RotuloComAjuda>}
        checked={pensar}
        disabled={bloqueada}
        onChange={setPensar}
      />

      <div className="flex gap-2 rounded-md border border-info/30 bg-info-muted px-3 py-2 text-sm leading-relaxed text-info">
        <Timer className="mt-0.5 h-4 w-4 shrink-0" aria-hidden="true" />
        <div className="space-y-1">
          <p>
            <b className="tabular-nums">
              {num(porModelo, 0)} {porModelo === 1 ? 'cenário' : 'cenários'} × {queRodam} {queRodam === 1 ? 'modelo' : 'modelos'} = {num(respostas, 0)}{' '}
              {respostas === 1 ? 'resposta' : 'respostas'}
            </b>
            {usandoRef && ' (a base vem da referência embutida e não roda)'}
            {respostas > 0 && (
              <>
                {' '}
                — conte de ~{duracaoAproximada(minimo)} a ~{duracaoAproximada(maximo)} (cada resposta leva de {SEG_POR_RESPOSTA.min} a {SEG_POR_RESPOSTA.max} s, conforme o modelo e a placa
                {pensar ? '; com raciocínio, bem mais' : ''}).
              </>
            )}
          </p>
          <p>
            Os modelos carregam um de cada vez{usandoRef ? '' : ' (a base primeiro)'}; cada carga leva de segundos a um minuto. Dá para usar o app enquanto roda — mas o que você pedir
            disputa a placa com a comparação e deixa os tempos medidos mais lentos.
          </p>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-3">
        <Button onClick={() => void comparar()} disabled={!pronto}>
          {enviando ? <Loader2 className="h-4 w-4 animate-spin" /> : <Play className="h-4 w-4" />} Comparar
        </Button>
        {bloqueada && <span className="text-sm text-muted-foreground">Já há uma rodada em andamento: espere terminar ou cancele.</span>}
        {!bloqueada && tipos.size === 0 && <span className="text-sm text-muted-foreground">Marque pelo menos um tipo de cenário.</span>}
        {!bloqueada && faltaBase && (
          <span className="text-sm text-muted-foreground">
            A base ({base}) não está no disco: {eDaRef(base) && motivoSemRef === '' ? 'use a referência embutida ou ' : ''}baixe-a na tela Modelos.
          </span>
        )}
        {erro && <span className="text-sm text-destructive">{erro}</span>}
      </div>
    </div>
  )
}
