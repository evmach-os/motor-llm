// A matriz de escolha: situações × opções, com o VALOR APRENDIDO de cada célula (o motor não tem peso treinado: é a
// recompensa média das experiências parecidas, na escala da tarefa). Azul = a favor, vermelho = contra, sempre com sinal
// e número; sem dados é uma célula vazia, não zero. Clicar mostra de onde o valor veio e como mudou no tempo.
import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Badge, Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, Field, Input, SelectField, cn } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { AjustesTarefa, DetalheCelula, LinhaMatriz, MatrizAprendizado } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { num } from '@/lib/formato'
import { AJUDA_VALOR } from './ajudas'
import { PartesRecompensa } from './DecisoesTabela'
import { comSinal, dataHora, haQuanto, pct } from './formato'
import { SeloAjuste } from './SeloAjuste'

/** Zero no meio: a mesma força para +x e −x. O texto continua na cor do texto, a cor é só o fundo. */
function fundo(v: number, max: number): string {
  const f = Math.min(1, Math.abs(v) / Math.max(max, 1e-6))
  return `color-mix(in srgb, var(${v >= 0 ? '--evmach-blue-600' : '--evmach-destructive'}) ${Math.round(6 + f * 44)}%, var(--card))`
}

const ORDENS = [
  { value: 'recente', label: 'mais recente' },
  { value: 'experiencias', label: 'mais experiências' },
  { value: 'forte', label: 'valor mais forte' },
  { value: 'nome', label: 'situação (A–Z)' },
]

const forca = (l: LinhaMatriz) => Math.max(0, ...l.celulas.map((c) => Math.abs(c.valor ?? 0)))
const ORDENAR: Record<string, (a: LinhaMatriz, b: LinhaMatriz) => number> = {
  recente: (a, b) => b.ultima_ms - a.ultima_ms,
  experiencias: (a, b) => b.experiencias - a.experiencias,
  forte: (a, b) => forca(b) - forca(a),
  nome: (a, b) => a.situacao.localeCompare(b.situacao, 'pt-BR'),
}

function Legenda({ max }: { max: number }) {
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
      <span className="inline-flex items-center gap-2">
        contra ({comSinal(-max, 1)})
        <span
          className="h-3 w-40 rounded-sm border border-border"
          style={{ background: `linear-gradient(to right, ${fundo(-max, max)}, var(--card), ${fundo(max, max)})` }}
          aria-hidden="true"
        />
        a favor ({comSinal(max, 1)}) · branco = zero, neutro
      </span>
      <span className="inline-flex items-center gap-2">
        <span className="inline-flex h-5 items-center rounded-sm border border-dashed border-border px-1.5">sem dados</span> nunca tentada em situação parecida
      </span>
      <span>
        <b>n</b> = quantas experiências entraram na conta
      </span>
    </div>
  )
}

/** O valor depois de cada experiência: uma linha só, com o zero marcado. */
function NoTempo({ pontos }: { pontos: DetalheCelula['no_tempo'] }) {
  const [foco, setFoco] = useState<number | null>(null)
  if (pontos.length < 2) return <p className="text-sm text-muted-foreground">Só uma experiência: ainda não há mudança para mostrar.</p>
  const [L, A] = [600, 120]
  const max = Math.max(0.5, ...pontos.map((p) => Math.abs(p.valor)))
  const x = (i: number) => (i / (pontos.length - 1)) * L
  const y = (v: number) => A / 2 - (v / max) * (A / 2 - 6)
  const atual = pontos[foco ?? pontos.length - 1]
  return (
    <div>
      <p className="mb-1 text-xs tabular-nums text-muted-foreground">
        {foco === null ? 'agora' : dataHora(atual.instante_ms)}: <b className="text-foreground">{comSinal(atual.valor)}</b> com {atual.experiencias}{' '}
        {atual.experiencias === 1 ? 'experiência' : 'experiências'}
      </p>
      <svg
        viewBox={`0 0 ${L} ${A}`}
        preserveAspectRatio="none"
        className="h-32 w-full"
        role="img"
        aria-label={`O valor aprendido no tempo, de ${comSinal(pontos[0].valor)} a ${comSinal(pontos[pontos.length - 1].valor)}`}
        onMouseLeave={() => setFoco(null)}
        onMouseMove={(e) => {
          const r = e.currentTarget.getBoundingClientRect()
          setFoco(Math.max(0, Math.min(pontos.length - 1, Math.round(((e.clientX - r.left) / r.width) * (pontos.length - 1)))))
        }}
      >
        <line x1={0} x2={L} y1={A / 2} y2={A / 2} stroke="var(--border)" vectorEffect="non-scaling-stroke" />
        <polyline points={pontos.map((p, i) => `${x(i)},${y(p.valor)}`).join(' ')} fill="none" stroke="var(--evmach-blue-600)" strokeWidth={2} vectorEffect="non-scaling-stroke" />
        {foco !== null && <line x1={x(foco)} x2={x(foco)} y1={0} y2={A} stroke="var(--muted-foreground)" strokeDasharray="3 3" vectorEffect="non-scaling-stroke" />}
      </svg>
      <div className="flex justify-between text-[11px] tabular-nums text-muted-foreground">
        <span>{dataHora(pontos[0].instante_ms)}</span>
        <span>{dataHora(pontos[pontos.length - 1].instante_ms)}</span>
      </div>
      <p className="mt-1 text-xs text-muted-foreground">Refeito agora a partir das experiências gravadas, com as semelhanças e a escala de hoje.</p>
    </div>
  )
}

