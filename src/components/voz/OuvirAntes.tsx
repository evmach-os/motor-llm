// O último passo de uma voz nova: ouvir uma frase de cada emoção. Uma tomada ruim aparece só em algumas emoções.
import { useState } from 'react'
import { Button } from '@evmach/ui'
import type { EstadoVoz, VozSalva } from '@/api/tipos'
import { Tomadas } from '@/components/voz/Tomadas'

export function OuvirAntes({ voz, estado, aoFechar }: { voz: VozSalva; estado: EstadoVoz; aoFechar: () => void }) {
  const [ouvidas, setOuvidas] = useState<string[]>([])
  // a versão de agora: escolher uma tomada muda a voz
  const atual = estado.vozes.find((v) => v.id === voz.id) ?? voz
  const faltam = estado.emocoes.filter((e) => (atual.referencias[e] ?? []).length > 0 && !ouvidas.includes(e))
  return (
    <div className="space-y-3">
      <p className="text-sm">
        A voz <b>{atual.nome}</b> está salva. Antes de concluir, ouça uma frase de cada emoção: às vezes uma sai picotada ou aguda e as outras não. Se acontecer, clique em <b>Outra tomada</b>.
      </p>
      <Tomadas voz={atual} estado={estado} aoOuvir={(e) => setOuvidas((l) => (l.includes(e) ? l : [...l, e]))} />
      <div className="flex flex-wrap items-center justify-end gap-3">
        {faltam.length > 0 && <span className="text-sm text-muted-foreground">Falta ouvir: {faltam.join(', ')}.</span>}
        {faltam.length > 0 && (
          <Button variant="ghost" onClick={aoFechar}>
            Ouvir depois
          </Button>
        )}
        <Button disabled={faltam.length > 0} onClick={aoFechar}>
          Concluir
        </Button>
      </div>
    </div>
  )
}
