// De quem a voz soa e a idade que aparenta: serve para casar a voz com o personagem.
import { Field, SelectField } from '@evmach/ui'
import type { PerfilVoz } from '@/api/tipos'

const GENEROS = [
  { value: 'masculino', label: 'Masculino' },
  { value: 'feminino', label: 'Feminino' },
  { value: 'outros', label: 'Outros' },
]
const FAIXAS = [
  { value: 'adolescente', label: 'Adolescente' },
  { value: 'jovem', label: 'Jovem' },
  { value: 'adulto', label: 'Adulto' },
  { value: 'idoso', label: 'Idoso' },
]

export function CamposPerfil({ valor, aoMudar }: { valor: PerfilVoz; aoMudar: (p: PerfilVoz) => void }) {
  return (
    <>
      <Field label="gênero da voz">
        <SelectField className="w-full" value={valor.genero ?? ''} onChange={(g) => aoMudar({ ...valor, genero: (g || null) as PerfilVoz['genero'] })} emptyOption="(não informar)" options={GENEROS} aria-label="Gênero da voz" />
      </Field>
      <Field label="idade que aparenta">
        <SelectField className="w-full" value={valor.faixa ?? ''} onChange={(f) => aoMudar({ ...valor, faixa: (f || null) as PerfilVoz['faixa'] })} emptyOption="(não informar)" options={FAIXAS} aria-label="Idade que a voz aparenta" />
      </Field>
    </>
  )
}
