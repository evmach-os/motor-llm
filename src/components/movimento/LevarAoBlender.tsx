// Do movimento para o personagem que a pessoa já tem: abrir no Blender, gravar um arquivo novo ou guardar o add-on. O arquivo do
// personagem nunca é gravado.
import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { Download, FileOutput, FolderSearch, X } from 'lucide-react'
import { Button, Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle, Field, Input } from '@evmach/ui'
import { api, mensagemDeErro, urlAddonBlender } from '@/api/cliente'
import type { Blender, TarefaMovimento } from '@/api/tipos'

export function LevarAoBlender({ t, blenders, aoFechar }: { t: TarefaMovimento; blenders: Blender[]; aoFechar: () => void }) {
  const qc = useQueryClient()
  const [personagem, setPersonagem] = useState('')
  const [armadura, setArmadura] = useState('')
  const [ocupado, setOcupado] = useState('')
  const [erro, setErro] = useState('')
  const [feito, setFeito] = useState<{ texto: string; avisos: string[] } | null>(null)
  const blender = blenders[0]

  const fazer = async (rotulo: string, f: () => Promise<void>) => {
    setErro('')
    setFeito(null)
    setOcupado(rotulo)
    try {
      await f()
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setOcupado('')
    }
  }
  const apontar = () =>
    fazer('esperando você escolher o blender.exe…', async () => {
      const { caminho } = await api.escolherArquivo('blender')
      if (!caminho) return
      await api.escolherBlender(caminho)
      await qc.invalidateQueries({ queryKey: ['movimento'] })
    })
  const abrir = () =>
    fazer('abrindo o Blender…', async () => {
      await api.levarAoBlender(t.id, { personagem, armadura, saida: '' })
      setFeito({ texto: personagem ? 'O Blender está abrindo com o personagem animado. Para guardar, use Arquivo > Salvar como, com outro nome.' : 'O Blender está abrindo com o esqueleto da animação.', avisos: [] })
    })
  const gravar = () =>
    fazer('escolhendo o arquivo…', async () => {
      const { caminho } = await api.escolherArquivo('saida', `${t.pedido.nome}-animado`)
      if (!caminho) return
      setOcupado('o Blender está gravando, sem abrir janela…')
      const r = await api.levarAoBlender(t.id, { personagem, armadura, saida: caminho })
      const semPar = r.sem_par?.length ? [`${r.sem_par.length} ossos do personagem ficaram parados, sem par na animação: ${r.sem_par.slice(0, 12).join(', ')}${r.sem_par.length > 12 ? '…' : ''}`] : []
      setFeito({ texto: `Gravado em ${caminho}`, avisos: [...(r.avisos ?? []), ...semPar] })
    })

  return (
    <Dialog open onOpenChange={(o) => !o && !ocupado && aoFechar()}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Levar “{t.pedido.nome}” ao Blender</DialogTitle>
          <DialogDescription>A animação entra no esqueleto que o personagem já tem. A malha, os ossos e as outras animações dele não mudam.</DialogDescription>
        </DialogHeader>
        <div className="space-y-4 text-sm">
          <div className="flex flex-wrap items-center gap-2">
            {blender ? (
              <span className="min-w-0 break-all text-muted-foreground">
                Blender {blender.versao ? blender.versao.join('.') : ''}: {blender.caminho}
              </span>
            ) : (
              <span className="text-warning">O Blender não foi achado neste computador.</span>
            )}
            <Button variant="outline" size="sm" disabled={!!ocupado} onClick={() => void apontar()}>
              <FolderSearch className="h-4 w-4" /> {blender ? 'Usar outro' : 'Apontar o blender.exe'}
            </Button>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="outline"
              size="sm"
              disabled={!!ocupado}
              onClick={() =>
                void fazer('esperando você escolher o personagem…', async () => {
                  const { caminho } = await api.escolherArquivo('personagem')
                  if (caminho) setPersonagem(caminho)
                })
              }
            >
              <FolderSearch className="h-4 w-4" /> Escolher o personagem
            </Button>
            {personagem ? (
              <>
                <span className="min-w-0 break-all text-muted-foreground">{personagem}</span>
                <Button variant="outline" size="sm" aria-label="Tirar o personagem" disabled={!!ocupado} onClick={() => setPersonagem('')}>
                  <X className="h-4 w-4" />
                </Button>
              </>
            ) : (
              <span className="text-muted-foreground">Sem personagem, vai só o esqueleto da animação. Aceita .blend, .glb, .gltf, .vrm e .fbx.</span>
            )}
          </div>
          {personagem && (
            <Field label="nome do esqueleto (só se houver mais de um)">
              <Input value={armadura} onChange={(e) => setArmadura(e.target.value)} placeholder="o do personagem" aria-label="Nome do esqueleto no Blender" />
            </Field>
          )}
          <div className="flex flex-wrap gap-2">
            <Button disabled={!blender || !!ocupado} onClick={() => void abrir()}>
              Abrir no Blender
            </Button>
            <Button variant="outline" disabled={!blender || !personagem || !!ocupado} onClick={() => void gravar()}>
              <FileOutput className="h-4 w-4" /> Gravar um arquivo novo
            </Button>
          </div>
          {ocupado && (
            <p role="status" className="text-muted-foreground">
              {ocupado}
            </p>
          )}
          {erro && <p className="text-destructive">{erro}</p>}
          {feito && (
            <div role="status" className="space-y-1">
              <p className="break-all text-success">{feito.texto}</p>
              {feito.avisos.map((a) => (
                <p key={a} className="text-warning">
                  {a}
                </p>
              ))}
            </div>
          )}
          <p className="text-muted-foreground">
            Prefere fazer de dentro do Blender?{' '}
            <a href={urlAddonBlender()} download="movimento.py" className="inline-flex items-center gap-1 text-primary underline">
              <Download className="h-3 w-3" /> Salvar o add-on
            </a>{' '}
            e instale em Preferências &gt; Add-ons &gt; Instalar do disco. O painel fica na barra lateral, aba Movimento.
          </p>
        </div>
      </DialogContent>
    </Dialog>
  )
}
