// O gancho que pede o consentimento online quando o motor responde 412 (`consentimento_online`).
import { useState } from 'react'
import { semConsentimento } from '@/api/cliente'
import { DialogoConsentimento } from '@/components/Online'

/** `rodar(f)`: roda `f`; se o motor responder 412 (sem consentimento), abre o diálogo e repete `f` depois do
 * aceite. `pedir()`: abre o diálogo direto. */
export function useComConsentimento() {
  const [pendente, setPendente] = useState<(() => Promise<void>) | null>(null)
  const rodar = async (f: () => Promise<void>) => {
    try {
      await f()
    } catch (e) {
      if (semConsentimento(e)) setPendente(() => f)
      else throw e
    }
  }
  const pedir = () => setPendente(() => async () => undefined)
  const dialogo = (
    <DialogoConsentimento
      aberto={pendente !== null}
      aoFechar={() => setPendente(null)}
      aoAceitar={async () => {
        if (pendente) await pendente()
      }}
    />
  )
  return { rodar, pedir, dialogo }
}
