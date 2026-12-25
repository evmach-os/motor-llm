// O que se faz com uma imagem pronta, da galeria ou do computador: tirar o fundo, tirar um objeto, separar o cabelo e levar para o 3D.
import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { useNavigate } from 'react-router-dom'
import { Box, Eraser, ImagePlus, Scissors, Split, X } from 'lucide-react'
import { Button, Card, CardContent, CardHeader, CardTitle, Input } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { ModeloImagem, PedidoImagem } from '@/api/tipos'
import { lerImagem, tamanhoPara, type Entrada } from '@/components/imagens/pedido'

const vazio: PedidoImagem = { modelo: '', modo: 'recorte', positivo: '', negativo: '', largura: 0, altura: 0, passos: 0, guia: 0, forca: 0, semente: null, quantidade: 1, prioridade: 0 }

/** O que o modelo de edição recebe: em inglês, a língua em que ele mais acerta; o objeto fica como a pessoa escreveu. */
const pedidoDeRemocao = (oque: string) => `Remove this from the image: ${oque}. Fill the area naturally with the background that would be behind it. Keep everything else exactly the same.`

/** Um personagem em duas imagens, para cada parte virar uma peça 3D: gerado junto, o cabelo gruda na cabeça e nos ombros. */
const SEPARAR = [
  {
    nome: 'Personagem sem cabelo',
    pedido:
      'Remove all the hair from the head of this character, including any hair falling over the face, neck, shoulders and back. The head becomes completely bald, with a smooth scalp and a natural head shape. Fill in the ears, neck, shoulders and clothes that the hair was covering. Keep the same face, eyebrows, clothes, pose, proportions, camera angle and art style. Plain white background, soft even light, no shadows on the floor.',
  },
  {
    nome: 'Só o cabelo',
    pedido:
      'Show only the hair of this character, as a complete wig floating on its own. No head, no face, no ears, no neck, no body, no clothes, no mannequin and no stand. Keep the same hairstyle, length, color, camera angle and art style, with thick, well-defined locks. The whole hair is visible, centered and fills most of the frame. Plain white background, soft even light, no shadows.',
  },
]

export function Ferramentas({ pegar, modelos, aoCriar }: { pegar: () => Promise<Entrada>; modelos: ModeloImagem[]; aoCriar: (id: string) => void }) {
  const qc = useQueryClient()
  const navegar = useNavigate()
  const [erro, setErro] = useState('')
  const [ocupado, setOcupado] = useState(false)
  const [oque, setOque] = useState<string | null>(null)
  const [separar, setSeparar] = useState(false)
  // o de edição é o melhor nisso e o mais livre; sem ele, qualquer um que edite
  const editam = modelos.filter((m) => m.referencias > 0)
  const editor = editam.find((m) => m.baixado && m.id === 'qwen-image-edit-2511') ?? editam.find((m) => m.baixado)
  const fazer = async (f: (e: Entrada) => Promise<void>) => {
    setErro('')
    setOcupado(true)
    try {
      await f(await pegar())
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setOcupado(false)
    }
  }
  const criar = async (p: PedidoImagem, e: Entrada) => {
    const t = await api.criarImagem(p, [e.url])
    await qc.invalidateQueries({ queryKey: ['imagens'] })
    aoCriar(t.id)
  }
  const editar = (e: Entrada, m: ModeloImagem, positivo: string) => criar({ ...vazio, modelo: m.id, modo: 'referencia', positivo, ...tamanhoPara(e, m) }, e)
  const semEditor = <p className="text-sm text-muted-foreground">Para isso, baixe um modelo que edita imagens. O recomendado é o {editam.find((m) => m.id === 'qwen-image-edit-2511')?.nome ?? 'Qwen-Image Edit'}.</p>
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap gap-2">
        <Button variant="outline" disabled={ocupado} title="Salva uma cópia em PNG com o fundo transparente" onClick={() => void fazer((e) => criar(vazio, e))}>
          <Scissors className="h-4 w-4" /> Remover fundo
        </Button>
        <Button variant="outline" disabled={ocupado} aria-expanded={oque !== null} onClick={() => (setSeparar(false), setOque(oque === null ? '' : null))}>
          <Eraser className="h-4 w-4" /> Remover objeto
        </Button>
        <Button variant="outline" disabled={ocupado} aria-expanded={separar} title="Personagem e cabelo em duas imagens, para virarem duas peças 3D" onClick={() => (setOque(null), setSeparar(!separar))}>
          <Split className="h-4 w-4" /> Separar cabelo
        </Button>
        <Button variant="outline" disabled={ocupado} title="Abre Modelos 3D com esta imagem" onClick={() => void fazer(async (e) => navegar('/3d', { state: { imagem: { nome: e.nome, url: e.url } } }))}>
          <Box className="h-4 w-4" /> Virar 3D
        </Button>
      </div>
      {oque !== null &&
        (editor ? (
          <form
            className="flex flex-wrap items-center gap-2"
            onSubmit={(ev) => {
              ev.preventDefault()
              void fazer(async (e) => {
                await editar(e, editor, pedidoDeRemocao(oque.trim()))
                setOque(null)
              })
            }}
          >
            <Input autoFocus className="min-w-0 flex-1" aria-label="O que tirar da imagem" placeholder="o que tirar? ex.: a placa em cima da porta" value={oque} onChange={(ev) => setOque(ev.target.value)} />
            <Button type="submit" disabled={ocupado || !oque.trim()}>
              Remover
            </Button>
            <p className="w-full text-xs text-muted-foreground">Usa o {editor.nome}. A imagem original fica como está.</p>
          </form>
        ) : (
          semEditor
        ))}
      {separar &&
        (editor ? (
          <div className="flex flex-wrap items-center gap-2">
            {SEPARAR.map((s) => (
              <Button key={s.nome} size="sm" disabled={ocupado} onClick={() => void fazer((e) => editar(e, editor, s.pedido))}>
                {s.nome}
              </Button>
            ))}
            <p className="w-full text-xs text-muted-foreground">Gere as duas a partir desta mesma imagem e use Virar 3D em cada uma. Usa o {editor.nome}. A imagem original fica como está.</p>
          </div>
        ) : (
          semEditor
        ))}
      {erro && <p className="text-sm text-destructive">{erro}</p>}
    </div>
  )
}

