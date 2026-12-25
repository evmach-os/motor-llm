// Aprendizado: o que o nível 2 (Escolher) aprendeu, por modelo e por tarefa. A lista das tarefas atualiza
// sozinha; escolhendo uma, as abas: visão geral, agora (ao vivo), matriz (situação × opção com o valor aprendido),
// histórico (cada decisão com o porquê), curva, ajustes manuais, sugestões e ações (exportar, importar, zerar e pontos de
// restauração).
import { useMemo, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { useQuery } from '@tanstack/react-query'
import { FolderOpen, GraduationCap, ListChecks } from 'lucide-react'
import { Badge, Button, Card, CardContent, CardHeader, CardTitle, Field, Input, SelectField, Table, TableBody, TableCell, TableHead, TableHeader, TableRow, Tabs, TabsContent, TabsList, TabsTrigger, cn } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import { useAba } from '@/api/consultas'
import type { DecisaoRegistrada, ResumoTarefa } from '@/api/tipos'
import { Ajuda, RotuloComAjuda, type AjudaProps } from '@/components/ajuda'
import { AcoesTarefa } from '@/components/aprendizado/AcoesTarefa'
import { Agora } from '@/components/aprendizado/Agora'
import { Ajustes, Sugestoes } from '@/components/aprendizado/Ajustes'
import { Matriz } from '@/components/aprendizado/Matriz'
import { Pontos } from '@/components/aprendizado/Pontos'
import {
  AJUDA_ABERTAS,
  AJUDA_EXPERIENCIAS,
  AJUDA_EXPLORACAO,
  AJUDA_MENU,
  AJUDA_PASTA,
  AJUDA_RECOMPENSA_MEDIA,
} from '@/components/aprendizado/ajudas'
import { CurvaRecompensa } from '@/components/aprendizado/CurvaRecompensa'
import { DecisoesTabela } from '@/components/aprendizado/DecisoesTabela'
import { ESTADOS, comSinal, dataHora, haQuanto, pct, useAgora } from '@/components/aprendizado/formato'

const ATUALIZAR_MS = 2000

/** As tarefas agrupadas por modelo; dentro de cada grupo (e os grupos entre si), a atividade mais recente primeiro. */
function agrupar(tarefas: ResumoTarefa[]): [string, ResumoTarefa[]][] {
  const grupos = new Map<string, ResumoTarefa[]>()
  for (const t of [...tarefas].sort((a, b) => b.ultima_atividade_unix_ms - a.ultima_atividade_unix_ms)) grupos.set(t.modelo, [...(grupos.get(t.modelo) ?? []), t])
  return [...grupos]
}

function Numero({ valor, rotulo, ajuda, titulo, classe }: { valor: string; rotulo: string; ajuda?: AjudaProps; titulo?: string; classe?: string }) {
  return (
    <div className="rounded-md border border-border bg-card px-3 py-2" title={titulo}>
      <p className={cn('text-lg font-semibold tabular-nums', classe)}>{valor}</p>
      <p className="text-xs text-muted-foreground">{ajuda ? <RotuloComAjuda {...ajuda}>{rotulo}</RotuloComAjuda> : rotulo}</p>
    </div>
  )
}

function Resumo({ r, agora }: { r: ResumoTarefa; agora: number }) {
  return (
    <div className="grid grid-cols-2 gap-2 md:grid-cols-3 xl:grid-cols-6">
      <Numero valor={String(r.experiencias)} rotulo="experiências" ajuda={AJUDA_EXPERIENCIAS} />
      <Numero valor={String(r.decisoes)} rotulo="decisões registradas" />
      <Numero valor={String(r.abertas)} rotulo="abertas" ajuda={AJUDA_ABERTAS} />
      <Numero
        valor={comSinal(r.recompensa_media_recente)}
        rotulo="recompensa média recente"
        ajuda={AJUDA_RECOMPENSA_MEDIA}
        classe={r.recompensa_media_recente < 0 ? 'text-destructive' : undefined}
      />
      <Numero valor={pct(r.exploracao_recente)} rotulo="exploração recente" ajuda={AJUDA_EXPLORACAO} />
      <Numero valor={haQuanto(r.ultima_atividade_unix_ms, agora)} rotulo="última atividade" titulo={dataHora(r.ultima_atividade_unix_ms)} />
    </div>
  )
}

function Vazio() {
  return (
    <Card>
      <CardContent className="flex flex-col items-start gap-3 p-6 text-sm leading-relaxed">
        <GraduationCap className="h-8 w-8 text-primary" aria-hidden="true" />
        <p className="text-base font-semibold">Nenhuma tarefa aprendeu nada ainda</p>
        <p className="max-w-3xl text-muted-foreground">
          Aqui aparece o que o nível 2 do motor (Escolher) aprende. Nele, o motor não escreve texto: escolhe uma ação numa lista — atacar, fugir, negociar… — e
          depois o cliente diz como foi, com uma recompensa positiva (deu certo) ou negativa (deu errado). Com essas recompensas, cada tarefa de cada modelo passa a
          corrigir o palpite do modelo nas situações parecidas. O modelo em si nunca muda.
        </p>
        <p className="max-w-3xl text-muted-foreground">
          Esta tela se enche sozinha quando o jogo (pelo modbridge) começa a pedir escolhas e mandar os resultados. Para ver funcionando agora, use o modo
          Escolher da Conversa: peça uma escolha, diga se deu certo, e a tarefa aparece aqui.
        </p>
        <Button asChild>
          <Link to="/?modo=escolher">
            <ListChecks className="h-4 w-4" /> Testar no modo Escolher
          </Link>
        </Button>
      </CardContent>
    </Card>
  )
}

function ListaTarefas({
  grupos,
  atual,
  agora,
  onEscolher,
}: {
  grupos: [string, ResumoTarefa[]][]
  atual: { modelo: string; tarefa: string } | null
  agora: number
  onEscolher: (t: ResumoTarefa) => void
}) {
  return (
    <div className="max-h-80 overflow-y-auto">
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>tarefa</TableHead>
            <TableHead className="text-right">
              <RotuloComAjuda {...AJUDA_EXPERIENCIAS}>experiências</RotuloComAjuda>
            </TableHead>
            <TableHead className="text-right">
              <RotuloComAjuda {...AJUDA_RECOMPENSA_MEDIA}>recompensa recente</RotuloComAjuda>
            </TableHead>
            <TableHead className="text-right">
              <RotuloComAjuda {...AJUDA_EXPLORACAO}>exploração</RotuloComAjuda>
            </TableHead>
            <TableHead className="text-right">
              <RotuloComAjuda {...AJUDA_ABERTAS}>abertas</RotuloComAjuda>
            </TableHead>
            <TableHead>última atividade</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {grupos.flatMap(([modelo, tarefas]) => [
            <TableRow key={`grupo-${modelo}`} className="hover:bg-transparent">
              <TableCell colSpan={6} className="bg-muted/40 py-1.5 text-xs text-muted-foreground">
                modelo <b className="text-foreground">{modelo}</b> · {tarefas.length} {tarefas.length === 1 ? 'tarefa' : 'tarefas'}
              </TableCell>
            </TableRow>,
            ...tarefas.map((t) => {
              const selecionada = atual?.modelo === t.modelo && atual.tarefa === t.tarefa
              return (
                <TableRow key={`${t.modelo}\n${t.tarefa}`} data-state={selecionada ? 'selected' : undefined} className="cursor-pointer" onClick={() => onEscolher(t)}>
                  <TableCell>
                    <button
                      type="button"
                      aria-current={selecionada ? 'true' : undefined}
                      className="font-mono text-sm text-primary underline-offset-4 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      onClick={(e) => {
                        e.stopPropagation()
                        onEscolher(t)
                      }}
                    >
                      {t.tarefa}
                    </button>
                  </TableCell>
                  <TableCell className="text-right tabular-nums">{t.experiencias}</TableCell>
                  <TableCell className={cn('text-right tabular-nums', t.recompensa_media_recente < 0 && 'text-destructive')}>{comSinal(t.recompensa_media_recente)}</TableCell>
                  <TableCell className="text-right tabular-nums">{pct(t.exploracao_recente)}</TableCell>
                  <TableCell className="text-right tabular-nums">{t.abertas}</TableCell>
                  <TableCell className="text-xs text-muted-foreground" title={dataHora(t.ultima_atividade_unix_ms)}>
                    {haQuanto(t.ultima_atividade_unix_ms, agora)}
                  </TableCell>
                </TableRow>
              )
            }),
          ])}
        </TableBody>
      </Table>
    </div>
  )
}

