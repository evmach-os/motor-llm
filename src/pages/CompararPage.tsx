// Comparar modelos: roda os mesmos cenários (os 7 tipos do que o projeto usa) em vários modelos, confere as
// respostas sem modelo juiz e mostra cada um contra a base (o Gemma 4 E4B). Uma rodada de cada vez; o
// resultado vai para dados\comparacoes\<id>\resultado.json, que é o arquivo para levar e trazer da máquina
// final. Desenho: docs/PLANO_COMPARAR.md.
import { useMemo, useRef, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { ChevronDown, ChevronRight, FolderOpen, Scale } from 'lucide-react'
import { Button, Card, CardContent, CardHeader, CardTitle, SelectField } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import { useEstado } from '@/api/consultas'
import type { RodadaComparacao } from '@/api/tipos'
import { Ajuda, RotuloComAjuda } from '@/components/ajuda'
import { AJUDA_HISTORICO, AJUDA_MENU, AJUDA_PASTA } from '@/components/comparar/ajudas'
import { Andamento } from '@/components/comparar/Andamento'
import { dataCurta, textoMaquina } from '@/components/comparar/formato'
import { NovaRodada } from '@/components/comparar/NovaRodada'
import { ResultadoRodada } from '@/components/comparar/ResultadoRodada'

/** O andamento: a cada 1 s enquanto roda, a cada 4 s parado (para notar uma rodada começada por outro lado).
 * Quando a rodada termina, o histórico e o resultado dela são recarregados. */
function useAndamento() {
  const qc = useQueryClient()
  const rodava = useRef(false)
  return useQuery({
    queryKey: ['comparacao', 'andamento'],
    queryFn: async () => {
      const a = await api.comparacaoAndamento()
      if (rodava.current && !a.rodando) void qc.invalidateQueries({ queryKey: ['comparacao'], predicate: (q) => q.queryKey[1] !== 'andamento' })
      rodava.current = a.rodando
      return a
    },
    refetchInterval: (q) => (q.state.data?.rodando ? 1000 : 4000),
    staleTime: 0,
  })
}

function rotuloRodada(r: RodadaComparacao): string {
  const n = r.modelos.length
  return `${dataCurta(r.inicio_unix_ms)} · ${n} ${n === 1 ? 'modelo' : 'modelos'} · ${r.completa ? 'completa' : 'incompleta'}`
}

function Vazio() {
  return (
    <Card>
      <CardContent className="flex flex-col items-start gap-3 p-6 text-sm leading-relaxed">
        <Scale className="h-8 w-8 text-primary" aria-hidden="true" />
        <p className="text-base font-semibold">Nenhuma comparação ainda</p>
        <p className="max-w-3xl text-muted-foreground">
          Esta tela compara modelos no que o projeto usa, em 7 tipos de cenário: conversa de NPC em português, pergunta sobre imagem, decisão em JSON, Escolher
          (nível 2), ferramentas (calculadora e calendário), tradução e raciocínio — 50 ou mais cenários de cada. Cada cenário traz a resposta esperada e o motor
          confere sozinho, sem um modelo juiz, então a mesma rodada dá o mesmo resultado em qualquer máquina. O <b className="text-foreground">Gemma 4 E4B</b> é a
          base: cada outro modelo aparece como diferença para ele, em pontos de acerto e em tempo.
        </p>
        <p className="max-w-3xl text-muted-foreground">
          <b className="text-foreground">Aqui:</b> escolha os modelos abaixo e clique em Comparar. <b className="text-foreground">Na máquina final:</b> copie a pasta
          portable para lá, abra o app, baixe os mesmos modelos e rode a mesma comparação. No fim, traga a pasta da rodada (
          <code className="font-mono">dados\comparacoes\&lt;id&gt;</code>, com o <code className="font-mono">resultado.json</code>) e ponha em{' '}
          <code className="font-mono">dados\comparacoes</code> deste computador: ela aparece no seletor de rodadas.
        </p>
      </CardContent>
    </Card>
  )
}

export default function CompararPage() {
  const qc = useQueryClient()
  const { data: estado } = useEstado()
  const andamento = useAndamento()
  const catalogo = useQuery({ queryKey: ['comparacao', 'catalogo'], queryFn: api.comparacaoCatalogo, staleTime: 60_000 })
  const modelos = useQuery({ queryKey: ['comparacao', 'modelos'], queryFn: api.modelos, staleTime: 0 })
  const rodando = andamento.data?.rodando === true
  const historico = useQuery({ queryKey: ['comparacao', 'historico'], queryFn: api.comparacaoHistorico, refetchInterval: rodando ? 5000 : false, staleTime: 0 })
  const [escolhida, setEscolhida] = useState<string | null>(null)
  /** null = automático: aberto quando ainda não há rodada nenhuma */
  const [formAberto, setFormAberto] = useState<boolean | null>(null)
  const [erroPasta, setErroPasta] = useState('')

  const rodadas = useMemo(() => historico.data ?? [], [historico.data])
  // a escolhida, se ainda existe; senão a mais recente
  const atual = (escolhida && rodadas.some((r) => r.id === escolhida) ? escolhida : rodadas[0]?.id) ?? null
  const titulos = useMemo(() => new Map((catalogo.data?.tipos ?? []).map((t) => [t.tipo, t.titulo])), [catalogo.data])
  const semNada = historico.isSuccess && rodadas.length === 0 && !rodando
  const aberto = formAberto ?? rodadas.length === 0

  const aoIniciar = () => {
    setEscolhida(null)
    setFormAberto(false)
    void qc.invalidateQueries({ queryKey: ['comparacao'] })
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-xl font-semibold">
          <RotuloComAjuda {...AJUDA_MENU}>Comparar modelos</RotuloComAjuda>
        </h1>
        <span className="inline-flex items-center gap-1">
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              setErroPasta('')
              void api.abrirComparacoes().catch((e) => setErroPasta(mensagemDeErro(e)))
            }}
          >
            <FolderOpen className="h-4 w-4" /> Abrir a pasta das comparações
          </Button>
          <Ajuda {...AJUDA_PASTA} />
        </span>
      </div>
      {erroPasta && <p className="text-sm text-destructive">{erroPasta}</p>}

      {semNada && <Vazio />}

      {/* 1. nova rodada (recolhida quando já há resultados, para eles ficarem à vista) */}
      <Card>
        <CardHeader className="pb-2">
          <CardTitle className="text-base">
            <button
              type="button"
              aria-expanded={aberto}
              className="inline-flex items-center gap-1.5 rounded focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              onClick={() => setFormAberto(!aberto)}
            >
              {aberto ? <ChevronDown className="h-4 w-4" /> : <ChevronRight className="h-4 w-4" />}
              Nova rodada
            </button>
          </CardTitle>
        </CardHeader>
        {aberto && (
          <CardContent>
            {catalogo.error || modelos.error ? (
              <p className="text-sm text-destructive">Não deu para ler o catálogo da comparação: {mensagemDeErro(catalogo.error ?? modelos.error)}</p>
            ) : catalogo.data && modelos.data ? (
              <NovaRodada catalogo={catalogo.data} modelos={modelos.data} bloqueada={rodando} aoIniciar={aoIniciar} />
            ) : (
              <p className="text-sm text-muted-foreground">carregando os modelos e os cenários…</p>
            )}
          </CardContent>
        )}
      </Card>

      {/* 2. andamento */}
      {rodando && andamento.data && (
        <Card>
          <CardHeader className="pb-2">
            <CardTitle className="text-base">Rodada em andamento</CardTitle>
          </CardHeader>
          <CardContent>
            <Andamento a={andamento.data} titulos={titulos} />
          </CardContent>
        </Card>
      )}
      {andamento.error && <p className="text-sm text-destructive">Não deu para ler o andamento: {mensagemDeErro(andamento.error)}</p>}

      {/* 3. resultados */}
      {historico.error ? (
        <p className="text-sm text-destructive">Não deu para ler o histórico: {mensagemDeErro(historico.error)}</p>
      ) : historico.isLoading ? (
        <p className="text-sm text-muted-foreground">carregando o histórico…</p>
      ) : (
        rodadas.length > 0 &&
        atual && (
          <Card>
            <CardHeader className="flex flex-row flex-wrap items-center justify-between gap-3 space-y-0 pb-2">
              <CardTitle className="text-base">Resultados</CardTitle>
              <span className="inline-flex min-w-0 items-center gap-2">
                <span className="text-sm text-muted-foreground">
                  <RotuloComAjuda {...AJUDA_HISTORICO}>rodada</RotuloComAjuda>
                </span>
                <SelectField
                  value={atual}
                  onChange={setEscolhida}
                  className="w-[26rem] max-w-[calc(100vw-4rem)] toque:w-full"
                  options={rodadas.map((r) => ({
                    value: r.id,
                    label: rotuloRodada(r),
                    hint: `${textoMaquina(r.maquina)} · ${r.modelos.join(', ')} · ${r.id}`,
                  }))}
                  aria-label="Rodada"
                />
              </span>
            </CardHeader>
            <CardContent>
              <ResultadoRodada
                key={atual}
                id={atual}
                emAndamento={rodando && andamento.data?.id === atual}
                pastaDados={estado?.pasta_dados}
                titulos={titulos}
                aoApagar={() => setEscolhida(null)}
              />
            </CardContent>
          </Card>
        )
      )}
    </div>
  )
}
