// Cabelo em tiras, para jogo (docs/CABELO.md): pedir as versões de uma peça que seja só o cabelo e ver o que saiu.
import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { Loader2, Wind } from 'lucide-react'
import { Button, CheckboxField, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { DetalheTiras, Tarefa3d, Tiras3d } from '@/api/tipos'

const VERSOES: { id: DetalheTiras; nome: string; para: string }[] = [
  { id: 'detalhado', nome: 'Detalhado', para: 'personagem principal, visto de perto; até 24 mil triângulos, textura 2048' },
  { id: 'leve', nome: 'Leve', para: 'figurantes e computadores fracos; até 5 mil triângulos, textura 1024' },
]

export function VirarTiras({ t, aoFechar, aoCriar }: { t: Tarefa3d; aoFechar: () => void; aoCriar: (id: string) => void }) {
  const qc = useQueryClient()
  const [quais, setQuais] = useState<DetalheTiras[]>(['detalhado'])
  const [erro, setErro] = useState('')
  const [ocupado, setOcupado] = useState(false)
  const comecar = async () => {
    setErro('')
    setOcupado(true)
    try {
      let primeira = ''
      for (const v of VERSOES.filter((x) => quais.includes(x.id))) {
        const nova = await api.tirasDeCabelo(t.id, v.id)
        primeira ||= nova.id
      }
      aoCriar(primeira)
      aoFechar()
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setOcupado(false)
      await qc.invalidateQueries({ queryKey: ['3d'] })
    }
  }
  return (
    <Dialog open onOpenChange={(v) => !v && aoFechar()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Cabelo em tiras</DialogTitle>
          <DialogDescription>
            Troca a malha cheia por tiras com fios transparentes e ossos para balançar, como nos jogos. A peça precisa ser <strong>só o cabelo</strong>, em pé e de frente. Usa o Blender deste computador, sem abrir janela. A peça original não muda.
          </DialogDescription>
        </DialogHeader>
        <fieldset className="space-y-2">
          <legend className="mb-1 text-sm font-medium">Marque uma ou as duas versões.</legend>
          {VERSOES.map((v) => (
            <div key={v.id}>
              <CheckboxField label={v.nome} checked={quais.includes(v.id)} onChange={(s) => setQuais((x) => (s ? [...x, v.id] : x.filter((y) => y !== v.id)))} />
              <p className="ml-6 text-xs text-muted-foreground">{v.para}</p>
            </div>
          ))}
        </fieldset>
        <p className="text-xs text-muted-foreground">Liso e ondulado saem melhor. Trança, coque e cacho fechado costumam precisar de retoque no Blender.</p>
        {erro && <p className="text-sm text-destructive">{erro}</p>}
        <DialogFooter>
          <Button variant="outline" onClick={aoFechar}>
            Cancelar
          </Button>
          <Button disabled={!quais.length || ocupado} onClick={() => void comecar()}>
            {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <Wind className="h-4 w-4" />} Fazer as tiras
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

export function ResumoTiras({ t, r }: { t: Tarefa3d; r: Tiras3d }) {
  const n = (x: number) => x.toLocaleString('pt-BR')
  return (
    <div className="space-y-1 text-sm">
      <p>
        <strong>{n(r.tiras)} tiras</strong> ({t.pedido.detalhe}), de {n(r.antes_triangulos)} para {n(t.resumo?.triangulos ?? 0)} triângulos, textura {r.textura} px.
      </p>
      <p className="text-muted-foreground">{r.correntes ? `${r.ossos} ossos: ${r.correntes} grupos de mechas para a física do jogo balançar.` : 'Cabelo curto: um osso só, para prender à cabeça.'}</p>
      {r.cobertura < 0.9 && <p className="text-warning">As tiras cobriram {Math.round(r.cobertura * 100)}% da peça: procure buracos antes de usar. Pode ser que ela não seja só um cabelo.</p>}
    </div>
  )
}
