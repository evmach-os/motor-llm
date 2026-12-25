// "Agora": a decisão mais recente da tarefa, ao vivo. Só consulta com esta aba aberta e a janela visível (o React Query
// para sozinho quando a janela some; a aba fechada desmonta o componente).
import { useQuery } from '@tanstack/react-query'
import { api, mensagemDeErro } from '@/api/cliente'
import { PartesRecompensa, SeloEstado } from './DecisoesTabela'
import { comSinal, dataHora, haQuanto } from './formato'
import { Porque } from './Porque'
import { BarrasOpcoes } from './BarrasOpcoes'

export function Agora({ modelo, tarefa, agora }: { modelo: string; tarefa: string; agora: number }) {
  const { data, error } = useQuery({
    queryKey: ['aprendizado', 'agora', modelo, tarefa],
    queryFn: () => api.aprendizadoTarefa(modelo, tarefa, 1),
    refetchInterval: 1000,
    refetchIntervalInBackground: false,
  })
  if (error) return <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>
  if (!data) return <p className="text-sm text-muted-foreground">carregando…</p>
  const d = data.ultimas[0]
  if (!d) return <p className="text-sm text-muted-foreground">Nenhuma decisão nesta tarefa ainda. Ela aparece aqui assim que o programa pedir uma escolha.</p>
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2 text-sm">
        <span>escolheu</span>
        <code className="font-mono text-lg font-semibold">{d.escolhida}</code>
        <span className="text-muted-foreground" title={dataHora(d.instante_unix_ms)}>
          {haQuanto(d.instante_unix_ms, agora)}
        </span>
        <SeloEstado estado={d.estado} />
        {d.estado === 'aprendida' && <span className="tabular-nums">recompensa {comSinal(d.recompensa)}</span>}
      </div>
      <p className="whitespace-pre-wrap rounded-md border border-border bg-muted/40 p-2 text-sm">{d.situacao || '(sem texto da situação)'}</p>
      <PartesRecompensa partes={d.partes} />
      <div className="grid gap-6 xl:grid-cols-2">
        <Porque d={d} />
        <BarrasOpcoes final={d.probabilidades} llm={d.probabilidades_llm} escolhida={d.escolhida} explorou={d.explorou} className="min-w-0" />
      </div>
    </div>
  )
}
