import { useCallback, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { mensagemDeErro } from '@/api/cliente'

/** Faz a ação, guarda o erro para mostrar e atualiza tudo o que depende dos modelos. `true` = deu certo. */
export function useAcaoDeModelo() {
  const qc = useQueryClient()
  const [erro, setErro] = useState('')
  const [ocupado, setOcupado] = useState(false)
  const fazer = useCallback(
    async (f: () => Promise<unknown>) => {
      setErro('')
      setOcupado(true)
      let ok = true
      try {
        await f()
      } catch (e) {
        ok = false
        setErro(mensagemDeErro(e))
      }
      const chaves = ['baixaveis', 'cadastro', 'estado', 'config', 'padroes', 'fala', 'voz', '3d', 'imagens', 'som', 'movimento', 'video', 'carregado', 'testes']
      await Promise.all(chaves.map((c) => qc.invalidateQueries({ queryKey: [c] })))
      setOcupado(false)
      return ok
    },
    [qc],
  )
  return { fazer, erro, ocupado }
}
