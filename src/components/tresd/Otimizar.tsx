// Otimizar para jogo (docs/OTIMIZAR-3D.md): a versão leve de uma peça pronta ou de um .glb da pessoa, e a comparação lado
// a lado com a original.
import { Suspense, lazy, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { Feather, Loader2 } from 'lucide-react'
import { Button, CheckboxField, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, Field, SelectField } from '@evmach/ui'
import { api, mensagemDeErro, urlArquivo3d } from '@/api/cliente'
import type { Otimizacao3d, Tarefa3d, Uso3d } from '@/api/tipos'
import { bytes } from '@/lib/formato'
import { CampoArquivo, type Arquivo } from './CampoArquivo'

const Visualizador = lazy(() => import('./Visualizador'))

const USOS: { id: Uso3d; nome: string; para: string }[] = [
  { id: 'perto', nome: 'Perto', para: 'arma na mão, item examinado; textura até 2048' },
  { id: 'normal', nome: 'Normal', para: 'objetos do cenário; textura até 1024' },
  { id: 'longe', nome: 'Longe', para: 'muitos ao fundo; textura até 512' },
]
const SEMELHANCAS = [
  { value: '0.99', label: '99%', hint: 'mais leve; de perto dá para notar' },
  { value: '0.995', label: '99,5% (recomendado)', hint: 'a olho nu, parece a mesma peça' },
  { value: '0.999', label: '99,9%', hint: 'bem mais triângulos, pouca diferença visível; leva alguns minutos' },
]
const porcento = (n: number) => `${(Math.floor(n * 10_000) / 100).toLocaleString('pt-BR', { minimumFractionDigits: 2 })}%`
const inteiro = (n: number) => n.toLocaleString('pt-BR')

/** As opções e o botão. `criar` começa uma versão; com mais de um uso, uma tarefa para cada. */
function useOtimizar(criar: (uso: Uso3d, semelhanca: number) => Promise<Tarefa3d>, aoCriar: (id: string) => void) {
  const qc = useQueryClient()
  const [usos, setUsos] = useState<Uso3d[]>(['normal'])
  const [semelhanca, setSemelhanca] = useState('0.995')
  const [erro, setErro] = useState('')
  const [ocupado, setOcupado] = useState(false)
  const comecar = async () => {
    setErro('')
    setOcupado(true)
    try {
      let primeira = ''
      for (const u of USOS.filter((x) => usos.includes(x.id))) {
        const t = await criar(u.id, Number(semelhanca))
        primeira ||= t.id
      }
      aoCriar(primeira)
      return true
    } catch (e) {
      setErro(mensagemDeErro(e))
      return false
    } finally {
      setOcupado(false)
      await qc.invalidateQueries({ queryKey: ['3d'] })
    }
  }
  const opcoes = (
    <div className="space-y-4">
      <fieldset className="space-y-2">
        <legend className="mb-1 text-sm font-medium">De que distância o objeto será visto? Marque uma ou mais.</legend>
        {USOS.map((u) => (
          <div key={u.id}>
            <CheckboxField label={u.nome} checked={usos.includes(u.id)} onChange={(v) => setUsos((x) => (v ? [...x, u.id] : x.filter((y) => y !== u.id)))} />
            <p className="ml-6 text-xs text-muted-foreground">{u.para}</p>
          </div>
        ))}
      </fieldset>
      <Field label="quanto precisa ficar igual">
        <SelectField value={semelhanca} onChange={setSemelhanca} options={SEMELHANCAS} aria-label="Quanto precisa ficar igual" />
      </Field>
      {erro && <p className="text-sm text-destructive">{erro}</p>}
    </div>
  )
  return { opcoes, comecar, ocupado, pode: usos.length > 0 && !ocupado }
}

export function OtimizarPeca({ t, aoFechar, aoCriar }: { t: Tarefa3d; aoFechar: () => void; aoCriar: (id: string) => void }) {
  const { opcoes, comecar, ocupado, pode } = useOtimizar((uso, s) => api.otimizar3d(t.id, uso, s), aoCriar)
  return (
    <Dialog open onOpenChange={(v) => !v && aoFechar()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Otimizar para jogo</DialogTitle>
          <DialogDescription>
            Reduz os triângulos e guarda o detalhe nas texturas, procurando a menor malha que ainda fica igual. Cada versão leva perto de um minuto. A peça original não muda.
          </DialogDescription>
        </DialogHeader>
        {opcoes}
        <DialogFooter>
          <Button variant="outline" onClick={aoFechar}>
            Cancelar
          </Button>
          <Button disabled={!pode} onClick={() => void comecar().then((ok) => ok && aoFechar())}>
            {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <Feather className="h-4 w-4" />} Otimizar
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

export function OtimizarArquivo({ aoCriar }: { aoCriar: (id: string) => void }) {
  const [malha, setMalha] = useState<Arquivo | null>(null)
  const { opcoes, comecar, ocupado, pode } = useOtimizar((uso, s) => api.otimizarArquivo3d(malha?.url ?? '', malha?.nome.replace(/\.glb$/i, '') ?? '', uso, s), aoCriar)
  return (
    <>
      <p className="text-sm text-muted-foreground">
        Para um modelo seu. Se ele foi gerado aqui, use o botão “Otimizar para jogo” da própria peça. Vale para objetos parados e opacos: sem esqueleto, animação ou transparência.
      </p>
      <CampoArquivo rotulo="Modelo (.glb)" dica="glTF binário, até 100 MB" aceita=".glb,model/gltf-binary" atual={malha} aoMudar={setMalha} />
      {opcoes}
      <Button disabled={!pode || !malha} onClick={() => void comecar()}>
        {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <Feather className="h-4 w-4" />} Otimizar
      </Button>
    </>
  )
}

/** A original e a leve, girando juntas, com a nota e os números. */
export function Comparacao({ t, o }: { t: Tarefa3d; o: Otimizacao3d }) {
  const [aramado, setAramado] = useState(false)
  const [formas, setFormas] = useState<boolean>()
  const [grupo] = useState(() => new EventTarget())
  const depois = t.resumo?.triangulos ?? 0
  const pedida = t.pedido.semelhanca ?? 0.995
  const linhas: [string, string, string][] = [
    ['triângulos', inteiro(o.antes_triangulos), inteiro(depois)],
    ['arquivo', bytes(o.antes_bytes), bytes(t.bytes)],
    ['textura', o.antes_textura ? `${o.antes_textura} px` : 'sem textura', `${o.textura} px`],
  ]
  const lados = [
    { nome: 'Original', arquivo: 'entrada.glb' },
    { nome: `Versão leve (${USOS.find((u) => u.id === t.pedido.uso)?.nome.toLowerCase()})`, arquivo: 'modelo.glb' },
  ]
  return (
    <div className="space-y-3">
      <p className="text-sm">
        <strong className="text-lg tabular-nums">{porcento(o.imagem)}</strong> igual à original, com <strong>{depois ? inteiro(Math.round(o.antes_triangulos / depois)) : '—'}× menos triângulos</strong>.
      </p>
      {!o.alcancou && <p className="text-sm text-warning">Não chegou nos {porcento(pedida)} pedidos: este é o melhor resultado com até 60 mil triângulos. Compare abaixo antes de usar, ou peça uma semelhança menor.</p>}
      <div className="grid gap-3 lg:grid-cols-2">
        {lados.map((l) => (
          <div key={l.arquivo} className="min-w-0 space-y-1">
            <p className="text-xs text-muted-foreground">{l.nome}</p>
            <Suspense fallback={<p className="text-sm text-muted-foreground">abrindo o visualizador…</p>}>
              <Visualizador url={urlArquivo3d(t.id, l.arquivo)} aramado={aramado} formas={formas} grupo={grupo} />
            </Suspense>
          </div>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-4 text-xs text-muted-foreground">
        arraste um para girar os dois · roda para aproximar
        <CheckboxField label="destacar o relevo" checked={formas ?? !o.antes_textura} onChange={setFormas} />
        <CheckboxField label="ver a malha" checked={aramado} onChange={setAramado} />
      </div>
      <table className="w-full text-sm">
        <thead className="text-left text-xs text-muted-foreground">
          <tr>
            <th className="py-1 font-normal" />
            <th className="font-normal">original</th>
            <th className="font-normal">versão leve</th>
          </tr>
        </thead>
        <tbody className="tabular-nums">
          {linhas.map(([n, a, d]) => (
            <tr key={n} className="border-t border-border">
              <td className="py-1 text-muted-foreground">{n}</td>
              <td>{a}</td>
              <td>{d}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="text-xs text-muted-foreground">
        A nota vem de fotos das duas, de 26 ângulos e com a mesma luz, no tamanho em que o objeto aparece nesse uso. Contorno {porcento(o.contorno)} igual; o ponto que mais saiu do lugar andou{' '}
        {(o.desvio * 100).toLocaleString('pt-BR', { maximumFractionDigits: 2 })}% do tamanho do objeto.
      </p>
    </div>
  )
}
