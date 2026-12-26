# Versões

**A tag é a versão.** Nenhum arquivo do repositório guarda o número: não há nada para editar antes de lançar.

## Lançar

Com a `main` pronta:

```powershell
git tag v0.2.0
git push origin v0.2.0
```

A CI ([versao.yml](../.github/workflows/versao.yml)) roda os testes, compila com essa versão e publica a release com:

- `EvMachMotorLLM-0.2.0-windows-x64.zip`: o programa, o LEIA-ME e as licenças;
- `SHA256SUMS.txt`: para conferir o download;
- as notas, montadas com os PRs desde a versão anterior.

Se um teste ou a compilação falhar, nada é publicado.

- **Formato:** `v1.2.3`. Com sufixo (`v1.2.3-beta.1`), sai marcada como pré-lançamento.
- **Também dá pelo site:** em Releases › Draft a new release, crie a tag ali. O pacote é anexado quando a CI terminar.
- **Só administrador** cria, muda ou apaga tags `v*`, e a tag precisa estar num commit da `main`.
- **Ensaiar sem publicar:** Actions › Versão › Run workflow. O pacote fica nos arquivos da execução.

## Onde a versão aparece

A CI passa o número na variável `MOTOR_VERSAO`, e dali ele vai para as telas, o contrato gRPC, as propriedades do `.exe`, a extensão do
VS Code e o cliente C#. No seu computador, `rodar.ps1 -Acao portable` usa a última tag (`0.2.0-3-gabc1234` = 3 commits depois da
`v0.2.0`); sem ela, a versão é `0.0.0-dev`.

O número do contrato (`VERSAO_PROTOCOLO`) é outro e continua no código: só muda quando o contrato cresce.

## O que não vai no pacote

O `movimento.zip` (GEM-X, opcional) tem licenças próprias e é compilado à parte ([compilar-movimento.ps1](../ferramentas/compilar-movimento.ps1)).
