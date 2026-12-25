// O nível de um modelo local (baixo, médio, alto), o pico de memória e se cabe nesta máquina.
import { Badge } from '@evmach/ui'
import type { UsoLocal } from '@/api/tipos'
import { bytes } from '@/lib/formato'
import { CABE, NIVEIS } from '@/lib/niveis'

export function SeloNivel({ uso }: { uso?: UsoLocal | null }) {
  if (!uso) return null
  const nivel = NIVEIS.find((n) => n.id === uso.nivel)
  const cabe = CABE[uso.cabe]
  return (
    <p className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
      <Badge variant="outline" title={nivel ? `até ${nivel.limite} de VRAM e de RAM` : 'passa de 16 GB de VRAM ou de RAM'}>
        {nivel ? `nível ${nivel.nome}` : 'acima do nível alto'}
      </Badge>
      <span>
        pico {uso.medido ? 'medido' : 'estimado'}: {uso.bytes_vram > 0 && `${bytes(uso.bytes_vram)} de VRAM + `}
        {bytes(uso.bytes_ram)} de RAM
      </span>
      <span className={cabe.classe}>{cabe.texto}</span>
    </p>
  )
}