function DialogoCelula({ modelo, tarefa, celula, ajustes, aoFechar }: { modelo: string; tarefa: string; celula: { linha: string; opcao: string }; ajustes?: AjustesTarefa; aoFechar: () => void }) {
  const { data, error } = useQuery({
    queryKey: ['aprendizado', 'celula', modelo, tarefa, celula.linha, celula.opcao],
    queryFn: () => api.aprendizadoCelula(modelo, tarefa, celula.linha, celula.opcao),
  })
  return (
    <Dialog open onOpenChange={(v) => !v && aoFechar()}>
      <DialogContent className="flex max-h-[88vh] max-w-4xl flex-col">
        <DialogHeader>
          <DialogTitle className="flex flex-wrap items-center gap-2">
            <code className="font-mono">{celula.opcao}</code>
            {data && (data.valor === null ? <span className="text-muted-foreground">sem dados</span> : <span className="tabular-nums">{comSinal(data.valor)}</span>)}
            <SeloAjuste opcao={celula.opcao} ajustes={ajustes} />
          </DialogTitle>
          <DialogDescription className="whitespace-pre-wrap">{data?.situacao || 'situação sem texto'}</DialogDescription>
        </DialogHeader>
        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto pr-1">
          {error && <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>}
          {!data && !error && <p className="text-sm text-muted-foreground">carregando…</p>}
          {data && data.valor === null && (
            <p className="text-sm">
              Esta opção nunca foi escolhida numa situação parecida com esta: não há valor aprendido, e a nota dela aqui é só o palpite do modelo. Sem dados é diferente de zero — zero seria “foi
              tentada e não deu nem bom nem ruim”.
            </p>
          )}
          {data && data.valor !== null && (
            <>
              <p className="text-sm">
                Vem de <b>{data.experiencias}</b> {data.experiencias === 1 ? 'experiência parecida' : 'experiências parecidas'} (somam {num(data.amostras, 1)} de peso). Na nota final desta opção, o
                aprendido pesa <b>{pct(data.confianca)}</b> e o palpite do modelo, {pct(1 - data.confianca)}.
              </p>
              <NoTempo pontos={data.no_tempo} />
              <table className="w-full text-sm">
                <thead className="text-left text-xs text-muted-foreground">
                  <tr>
                    <th className="py-1">quando</th>
                    <th>situação</th>
                    <th className="text-right">semelhança</th>
                    <th className="text-right">recompensa</th>
                    <th className="pr-3 text-right" title="A parte dela no valor: somadas, dão o valor da célula (antes do limite de ±6)">
                      puxou
                    </th>
                    <th>de onde veio</th>
                  </tr>
                </thead>
                <tbody>
                  {data.origens.map((o) => (
                    <tr key={o.decisao_id} className="border-t border-border/60 align-top">
                      <td className="whitespace-nowrap py-1 pr-2 text-xs tabular-nums" title={o.decisao_id}>
                        {dataHora(o.instante_ms)}
                      </td>
                      <td className="max-w-0 w-1/3">
                        <div className="truncate text-xs" title={o.situacao}>
                          {o.situacao || '—'}
                        </div>
                        {o.explorou && <Badge variant="info">explorou</Badge>}
                      </td>
                      <td className="text-right tabular-nums">{pct(o.semelhanca)}</td>
                      <td className={cn('text-right tabular-nums', o.recompensa < 0 && 'text-destructive')}>{comSinal(o.recompensa)}</td>
                      <td className="pr-3 text-right tabular-nums">{comSinal(o.contribuicao, 3)}</td>
                      <td>
                        {o.partes.length ? <PartesRecompensa partes={o.partes} /> : <span className="text-xs text-muted-foreground">só o total</span>}
                        {o.nota && <p className="text-xs text-muted-foreground">“{o.nota}”</p>}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
              {data.experiencias > data.origens.length && <p className="text-xs text-muted-foreground">Mostrando as {data.origens.length} que mais pesam.</p>}
            </>
          )}
        </div>
      </DialogContent>
    </Dialog>
  )
}

function Grade({ m, linhas, max, ajustes, agora, aoAbrir }: { m: MatrizAprendizado; linhas: LinhaMatriz[]; max: number; ajustes?: AjustesTarefa; agora: number; aoAbrir: (linha: string, opcao: string) => void }) {
  return (
    <div className="max-h-[65vh] overflow-auto rounded-md border border-border">
      <table className="w-full border-separate border-spacing-[2px] text-sm">
        <thead className="sticky top-0 z-10 bg-card text-left text-xs">
          <tr>
            <th className="min-w-64 px-2 py-1 font-medium text-muted-foreground">situação</th>
            <th className="px-2 text-right font-medium text-muted-foreground" title="Quantas experiências o grupo juntou">
              vezes
            </th>
            {m.opcoes.map((o) => (
              <th key={o.nome} className="min-w-24 px-2 py-1 text-center align-bottom" title={`escolhida ${o.vezes} vezes${o.recompensa_media === null ? '' : `, recompensa média ${comSinal(o.recompensa_media)}`}`}>
                <code className="font-mono">{o.nome}</code>
                <p className="font-normal text-muted-foreground">{o.vezes}×</p>
                <SeloAjuste opcao={o.nome} ajustes={ajustes} />
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {linhas.map((l) => (
            <tr key={l.id}>
              <td className="w-full max-w-0 px-2">
                <div className="truncate text-xs" title={l.situacao}>
                  {l.situacao || '(sem texto)'}
                </div>
                <p className="text-[11px] text-muted-foreground" title={dataHora(l.ultima_ms)}>
                  {haQuanto(l.ultima_ms, agora)}
                </p>
              </td>
              <td className="px-2 text-right text-xs tabular-nums">{l.experiencias}</td>
              {l.celulas.map((c, i) => {
                const o = m.opcoes[i].nome
                const texto = c.valor === null ? 'sem dados' : comSinal(c.valor)
                return (
                  <td key={o} className="p-0">
                    <button
                      type="button"
                      onClick={() => aoAbrir(l.id, o)}
                      aria-label={`${o} em “${l.situacao}”: ${texto}, ${c.experiencias} experiências`}
                      title={`${texto} · ${c.experiencias} experiências (${num(c.amostras, 1)} de peso) · clique para ver de onde veio`}
                      style={c.valor === null ? undefined : { background: fundo(c.valor, max) }}
                      className={cn(
                        'flex h-11 w-full flex-col items-center justify-center rounded-sm hover:outline hover:outline-2 hover:outline-ring focus-visible:outline focus-visible:outline-2 focus-visible:outline-ring',
                        c.valor === null && 'border border-dashed border-border text-muted-foreground',
                      )}
                    >
                      <span className={c.valor === null ? 'text-[11px]' : 'font-medium tabular-nums'}>{texto}</span>
                      {c.valor !== null && <span className="text-[11px] tabular-nums text-muted-foreground">n {c.experiencias}</span>}
                    </button>
                  </td>
                )
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

export function Matriz({ modelo, tarefa, ajustes, agora }: { modelo: string; tarefa: string; ajustes?: AjustesTarefa; agora: number }) {
  const { data: m, error } = useQuery({ queryKey: ['aprendizado', 'matriz', modelo, tarefa], queryFn: () => api.aprendizadoMatriz(modelo, tarefa), refetchInterval: 15_000 })
  const [filtro, setFiltro] = useState('')
  const [ordem, setOrdem] = useState('recente')
  const [aberta, setAberta] = useState<{ linha: string; opcao: string } | null>(null)
  if (error) return <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>
  if (!m) return <p className="text-sm text-muted-foreground">calculando…</p>
  if (!m.linhas.length) return <p className="text-sm text-muted-foreground">Ainda não há experiências: a matriz aparece com as primeiras decisões que voltarem com recompensa.</p>
  const palavras = filtro.toLowerCase().split(/\s+/).filter(Boolean)
  const linhas = m.linhas.filter((l) => palavras.every((p) => l.situacao.toLowerCase().includes(p))).sort(ORDENAR[ordem])
  const max = Math.max(0.5, ...m.linhas.map(forca))
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-end gap-3">
        <Field label="situação" className="min-w-56 flex-1">
          <Input value={filtro} onChange={(e) => setFiltro(e.target.value)} placeholder="filtrar pelo texto da situação" aria-label="Filtrar situações" />
        </Field>
        <Field label="ordenar por" className="w-52">
          <SelectField value={ordem} onChange={setOrdem} options={ORDENS} aria-label="Ordenar as situações" />
        </Field>
      </div>
      <p className="text-xs text-muted-foreground">
        <RotuloComAjuda {...AJUDA_VALOR}>Valor aprendido</RotuloComAjuda> por situação e opção. Situações com {pct(m.semelhanca_do_grupo)} ou mais de semelhança (na leitura do modelo, a mesma que o
        motor usa para decidir) estão juntas numa linha, com o texto da mais recente: {m.experiencias} {m.experiencias === 1 ? 'experiência' : 'experiências'} em {m.linhas.length}{' '}
        {m.linhas.length === 1 ? 'situação' : 'situações'}
        {m.fora > 0 && `; ${m.fora} de situações mais antigas não couberam`}.
      </p>
      <Legenda max={max} />
      {linhas.length ? (
        <Grade m={m} linhas={linhas} max={max} ajustes={ajustes} agora={agora} aoAbrir={(linha, opcao) => setAberta({ linha, opcao })} />
      ) : (
        <p className="text-sm text-muted-foreground">Nenhuma situação com esse filtro.</p>
      )}
      {aberta && <DialogoCelula modelo={modelo} tarefa={tarefa} celula={aberta} ajustes={ajustes} aoFechar={() => setAberta(null)} />}
    </div>
  )
}
