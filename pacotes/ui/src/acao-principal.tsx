// A AÇÃO PRINCIPAL da tela ("Nova conta", "Convidar usuário").
//
// No desktop é um `Button` comum, onde a tela o puser (no cabeçalho da página, como sempre foi). No MODO
// TOQUE a forma depende do tipo — a regra que saiu do estudo:
//   • `criar` (lista com ação de criar) → botão FLUTUANTE acima da barra inferior, sempre ao alcance do
//     polegar depois de rolar a lista. Lê a altura da barra em `--barra-inferior`.
//   • `outra` (ação que não é criar: "Marcar todas como lidas", "Salvar desenho") → fica onde está, na
//     largura da linha. Em tela de desenho o flutuante cobriria a área de trabalho.
// Lista com botão flutuante precisa de folga no fim (o último item não pode ficar embaixo do botão): use
// `toque:pb-24` no contêiner da lista.
import * as React from 'react'
import { Button, type ButtonProps } from './primitives/button'
import { cn } from './cn'

export interface AcaoPrincipalProps extends ButtonProps {
  /** `criar` vira botão flutuante no celular; `outra` fica no lugar, na largura da linha. */
  tipo?: 'criar' | 'outra'
}

export const AcaoPrincipal = React.forwardRef<HTMLButtonElement, AcaoPrincipalProps>(
  ({ tipo = 'criar', className, ...props }, ref) => (
    <Button
      ref={ref}
      data-acao-principal={tipo}
      className={cn(
        tipo === 'criar'
          ? 'toque:fixed toque:right-4 toque:bottom-[calc(var(--barra-inferior,0px)+1rem)] toque:z-30 toque:h-14 toque:rounded-2xl toque:px-5 toque:text-[15px] toque:shadow-lg'
          : // `basis-full`: numa linha de ações que se dividem (`flex-1`), a principal fica sozinha na linha dela.
            // `!`: o contêiner de ações das telas costuma dar `flex-1` aos filhos, que zera a base e venceria pela ordem.
            'toque:w-full! toque:basis-full!',
        className,
      )}
      {...props}
    />
  ),
)
AcaoPrincipal.displayName = 'AcaoPrincipal'
