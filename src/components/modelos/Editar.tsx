import { useState } from 'react'
import { Button, Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@evmach/ui'
import { api } from '@/api/cliente'
import type { Adicionado } from '@/api/tipos'
import { useAcaoDeModelo } from './atualizar'
import { CamposDoCadastro, ajustesDe, paraEnviar } from './CamposDoCadastro'
import { Erro } from './partes'

export function DialogoEditar({ a, aoFechar }: { a: Adicionado; aoFechar: () => void }) {
  const [v, setV] = useState(() => ajustesDe(a))
  const { fazer, erro, ocupado } = useAcaoDeModelo()
  return (
    <Dialog open onOpenChange={(o) => !o && aoFechar()}>
      <DialogContent className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>Editar o {a.nome}</DialogTitle>
          <DialogDescription>Muda só o que o motor mostra e usa. Os arquivos do modelo não são tocados.</DialogDescription>
        </DialogHeader>
        <CamposDoCadastro a={a} v={v} aoMudar={setV} />
        <Erro>{erro}</Erro>
        <DialogFooter>
          <Button variant="outline" onClick={aoFechar}>
            Cancelar
          </Button>
          <Button disabled={ocupado || !v.nome.trim()} onClick={() => void fazer(() => api.editarAdicionado(a.funcao, a.id, paraEnviar(v))).then((ok) => ok && aoFechar())}>
            Salvar
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
