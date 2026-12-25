// O caminho das outras telas para baixar e configurar os modelos delas.
import { Link } from 'react-router-dom'
import { Boxes } from 'lucide-react'
import { Button } from '@evmach/ui'
import type { Aba } from './abas'

export function AtalhoModelos({ aba, online = false, falta }: { aba: Aba; online?: boolean; falta?: string }) {
  return (
    <div className="flex flex-wrap items-center gap-3">
      {falta && <p className="text-sm text-warning">{falta}</p>}
      <Button asChild variant={falta ? 'default' : 'outline'} size="sm">
        <Link to={`/modelos?aba=locais&funcao=${aba}`}>
          <Boxes className="h-4 w-4" /> Gerenciar modelos
        </Link>
      </Button>
      {online && (
        <Button asChild variant="outline" size="sm">
          <Link to={`/modelos?aba=online&funcao=${aba}`}>Provedores online</Link>
        </Button>
      )}
    </div>
  )
}
