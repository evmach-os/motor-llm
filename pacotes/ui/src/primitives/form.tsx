// Cola entre `react-hook-form` e os primitivos do design system.
//
// ⚠️ A mensagem é do CAMPO: o `FormField` publica o nome num contexto e cada peça se ancora nele.
// De quebra sai a acessibilidade que o shadcn dá de graça: `htmlFor`, `aria-describedby` e
// `aria-invalid` ligados ao input certo.
import * as React from 'react'
import {
  Controller,
  FormProvider,
  useFormContext,
  type ControllerProps,
  type FieldPath,
  type FieldValues,
} from 'react-hook-form'
import { cn } from '../cn'
import { Label } from './label'

export const Form = FormProvider

interface FormFieldContextValue {
  name: string
}

const FormFieldContext = React.createContext<FormFieldContextValue | null>(null)
const FormItemContext = React.createContext<{ id: string } | null>(null)

export function FormField<
  TFieldValues extends FieldValues = FieldValues,
  TName extends FieldPath<TFieldValues> = FieldPath<TFieldValues>,
>(props: ControllerProps<TFieldValues, TName>) {
  const value = React.useMemo(() => ({ name: props.name }), [props.name])
  return (
    <FormFieldContext.Provider value={value}>
      <Controller {...props} />
    </FormFieldContext.Provider>
  )
}

/** Nome, ids e erro DO CAMPO em que a peça está. Fora de um `FormField`, devolve o estado neutro. */
export function useFormField() {
  const field = React.useContext(FormFieldContext)
  const item = React.useContext(FormItemContext)
  const form = useFormContext()

  const id = item?.id ?? 'campo'
  const name = field?.name ?? ''
  const state = name && form ? form.getFieldState(name, form.formState) : undefined

  return {
    id,
    name,
    formItemId: `${id}-form-item`,
    formMessageId: `${id}-form-item-message`,
    error: state?.error,
  }
}

export function FormItem({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
  const id = React.useId()
  const value = React.useMemo(() => ({ id }), [id])
  return (
    <FormItemContext.Provider value={value}>
      <div className={cn('space-y-1', className)} {...props} />
    </FormItemContext.Provider>
  )
}

export function FormLabel({ className, ...props }: React.ComponentProps<typeof Label>) {
  const { error, formItemId } = useFormField()
  return <Label className={cn(error && 'text-destructive', className)} htmlFor={formItemId} {...props} />
}

/** Injeta id + `aria-*` no controle real (input/select/textarea) sem envolver em outra `div`. */
export function FormControl({ children }: { children: React.ReactElement }) {
  const { error, formItemId, formMessageId } = useFormField()
  return React.cloneElement(children as React.ReactElement<Record<string, unknown>>, {
    id: formItemId,
    'aria-describedby': error ? formMessageId : undefined,
    'aria-invalid': error ? true : undefined,
  })
}

export function FormDescription({ className, ...props }: React.HTMLAttributes<HTMLParagraphElement>) {
  return <p className={cn('text-xs text-muted-foreground', className)} {...props} />
}

export function FormMessage({ className, children, ...props }: React.HTMLAttributes<HTMLParagraphElement>) {
  const { error, formMessageId } = useFormField()
  const texto = error?.message ? String(error.message) : children
  if (!texto) return null
  return (
    <p id={formMessageId} className={cn('text-xs text-destructive', className)} {...props}>
      {texto}
    </p>
  )
}
