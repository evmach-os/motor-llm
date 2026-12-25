// Escolher ou soltar um arquivo, lido como data URL.
import { useState } from 'react'
import { ImagePlus, X } from 'lucide-react'
import { Button } from '@evmach/ui'
import { bytes } from '@/lib/formato'

export interface Arquivo {
  nome: string
  tamanho: number
  url: string
}

function ler(f: File): Promise<Arquivo> {
  return new Promise((ok, falha) => {
    const r = new FileReader()
    r.onload = () => ok({ nome: f.name, tamanho: f.size, url: String(r.result) })
    r.onerror = () => falha(new Error('leitura'))
    r.readAsDataURL(f)
  })
}

export function CampoArquivo({ rotulo, dica, aceita, atual, aoMudar, previa }: { rotulo: string; dica: string; aceita: string; atual: Arquivo | null; aoMudar: (a: Arquivo | null) => void; previa?: boolean }) {
  const [erro, setErro] = useState('')
  const pegar = async (f: File | undefined) => {
    setErro('')
    if (!f) return
    if (f.size > 100 << 20) return setErro('Até 100 MB.')
    try {
      aoMudar(await ler(f))
    } catch {
      setErro('Não deu para ler o arquivo.')
    }
  }
  return (
    <div className="space-y-1">
      <p className="text-sm font-medium">{rotulo}</p>
      {atual ? (
        <div className="flex items-center gap-3 rounded-md border border-border p-2">
          {previa && <img src={atual.url} alt="A imagem escolhida" className="h-24 w-24 rounded object-contain" />}
          <div className="min-w-0 text-sm">
            <p className="truncate">{atual.nome}</p>
            <p className="text-xs text-muted-foreground">{bytes(atual.tamanho)}</p>
          </div>
          <Button size="sm" variant="ghost" className="ml-auto" aria-label={`Tirar ${atual.nome}`} onClick={() => aoMudar(null)}>
            <X className="h-4 w-4" />
          </Button>
        </div>
      ) : (
        <label
          className="flex cursor-pointer flex-col items-center gap-1 rounded-md border border-dashed border-border p-5 text-sm text-muted-foreground hover:bg-muted/40"
          onDragOver={(e) => e.preventDefault()}
          onDrop={(e) => {
            e.preventDefault()
            void pegar(e.dataTransfer.files[0])
          }}
        >
          <ImagePlus className="h-5 w-5" /> clique ou solte o arquivo aqui
          <span className="text-xs">{dica}</span>
          <input type="file" accept={aceita} className="sr-only" aria-label={rotulo} onChange={(e) => void pegar(e.target.files?.[0])} />
        </label>
      )}
      {erro && <p className="text-sm text-destructive">{erro}</p>}
    </div>
  )
}