/** Todas as decisões guardadas (até 500 fechadas), com filtro. */
function Historico({ modelo, tarefa, agora }: { modelo: string; tarefa: string; agora: number }) {
  const { data, error } = useQuery({
    queryKey: ['aprendizado', 'historico', modelo, tarefa],
    queryFn: () => api.aprendizadoTarefa(modelo, tarefa, 600),
    refetchInterval: 5000,
  })
  const [filtro, setFiltro] = useState('')
  const [estado, setEstado] = useState('')
  if (error) return <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>
  if (!data) return <p className="text-sm text-muted-foreground">carregando…</p>
  const palavras = filtro.toLowerCase().split(/\s+/).filter(Boolean)
  const tem = (d: DecisaoRegistrada) => {
    const t = `${d.situacao} ${d.escolhida} ${d.nota} ${d.decisao_id} ${d.partes.map((p) => `${p.impacto} ${p.detalhe}`).join(' ')}`.toLowerCase()
    return palavras.every((p) => t.includes(p)) && (estado === '' || (estado === 'explorou' ? d.explorou : estado === 'ajuste' ? d.ajustes.length > 0 : d.estado === estado))
  }
  const lista = data.ultimas.filter(tem)
  const comDetalhe = data.ultimas.filter((d) => d.detalhe_registrado)
  const antigas = data.ultimas.length - comDetalhe.length
  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-end gap-3">
        <Field label="procurar" className="min-w-56 flex-1">
          <Input value={filtro} onChange={(e) => setFiltro(e.target.value)} placeholder="situação, opção, impacto, nota" aria-label="Procurar decisões" />
        </Field>
        <Field label="mostrar" className="w-52">
          <SelectField
            value={estado}
            onChange={setEstado}
            emptyOption="todas"
            options={[
              ...Object.entries(ESTADOS).map(([v, e]) => ({ value: v, label: e.rotulo, hint: e.explicacao })),
              { value: 'explorou', label: 'as que exploraram' },
              { value: 'ajuste', label: 'com ajuste manual' },
            ]}
            aria-label="Mostrar"
          />
        </Field>
      </div>
      <p className="text-xs text-muted-foreground">
        {lista.length} de {data.ultimas.length} decisões guardadas (o motor mantém as 500 mais novas).
        {antigas > 0 &&
          (comDetalhe.length
            ? ` O porquê e a mudança do valor existem desde ${dataHora(Math.min(...comDetalhe.map((d) => d.instante_unix_ms)))}; nas ${antigas} anteriores aparecem como “não registrado”.`
            : ' O porquê e a mudança do valor passam a ser gravados a partir da próxima decisão; nestas aparecem como “não registrado”.')}
      </p>
      <DecisoesTabela decisoes={lista} agora={agora} />
    </div>
  )
}

