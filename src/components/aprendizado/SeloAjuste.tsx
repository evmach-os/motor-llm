// O selo de "ajuste manual": aparece onde quer que um ajuste da pessoa tenha mudado (ou possa mudar) uma escolha.
import { Hand } from 'lucide-react'
import { Badge } from '@evmach/ui'
import type { Ajuste, AjustesTarefa } from '@/api/tipos'
import { comSinal } from './formato'

export function textoAjuste(a: Ajuste): string {
  if (a.tipo === 'somar') return `soma ${comSinal(a.valor)}`
  if (a.tipo === 'travar') return `travada em ${comSinal(a.valor)}`
  return a.tipo === 'forcar' ? 'forçada' : 'proibida'
}

/** O ajuste de uma opção, como está agora. */
export function SeloAjuste({ opcao, ajustes }: { opcao: string; ajustes?: AjustesTarefa }) {
  const a = ajustes?.opcoes[opcao]
  if (!a) return null
  return (
    <Badge variant="outline" className="border-warning/40 bg-warning-muted text-warning" title="Ajuste manual: o valor aprendido continua guardado e volta ao tirar o ajuste (aba Ajustes)">
      <Hand className="h-3 w-3" /> {textoAjuste(a)}
    </Badge>
  )
}

/** Os ajustes que valeram numa decisão, como ficaram gravados nela. */
export function SelosDaDecisao({ ajustes }: { ajustes: string[] }) {
  if (!ajustes.length) return null
  return (
    <span className="inline-flex flex-wrap gap-1">
      {ajustes.map((a) => (
        <Badge key={a} variant="outline" className="border-warning/40 bg-warning-muted text-warning" title="Ajuste manual que valeu nesta decisão">
          <Hand className="h-3 w-3" /> {a}
        </Badge>
      ))}
    </span>
  )
}
