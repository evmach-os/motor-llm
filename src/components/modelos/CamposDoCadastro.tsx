// O que a pessoa pode corrigir num modelo que ela adicionou. O que o motor não soube preencher vem marcado.
import { CheckboxField, Field, Input, SelectField } from '@evmach/ui'
import type { Adicionado, AjustesCadastro, Habilidade, UsoComercial } from '@/api/tipos'
import { NOME_HABILIDADE, USO_COMERCIAL } from './abas'

/** A principal não sai: sem ela o modelo não serve para nada. */
const principal = (a: Adicionado) => a.possiveis[0]

export function ajustesDe(a: Adicionado): Required<AjustesCadastro> {
  return { nome: a.nome, habilidades: a.habilidades, licenca: a.licenca, uso_comercial: a.uso_comercial, contexto: a.contexto }
}

export function CamposDoCadastro({ a, v, aoMudar, emBranco = [] }: { a: Adicionado; v: Required<AjustesCadastro>; aoMudar: (v: Required<AjustesCadastro>) => void; emBranco?: string[] }) {
  const marca = (campo: string, nome: string) => (emBranco.includes(campo) ? <span className="text-warning">{nome} (não deu para descobrir: preencha)</span> : nome)
  const marcar = (h: Habilidade, ligada: boolean) => aoMudar({ ...v, habilidades: ligada ? [...v.habilidades, h] : v.habilidades.filter((x) => x !== h) })
  return (
    <div className="space-y-3">
      <Field label="nome">
        <Input value={v.nome} maxLength={120} onChange={(e) => aoMudar({ ...v, nome: e.target.value })} aria-label="Nome do modelo" />
      </Field>
      <fieldset className="space-y-1">
        <legend className="text-sm font-medium">o que ele faz</legend>
        <div className="flex flex-wrap gap-4">
          {a.possiveis.map((h) =>
            h === principal(a) ? (
              <span key={h} className="text-sm">
                {NOME_HABILIDADE[h]} (principal)
              </span>
            ) : (
              <CheckboxField key={h} label={NOME_HABILIDADE[h]} checked={v.habilidades.includes(h)} onChange={(l) => marcar(h, l)} />
            ),
          )}
        </div>
        <p className="text-xs text-muted-foreground">Só aparece o que o motor executa neste modelo.</p>
      </fieldset>
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label={marca('licenca', 'licença')}>
          <Input value={v.licenca} maxLength={120} onChange={(e) => aoMudar({ ...v, licenca: e.target.value })} placeholder="ex.: Apache 2.0" aria-label="Licença" />
        </Field>
        <Field label={marca('uso_comercial', 'uso comercial')}>
          <SelectField
            className="w-full"
            value={v.uso_comercial}
            onChange={(u) => aoMudar({ ...v, uso_comercial: u as UsoComercial })}
            options={Object.entries(USO_COMERCIAL).map(([value, { texto }]) => ({ value, label: value === 'desconhecido' ? 'a conferir' : texto.replace('uso comercial ', '') }))}
            aria-label="Uso comercial"
          />
        </Field>
        {a.funcao === 'texto' && (
          <Field label={marca('contexto', `contexto máximo, em tokens${a.contexto_max ? ` (até ${a.contexto_max.toLocaleString('pt-BR')})` : ''}`)}>
            <Input
              type="number"
              min={512}
              max={a.contexto_max || undefined}
              value={v.contexto || ''}
              onChange={(e) => aoMudar({ ...v, contexto: Math.max(0, Math.round(Number(e.target.value) || 0)) })}
              aria-label="Contexto máximo em tokens"
            />
          </Field>
        )}
      </div>
    </div>
  )
}

/** Sem o contexto preenchido, vale o do modelo. */
export function paraEnviar(v: Required<AjustesCadastro>): AjustesCadastro {
  const { contexto, ...resto } = v
  return contexto ? v : resto
}
