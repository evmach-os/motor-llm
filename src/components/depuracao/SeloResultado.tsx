// O selo do resultado de um pedido (ok, erro, cancelada, tempo esgotado, limite do provedor, falta de aceite).
import { Loader2 } from 'lucide-react'
import { Badge } from '@evmach/ui'
import type { ResultadoPedido } from '@/api/tipos'
import { RESULTADOS } from '@/lib/medidas'

export function SeloResultado({ r, erro }: { r: ResultadoPedido | null; erro?: string }) {
  if (r === null)
    return (
      <Badge variant="info">
        <Loader2 className="h-3 w-3 animate-spin" /> rodando
      </Badge>
    )
  const x = RESULTADOS[r] ?? RESULTADOS.erro
  return (
    <Badge variant="outline" className={x.classe} title={erro || x.explicacao}>
      {x.rotulo}
    </Badge>
  )
}
