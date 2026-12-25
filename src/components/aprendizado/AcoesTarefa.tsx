// As ações de uma tarefa: exportar (o motor grava em dados\exportacoes), importar (arquivo exportado do MESMO
// modelo; substitui o aprendizado, com confirmação) e zerar (apaga tudo o que a tarefa aprendeu, com
// confirmação). Quem monta passa `key` com o modelo e a tarefa: trocar de tarefa limpa as mensagens.
import { useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { Download, FolderOpen, Loader2, Trash2, Upload } from 'lucide-react'
import { Button, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import { Ajuda } from '@/components/ajuda'
import { bytes } from '@/lib/formato'
import { AJUDA_EXPORTAR, AJUDA_IMPORTAR, AJUDA_ZERAR } from './ajudas'

/** O arquivo em base64 (sem o "data:…;base64," do começo). */
function lerBase64(f: File): Promise<string> {
  return new Promise((ok, falha) => {
    const r = new FileReader()
    r.onload = () => {
      const s = String(r.result)
      ok(s.slice(s.indexOf(',') + 1))
    }
    r.onerror = () => falha(new Error('leitura'))
    r.readAsDataURL(f)
  })
}

type Ocupado = '' | 'exportar' | 'importar' | 'zerar'

export function AcoesTarefa({ modelo, tarefa, experiencias }: { modelo: string; tarefa: string; experiencias: number }) {
  const qc = useQueryClient()
  const entrada = useRef<HTMLInputElement>(null)
  const [ocupado, setOcupado] = useState<Ocupado>('')
  const [confirmarZerar, setConfirmarZerar] = useState(false)
  const [arquivo, setArquivo] = useState<File | null>(null)
  const [salvo, setSalvo] = useState<{ caminho: string; bytes: number } | null>(null)
  const [msg, setMsg] = useState<{ ok: boolean; texto: string } | null>(null)

  const atualizar = () => qc.invalidateQueries({ queryKey: ['aprendizado'] })

  async function exportar() {
    setMsg(null)
    setSalvo(null)
    setOcupado('exportar')
    try {
      setSalvo(await api.exportarTarefa(modelo, tarefa))
    } catch (e) {
      setMsg({ ok: false, texto: mensagemDeErro(e) })
    } finally {
      setOcupado('')
    }
  }

  async function zerar() {
    setConfirmarZerar(false)
    setMsg(null)
    setSalvo(null)
    setOcupado('zerar')
    try {
      await api.zerarTarefa(modelo, tarefa)
      setMsg({ ok: true, texto: `“${tarefa}” foi zerada: as próximas escolhas voltam a ser só o palpite do modelo.` })
      await atualizar()
    } catch (e) {
      setMsg({ ok: false, texto: mensagemDeErro(e) })
    } finally {
      setOcupado('')
    }
  }

  async function importar() {
    const f = arquivo
    setArquivo(null)
    if (!f) return
    setMsg(null)
    setSalvo(null)
    setOcupado('importar')
    try {
      let conteudo: string
      try {
        conteudo = await lerBase64(f)
      } catch {
        setMsg({ ok: false, texto: `Não deu para ler o arquivo ${f.name}.` })
        return
      }
      await api.importarTarefa(modelo, tarefa, conteudo)
      setMsg({ ok: true, texto: `Importado: “${tarefa}” agora tem o aprendizado de ${f.name}.` })
      await atualizar()
    } catch (e) {
      setMsg({ ok: false, texto: mensagemDeErro(e) })
    } finally {
      setOcupado('')
    }
  }

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <span className="inline-flex items-center gap-1">
          <Button size="sm" variant="outline" onClick={() => void exportar()} disabled={ocupado !== ''}>
            {ocupado === 'exportar' ? <Loader2 className="h-4 w-4 animate-spin" /> : <Download className="h-4 w-4" />} Exportar
          </Button>
          <Ajuda {...AJUDA_EXPORTAR} />
        </span>
        <span className="inline-flex items-center gap-1">
          <Button size="sm" variant="outline" onClick={() => entrada.current?.click()} disabled={ocupado !== ''}>
            {ocupado === 'importar' ? <Loader2 className="h-4 w-4 animate-spin" /> : <Upload className="h-4 w-4" />} Importar…
          </Button>
          <Ajuda {...AJUDA_IMPORTAR} />
        </span>
        <span className="inline-flex items-center gap-1">
          <Button
            size="sm"
            variant="outline"
            className="text-destructive hover:bg-destructive hover:text-destructive-foreground"
            onClick={() => setConfirmarZerar(true)}
            disabled={ocupado !== ''}
          >
            {ocupado === 'zerar' ? <Loader2 className="h-4 w-4 animate-spin" /> : <Trash2 className="h-4 w-4" />} Zerar…
          </Button>
          <Ajuda {...AJUDA_ZERAR} />
        </span>
        <input
          ref={entrada}
          type="file"
          hidden
          aria-label="Arquivo para importar na tarefa"
          onChange={(e) => {
            const f = e.target.files?.[0] ?? null
            e.target.value = '' // escolher o mesmo arquivo de novo também dispara
            if (f) setArquivo(f)
          }}
        />
      </div>

      {salvo && (
        <div className="flex flex-wrap items-center gap-2 rounded-md border border-success/30 bg-success-muted px-3 py-2 text-sm text-success">
          <span className="min-w-0">
            Exportado ({bytes(salvo.bytes)}): <code className="break-all">{salvo.caminho}</code>
          </span>
          <Button size="sm" variant="outline" onClick={() => void api.abrirExportacoes().catch((e) => setMsg({ ok: false, texto: mensagemDeErro(e) }))}>
            <FolderOpen className="h-4 w-4" /> Abrir a pasta
          </Button>
        </div>
      )}
      {msg && <p className={msg.ok ? 'text-sm text-success' : 'text-sm text-destructive'}>{msg.texto}</p>}

      <Dialog open={confirmarZerar} onOpenChange={setConfirmarZerar}>
        <DialogContent className="w-[32rem] max-w-[calc(100vw-2rem)]">
          <DialogHeader>
            <DialogTitle>Zerar “{tarefa}”?</DialogTitle>
            <DialogDescription>
              Apaga tudo o que esta tarefa aprendeu no modelo {modelo}: {experiencias} {experiencias === 1 ? 'experiência' : 'experiências'} e o registro das decisões. As
              próximas escolhas voltam a ser o palpite do modelo, e o aprendizado recomeça do zero. Os ajustes manuais continuam valendo. Antes de zerar, o motor cria um ponto de restauração: dá para voltar por ele.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter className="gap-2">
            <Button variant="outline" onClick={() => setConfirmarZerar(false)}>
              Manter
            </Button>
            <Button variant="destructive" onClick={() => void zerar()}>
              <Trash2 className="h-4 w-4" /> Zerar
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <Dialog open={arquivo !== null} onOpenChange={(v) => !v && setArquivo(null)}>
        <DialogContent className="w-[32rem] max-w-[calc(100vw-2rem)]">
          <DialogHeader>
            <DialogTitle>Substituir o aprendizado de “{tarefa}”?</DialogTitle>
            <DialogDescription>
              O arquivo <b className="break-all">{arquivo?.name}</b> ({bytes(arquivo?.size)}) substitui tudo o que esta tarefa aprendeu no modelo {modelo} (hoje,{' '}
              {experiencias} {experiencias === 1 ? 'experiência' : 'experiências'}). Só vale um arquivo exportado do mesmo modelo; se for de outro, o motor recusa e nada muda.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter className="gap-2">
            <Button variant="outline" onClick={() => setArquivo(null)}>
              Cancelar
            </Button>
            <Button onClick={() => void importar()}>
              <Upload className="h-4 w-4" /> Substituir
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  )
}
