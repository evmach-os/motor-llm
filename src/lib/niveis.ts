// Os níveis dos modelos locais. Os limites são os do motor (`nucleo/src/nivel.rs`).
import type { SelectFieldOption } from '@evmach/ui'
import type { UsoLocal } from '@/api/tipos'

export const NIVEIS = [
  { id: 'baixo', nome: 'baixo', limite: 'menos de 2,5 GB' },
  { id: 'medio', nome: 'médio', limite: 'menos de 5 GB' },
  { id: 'alto', nome: 'alto', limite: 'menos de 16 GB' },
] as const

export const CABE: Record<UsoLocal['cabe'], { texto: string; classe: string }> = {
  agora: { texto: 'cabe nesta máquina', classe: 'text-success' },
  se_liberar: { texto: 'cabe, mas falta memória livre agora', classe: 'text-warning' },
  nao: { texto: 'não cabe nesta máquina', classe: 'text-destructive' },
}

/** As escolhas por nível. Um nível sem modelo aparece como vazio. `locais`: os que dá para usar (já baixados). */
export function opcoesDeNivel(locais: { nome: string; uso?: UsoLocal | null }[]): SelectFieldOption[] {
  return [
    { value: '@automatico', label: 'automático', hint: 'o maior nível que cabe na memória livre' },
    ...NIVEIS.map((n) => {
      const nomes = locais.filter((m) => m.uso?.nivel === n.id).map((m) => m.nome)
      return { value: `@${n.id}`, label: `nível ${n.nome} (${n.limite})`, hint: nomes.length > 0 ? nomes.join(', ') : 'vazio: nenhum modelo baixado' }
    }),
  ]
}