/** As mesmas ferramentas para uma imagem do computador. */
export function FerramentasDoArquivo({ modelos, aoCriar }: { modelos: ModeloImagem[]; aoCriar: (id: string) => void }) {
  const [e, setE] = useState<Entrada | null>(null)
  const [erro, setErro] = useState('')
  const abrir = async (f: File | undefined) => {
    setErro('')
    if (!f) return
    try {
      setE(await lerImagem(f, f.name))
    } catch {
      setErro('Não deu para abrir esta imagem.')
    }
  }
  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">Mexer numa imagem sua</CardTitle>
      </CardHeader>
      <CardContent className="space-y-3">
        {e ? (
          <>
            <div className="flex items-center gap-3 rounded-md border border-border p-2">
              <img src={e.url} alt="A imagem escolhida" className="h-24 w-24 rounded object-contain" />
              <p className="min-w-0 truncate text-sm">
                {e.nome} · {e.largura} × {e.altura}
              </p>
              <Button size="sm" variant="ghost" className="ml-auto" aria-label={`Tirar ${e.nome}`} onClick={() => setE(null)}>
                <X className="h-4 w-4" />
              </Button>
            </div>
            <Ferramentas pegar={() => Promise.resolve(e)} modelos={modelos} aoCriar={aoCriar} />
          </>
        ) : (
          <label
            className="flex cursor-pointer flex-col items-center gap-1 rounded-md border border-dashed border-border p-5 text-sm text-muted-foreground hover:bg-muted/40"
            onDragOver={(ev) => ev.preventDefault()}
            onDrop={(ev) => {
              ev.preventDefault()
              void abrir(ev.dataTransfer.files[0])
            }}
          >
            <ImagePlus className="h-5 w-5" /> clique ou solte uma imagem aqui
            <span className="text-xs">remover o fundo, remover um objeto, separar o cabelo ou transformar em 3D</span>
            <input type="file" accept="image/png,image/jpeg,image/webp" className="sr-only" aria-label="Escolher uma imagem" onChange={(ev) => void abrir(ev.target.files?.[0])} />
          </label>
        )}
        {erro && <p className="text-sm text-destructive">{erro}</p>}
      </CardContent>
    </Card>
  )
}
