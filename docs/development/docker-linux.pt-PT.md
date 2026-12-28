# Ambiente de validação Linux com Docker

[English](docker-linux.md)

O validador verifica a árvore de dependências ativa e o Cargo.lock completo de cada manifesto do núcleo sem interface e do Slint. Na imagem, o comando `python` usa o interpretador Python 3 instalado. A construção verifica se o utilizador da aplicação consegue importar `tomllib`. O Python do anfitrião mantém-se inalterado. A cópia do repositório tem de incluir o verificador que aceita o ficheiro Cargo.lock.

A imagem Ubuntu 24.04 permite executar as verificações Linux a partir de uma árvore de trabalho Windows, sem instalar as bibliotecas de sistema do Tauri e do Slint no anfitrião. Só o ambiente de desenvolvimento usa Docker. A imagem fixa o resumo criptográfico da base, o pacote rustup e o Rust 1.100.0. Os pacotes de desenvolvimento do Ubuntu são resolvidos durante a construção. Reveja as alterações destas referências antes de as aplicar.

## PowerShell no Windows

Execute na raiz do OBDium com um motor Docker para Linux. Para validar outra árvore, indique a respetiva raiz Git no segundo comando.

~~~powershell
.\scripts\docker\validate-linux.ps1
.\scripts\docker\validate-linux.ps1 -WorkspacePath C:\src\obdium-preview
~~~

O lançador testa os filtros, verifica se os lockfiles estão sob controlo de versões e executa `git diff --check` nas alterações preparadas e por preparar. Regista HEAD, estado Git e o SHA-256 dos caminhos e conteúdos incluídos antes de verificar os manifestos e copiar. A origem e a cópia têm de coincidir com essa referência antes de iniciar Docker. Volta a verificar o contexto após a construção e a cópia após a construção, a obtenção de dependências e a validação sem rede. No fim, verifica novamente os comandos Git, a revisão, o estado e os conteúdos da origem. Qualquer divergência observada interrompe a validação; estas verificações não constituem uma fotografia atómica do sistema de ficheiros. O teste Windows `scripts/tests/test-docker-validation-integrity.ps1` exercita o lançador real com Docker simulado, sem iniciar o motor.

Apenas a cópia filtrada é montada em leitura. Os filtros excluem metadados Git, compilações, estado local do Codex, ficheiros .env, SSH, diretórios de credenciais e formatos comuns de chaves e certificados. Pontos de reanálise em caminhos incluídos interrompem a operação. **Ficheiros com outros nomes podem ser copiados. Mantenha os segredos fora da árvore.**

O contexto de construção contém apenas o Dockerfile e o script de arranque da árvore de ferramentas. O lançador regista o SHA-256 do contexto e obtém o identificador local da imagem num ficheiro específico da execução. Ambas as fases usam esse identificador sem descarregar imagens. A ausência da imagem interrompe a validação. As caches são partilhadas entre execuções. Evite escritas simultâneas. O lançador remove a pasta temporária ao terminar.

## Verificações

Os manifestos ausentes são assinalados como SKIP. Quando existem, `experiments/core-probe` e `backend/core` são verificados separadamente, incluindo os lockfiles na recolha, validação offline e impressão digital final. Testes com Cargo simulado abrangem as duas estruturas, lockfiles em falta e alterações de conteúdo.

Cada pacote passa por metadata, Rustfmt, Clippy estrito, testes e compilação release. A opção test-support só é aplicada aos testes Slint quando declarada. Conforme os ficheiros presentes, executam-se as verificações de dependências, fontes e paridade de manifestos, o teste de arranque Slint em X11/Xvfb e os testes e verificador House Rules. A descoberta de testes de dev-maintenance falha se faltar test_maintenance.py numa pasta existente. Uma árvore antiga sem a pasta indica SKIP. Esta etapa não executa manutenção no anfitrião.

A CI Windows continua separada. A validação X11/Xvfb não cobre Wayland, acessibilidade, instalação, atualização, reversão, veículos ou macOS.

## Caches e acessos

O registo Cargo, as fontes Git e os resultados de compilação usam volumes Docker versionados, separados da cache do anfitrião. A primeira fase usa a rede para obter dependências fixadas. A validação usa `--network none`. Os contentores não recebem pastas pessoais, variáveis do anfitrião, portas série, acesso ao adaptador, privilégios elevados ou o socket Docker.

Para libertar espaço, confirme primeiro que nenhum processo usa as caches e que pode dispensar o seu conteúdo.

~~~powershell
docker volume rm obdium-cargo-registry-ubuntu2404-rust1100-v1
docker volume rm obdium-cargo-git-ubuntu2404-rust1100-v1
docker volume rm obdium-cargo-target-ubuntu2404-rust1100-v1
~~~
