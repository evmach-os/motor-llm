// Como pedir: muda com o que se gera e com o modelo escolhido.
import { useState } from 'react'
import { Check, Copy, Lightbulb } from 'lucide-react'
import { Button } from '@evmach/ui'
import type { Tipo3d } from '@/api/tipos'
import { dicas, EXEMPLOS, imagemPara } from '@/lib/dicas3d'

export function Dicas({ tipo, local, semTextura, variasFotos, pedeTexto, aoUsar }: { tipo: Tipo3d; local: boolean; semTextura: boolean; variasFotos: boolean; pedeTexto: boolean; aoUsar: (texto: string) => void }) {
  const [copiado, setCopiado] = useState('')
  const deFrente = local && (semTextura || variasFotos)
  const prompt = imagemPara(deFrente)
  const copiar = async () => {
    try {
      await navigator.clipboard.writeText(prompt)
      setCopiado(prompt)
    } catch {
      setCopiado('')
    }
  }
  return (
    <details className="rounded-md border border-border p-3 text-sm">
      <summary className="cursor-pointer font-medium">
        <Lightbulb className="mr-1 inline h-4 w-4" /> {tipo === 'imagem' ? 'Dicas: como preparar a imagem' : 'Dicas: como escrever o pedido'}
      </summary>
      <div className="mt-2 space-y-3">
        {tipo === 'texto' && !local && <p className="text-muted-foreground">Os modelos deste computador partem de uma imagem. Texto direto para 3D só com um provedor online.</p>}
        <ul className="list-disc space-y-1 pl-5">
          {dicas(tipo, local, semTextura, variasFotos).map((d) => (
            <li key={d}>{d}</li>
          ))}
        </ul>
        {pedeTexto && tipo !== 'imagem' && (
          <div className="space-y-1">
            <p className="font-medium">Exemplos (clique para usar)</p>
            {EXEMPLOS[tipo].map((e) => (
              <button key={e} type="button" className="block w-full rounded-md border border-border p-2 text-left text-muted-foreground hover:bg-muted/40" onClick={() => aoUsar(e)}>
                {e}
              </button>
            ))}
          </div>
        )}
        {tipo === 'imagem' && (
          <div className="space-y-1">
            <p className="font-medium">Não tem a imagem? Peça a uma IA de imagens</p>
            <p className="rounded-md border border-border bg-muted/40 p-2 text-muted-foreground">{prompt}</p>
            <div className="flex flex-wrap items-center gap-2">
              <Button size="sm" variant="outline" onClick={() => void copiar()}>
                {copiado === prompt ? <Check className="h-4 w-4" /> : <Copy className="h-4 w-4" />} {copiado === prompt ? 'Copiado' : 'Copiar'}
              </Button>
              <span className="text-xs text-muted-foreground">Troque o trecho entre colchetes pelo seu objeto.</span>
            </div>
          </div>
        )}
      </div>
    </details>
  )
}