const ABAS = ['geral', 'agora', 'matriz', 'historico', 'curva', 'ajustes', 'sugestoes', 'acoes'] as const

function TarefaSelecionada({ modelo, tarefa, daLista, agora }: { modelo: string; tarefa: string; daLista: ResumoTarefa | undefined; agora: number }) {
  const [aba, setAba] = useAba('aba_aprendizado', ABAS)
  const { data, error, isLoading } = useQuery({
    queryKey: ['aprendizado', 'tarefa', modelo, tarefa],
    queryFn: () => api.aprendizadoTarefa(modelo, tarefa, 10),
    refetchInterval: ATUALIZAR_MS,
  })
  const { data: ajustes } = useQuery({ queryKey: ['aprendizado', 'ajustes', modelo, tarefa], queryFn: () => api.aprendizadoAjustes(modelo, tarefa) })
  const { data: sugestoes } = useQuery({ queryKey: ['aprendizado', 'sugestoes', modelo, tarefa], queryFn: () => api.aprendizadoSugestoes(modelo, tarefa), refetchInterval: 15_000 })
  const resumo = data?.resumo ?? daLista ?? null
  const ultimas = data?.ultimas ?? []
  const nada = !isLoading && !error && !resumo && ultimas.length === 0
  const manuais = ajustes ? Object.keys(ajustes.opcoes).length + (ajustes.exploracao_max === null ? 0 : 1) : 0
  const painel = 'space-y-4 pt-2'
  return (
    <div className="space-y-4">
      <div className="min-w-0">
        <h2 className="flex flex-wrap items-center gap-2 break-all font-mono text-lg font-semibold">
          {tarefa}
          {manuais > 0 && (
            <Badge variant="outline" className="border-warning/40 bg-warning-muted font-sans text-warning" title="As decisões desta tarefa estão mudadas à mão (aba Ajustes)">
              {manuais} {manuais === 1 ? 'ajuste manual' : 'ajustes manuais'}
            </Badge>
          )}
        </h2>
        <p className="text-xs text-muted-foreground">modelo {modelo}</p>
      </div>
      {error && <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>}
      {isLoading && <p className="text-sm text-muted-foreground">carregando a tarefa…</p>}
      {nada && <p className="text-sm text-muted-foreground">Esta tarefa não tem nada registrado (ainda não teve decisões, ou foi zerada). Os pontos de restauração, se houver, estão na aba Ações.</p>}
      {aba && (
        <Tabs value={aba} onValueChange={setAba}>
          <TabsList className="h-auto flex-wrap justify-start">
            <TabsTrigger value="geral">Visão geral</TabsTrigger>
            <TabsTrigger value="agora">Agora</TabsTrigger>
            <TabsTrigger value="matriz">Matriz</TabsTrigger>
            <TabsTrigger value="historico">Histórico</TabsTrigger>
            <TabsTrigger value="curva">Curva</TabsTrigger>
            <TabsTrigger value="ajustes">Ajustes{manuais > 0 ? ` (${manuais})` : ''}</TabsTrigger>
            <TabsTrigger value="sugestoes">Sugestões{sugestoes?.length ? ` (${sugestoes.length})` : ''}</TabsTrigger>
            <TabsTrigger value="acoes">Ações</TabsTrigger>
          </TabsList>
          <TabsContent value="geral" className={painel}>
            {resumo && <Resumo r={resumo} agora={agora} />}
            {data && (
              <>
                <Card>
                  <CardContent className="p-4">
                    <CurvaRecompensa pontos={data.curva} />
                  </CardContent>
                </Card>
                <Card>
                  <CardHeader className="pb-2">
                    <CardTitle className="text-base">Últimas decisões</CardTitle>
                  </CardHeader>
                  <CardContent>
                    <DecisoesTabela decisoes={ultimas} agora={agora} />
                  </CardContent>
                </Card>
              </>
            )}
          </TabsContent>
          <TabsContent value="agora" className={painel}>
            <Agora modelo={modelo} tarefa={tarefa} agora={agora} />
          </TabsContent>
          <TabsContent value="matriz" className={painel}>
            <Matriz modelo={modelo} tarefa={tarefa} ajustes={ajustes} agora={agora} />
          </TabsContent>
          <TabsContent value="historico" className={painel}>
            <Historico modelo={modelo} tarefa={tarefa} agora={agora} />
          </TabsContent>
          <TabsContent value="curva" className={painel}>
            <CurvaRecompensa pontos={data?.curva ?? []} />
            {!!data?.curva.length && <TabelaCurva pontos={data.curva} />}
          </TabsContent>
          <TabsContent value="ajustes" className={painel}>
            {ajustes ? <Ajustes key={ajustes.exploracao_max ?? 'livre'} modelo={modelo} tarefa={tarefa} ajustes={ajustes} /> : <p className="text-sm text-muted-foreground">carregando…</p>}
          </TabsContent>
          <TabsContent value="sugestoes" className={painel}>
            <Sugestoes modelo={modelo} tarefa={tarefa} />
          </TabsContent>
          <TabsContent value="acoes" className={painel}>
            <AcoesTarefa key={`${modelo}\n${tarefa}`} modelo={modelo} tarefa={tarefa} experiencias={resumo?.experiencias ?? 0} />
            <h3 className="text-base font-semibold">Pontos de restauração</h3>
            <Pontos modelo={modelo} tarefa={tarefa} />
          </TabsContent>
        </Tabs>
      )}
    </div>
  )
}

