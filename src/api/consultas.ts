// Consultas do React Query compartilhadas pelas telas.
import { useCallback } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useSearchParams } from 'react-router-dom'
import { api } from './cliente'

/** O retrato do motor (modelos, memória, placas, acessos), atualizado a cada 1,5 s. */
export function useEstado() {
  return useQuery({ queryKey: ['estado'], queryFn: api.estado, refetchInterval: 1500 })
}

export function useConfig() {
  return useQuery({ queryKey: ['config'], queryFn: api.config })
}

/** O estado online (consentimento, provedores com a chave mascarada, modelos adicionados). */
export function useOnline() {
  return useQuery({ queryKey: ['online'], queryFn: api.online, refetchInterval: 5000 })
}

/** O padrão de cada função (texto, transcrição, voz, 3D). */
export function usePadroes() {
  return useQuery({ queryKey: ['padroes'], queryFn: api.padroes, refetchInterval: 5000 })
}

/** Texto → voz: modelos, provedores e vozes. */
export function useVoz(ligado = true) {
  return useQuery({ queryKey: ['voz'], queryFn: api.voz, refetchInterval: 5000, enabled: ligado })
}

/** Os testes que andam e os últimos resultados, por `funcao:id`. */
export function useTestes() {
  return useQuery({ queryKey: ['testes'], queryFn: api.testes, refetchInterval: (q) => (Object.keys(q.state.data?.andando ?? {}).length ? 1000 : 10_000) })
}

const andandoBaixavel = (b: { estado: string }) => ['na_fila', 'baixando', 'conferindo'].includes(b.estado)

/** Os modelos de todas as funções: os prontos, os baixando e os que dá para baixar. */
export function useBaixaveis() {
  return useQuery({
    queryKey: ['baixaveis'],
    queryFn: () => api.baixaveis(),
    refetchInterval: (q) => (q.state.data?.modelos.some(andandoBaixavel) ? 1000 : 10_000),
  })
}

/** A aba de uma tela: a do endereço (`?aba=`, ou outro `parametro`), senão a última usada (guardada no motor), senão a primeira.
 * `undefined` = ainda lendo a preferência (a tela espera, para não piscar a aba errada). */
export function useAba<T extends string>(chave: string, abas: readonly T[], parametro = 'aba'): [T | undefined, (v: string) => void] {
  const qc = useQueryClient()
  const [busca, setBusca] = useSearchParams()
  const { data, isError } = useQuery({ queryKey: ['tela'], queryFn: api.preferencias, staleTime: Infinity })
  const valida = (v: string | null | undefined): T | undefined => abas.find((a) => a === v)
  const aba = valida(busca.get(parametro)) ?? (data || isError ? (valida(data?.[chave]) ?? abas[0]) : undefined)
  const mudar = useCallback(
    (v: string) => {
      // os outros parâmetros do endereço (a tarefa escolhida…) ficam
      setBusca(
        (b) => {
          const n = new URLSearchParams(b)
          n.set(parametro, v)
          return n
        },
        { replace: true },
      )
      qc.setQueryData<Record<string, string>>(['tela'], (p) => ({ ...p, [chave]: v }))
      // não lembrar a aba não atrapalha o uso: sem mensagem de erro
      void api.gravarPreferencias({ [chave]: v }).catch(() => undefined)
    },
    [chave, parametro, qc, setBusca],
  )
  return [aba, mudar]
}