/** Os números da curva, do minuto mais novo para o mais antigo. */
function TabelaCurva({ pontos }: { pontos: { instante_unix_ms: number; recompensa_media: number; decisoes: number }[] }) {
  return (
    <div className="max-h-72 overflow-y-auto">
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>minuto</TableHead>
            <TableHead className="text-right">recompensa média</TableHead>
            <TableHead className="text-right">decisões</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {[...pontos]
            .reverse()
            .slice(0, 240)
            .map((p) => (
              <TableRow key={p.instante_unix_ms}>
                <TableCell className="text-xs tabular-nums">{dataHora(p.instante_unix_ms)}</TableCell>
                <TableCell className={cn('text-right tabular-nums', p.recompensa_media < 0 && 'text-destructive')}>{comSinal(p.recompensa_media)}</TableCell>
                <TableCell className="text-right tabular-nums">{p.decisoes}</TableCell>
              </TableRow>
            ))}
        </TableBody>
      </Table>
    </div>
  )
}

export default function AprendizadoPage() {
  const agora = useAgora()
  const [busca, setBusca] = useSearchParams()
  const [erroPasta, setErroPasta] = useState('')
  const lista = useQuery({ queryKey: ['aprendizado', 'tarefas'], queryFn: api.aprendizadoTarefas, refetchInterval: ATUALIZAR_MS })
  const tarefas = useMemo(() => lista.data?.tarefas ?? [], [lista.data])
  const grupos = useMemo(() => agrupar(tarefas), [tarefas])

  // a tarefa da URL (vinda do modo Escolher ou de um clique); sem ela, a de atividade mais recente
  const daUrl = busca.get('modelo') && busca.get('tarefa') ? { modelo: busca.get('modelo') ?? '', tarefa: busca.get('tarefa') ?? '' } : null
  const primeira = grupos[0]?.[1][0]
  const atual = daUrl ?? (primeira ? { modelo: primeira.modelo, tarefa: primeira.tarefa } : null)
  const daLista = atual ? tarefas.find((t) => t.modelo === atual.modelo && t.tarefa === atual.tarefa) : undefined

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-xl font-semibold">
          <RotuloComAjuda {...AJUDA_MENU}>Aprendizado</RotuloComAjuda>
        </h1>
        <div className="flex flex-wrap items-center gap-3">
          <Button asChild variant="link" size="sm" className="h-auto px-0">
            <Link to="/?modo=escolher">testar no modo Escolher da Conversa</Link>
          </Button>
          <span className="inline-flex items-center gap-1">
            <Button
              variant="outline"
              size="sm"
              onClick={() => {
                setErroPasta('')
                void api.abrirAprendizado().catch((e) => setErroPasta(mensagemDeErro(e)))
              }}
            >
              <FolderOpen className="h-4 w-4" /> Abrir a pasta do aprendizado
            </Button>
            <Ajuda {...AJUDA_PASTA} />
          </span>
        </div>
      </div>
      {erroPasta && <p className="text-sm text-destructive">{erroPasta}</p>}

      {lista.error ? (
        <p className="text-sm text-destructive">Não deu para ler o aprendizado: {mensagemDeErro(lista.error)}</p>
      ) : lista.isLoading ? (
        <p className="text-sm text-muted-foreground">carregando…</p>
      ) : tarefas.length === 0 && !daUrl ? (
        <Vazio />
      ) : (
        <>
          {tarefas.length > 0 && (
            <Card>
              <CardHeader className="pb-2">
                <CardTitle className="text-base">Tarefas</CardTitle>
              </CardHeader>
              <CardContent>
                <ListaTarefas grupos={grupos} atual={atual} agora={agora} onEscolher={(t) => setBusca({ modelo: t.modelo, tarefa: t.tarefa })} />
              </CardContent>
            </Card>
          )}
          {atual && <TarefaSelecionada key={`${atual.modelo}\n${atual.tarefa}`} modelo={atual.modelo} tarefa={atual.tarefa} daLista={daLista} agora={agora} />}
        </>
      )}
    </div>
  )
}
