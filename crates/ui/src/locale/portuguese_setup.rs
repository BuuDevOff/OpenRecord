//! The Portuguese texts of `english_setup.rs`.

use super::Key;

/// The keys of the installer with their text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SetupInstall, "Instalar o Open Record"),
    (Key::SetupUpdate, "Atualizar o Open Record"),
    (Key::SetupReinstall, "Reinstalar o Open Record"),
    (Key::SetupVersion, "Versão {version}"),
    (
        Key::SetupVersionReplaces,
        "Versão {version}, no lugar da {installed}",
    ),
    (Key::SetupCamera, "Câmera virtual"),
    (
        Key::SetupCameraHelp,
        "Mostra sua cena como webcam em chamadas e outros aplicativos.",
    ),
    (Key::SetupCameraNeeds, "Requer Windows 11."),
    (Key::SetupDesktop, "Atalho na área de trabalho"),
    (
        Key::SetupPermission,
        "O Windows vai pedir sua permissão uma vez. Suas configurações e gravações são \
         mantidas.",
    ),
    (Key::SetupInstalling, "Instalando o Open Record…"),
    (Key::SetupUninstalling, "Desinstalando o Open Record…"),
    (Key::SetupInstalled, "O Open Record está instalado"),
    (Key::SetupInstalledHelp, "Você o encontra no menu Iniciar."),
    (
        Key::SetupInstalledNoCamera,
        "Não foi possível configurar a câmera virtual. Você pode ativá-la depois no \
         Open Record.",
    ),
    (Key::SetupUninstall, "Desinstalar o Open Record"),
    (
        Key::SetupUninstallHelp,
        "O aplicativo, os atalhos e a câmera virtual serão removidos. Suas \
         configurações e gravações são mantidas.",
    ),
    (Key::SetupUninstalled, "O Open Record foi desinstalado"),
    (
        Key::SetupUninstalledHelp,
        "Suas configurações e gravações continuam neste computador.",
    ),
    (
        Key::SetupUninstalledCamera,
        "Não foi possível remover a câmera virtual.",
    ),
    (Key::SetupNotInstalled, "O Open Record não foi instalado"),
    (
        Key::SetupNotUninstalled,
        "O Open Record não foi desinstalado",
    ),
    (
        Key::SetupRunning,
        "O Open Record está aberto. Feche-o e tente de novo.",
    ),
    (
        Key::SetupCameraInUse,
        "Outro aplicativo está usando a câmera virtual. Feche-o e tente de novo.",
    ),
    (
        Key::SetupNoSpace,
        "Não há espaço suficiente no disco. Libere espaço e tente de novo.",
    ),
    (
        Key::SetupDeclined,
        "O Windows não recebeu sua permissão, então nada foi alterado.",
    ),
    (
        Key::SetupFailed,
        "O Windows recusou uma alteração. Reinicie o computador e tente de novo.",
    ),
    (Key::SetupStepTerms, "Termos"),
    (Key::SetupTerms, "Termos de uso"),
    (Key::SetupTermsTestTitle, "Uma versão de teste"),
    (
        Key::SetupTermsAlpha,
        "Esta é uma versão alfa, em fase de testes: recursos podem faltar, mudar ou \
         falhar.",
    ),
    (
        Key::SetupTermsBeta,
        "Esta é uma versão beta, em fase de testes: recursos ainda podem mudar ou \
         falhar.",
    ),
    (Key::SetupTermsAsIsTitle, "Fornecido como está"),
    (
        Key::SetupTermsAsIs,
        "O Open Record é gratuito, sob a licença MIT, sem nenhuma garantia. Até onde a \
         lei permite, os autores não respondem por perdas, como a de uma gravação.",
    ),
    (Key::SetupTermsUseTitle, "O que você grava"),
    (
        Key::SetupTermsUse,
        "Você responde pelo que grava e transmite: consentimento das pessoas, direitos \
         autorais e regras das plataformas.",
    ),
    (Key::SetupTermsSentTitle, "Relatórios e estatísticas"),
    (
        Key::SetupTermsSent,
        "Na primeira vez que abre, o Open Record pergunta se pode enviar relatórios de \
         falhas e estatísticas. Nada é enviado sem o seu sim.",
    ),
    (
        Key::SetupTermsSentTest,
        "Esta versão de teste precisa dos seus relatórios de falhas e estatísticas. \
         Ela pergunta na primeira vez que abre: sem o seu sim, nada é enviado e ela \
         fica fechada.",
    ),
    (Key::SetupTermsDataTitle, "Seus dados"),
    (
        Key::SetupTermsData,
        "Nunca seu nome, suas chaves, seus arquivos nem o que você grava. Seu endereço \
         IP não é guardado. Os relatórios são excluídos após 90 dias, as estatísticas \
         após 25 meses.",
    ),
    (Key::SetupTermsMore, "Ver tudo o que é enviado"),
    (Key::SetupTermsAccept, "Aceitar e continuar"),
    (Key::SetupUpdating, "Atualizando o Open Record…"),
    (
        Key::SetupUpdatingHelp,
        "O Open Record abre de novo sozinho. Responda sim quando o Windows perguntar.",
    ),
    (Key::SetupActionInstall, "Instalar"),
    (Key::SetupActionUninstall, "Desinstalar"),
    (Key::SetupActionOpen, "Abrir o aplicativo"),
    (Key::SetupActionRetry, "Tentar de novo"),
    (Key::SetupActionCancel, "Cancelar"),
    (Key::SetupActionClose, "Fechar"),
    (
        Key::SetupTagline,
        "Grave, transmita e crie clipes em um só estúdio.",
    ),
    (Key::SetupStepChoose, "Suas escolhas"),
    (Key::SetupStepInstall, "Instalação"),
    (Key::SetupStepReady, "Pronto"),
    (
        Key::SetupWorkingHelp,
        "Isso leva alguns segundos. Responda sim quando o Windows perguntar.",
    ),
    (
        Key::SetupNext,
        "Na primeira vez que abre, o Open Record ajuda você a:",
    ),
    (Key::SetupNextTheme, "Escolher um tema"),
    (Key::SetupNextTour, "Conhecer o estúdio"),
    (Key::SetupNextChannels, "Adicionar seus canais"),
    (Key::SetupPlace, "Instalar em"),
    (Key::SetupPlaceHint, "Uma pasta, como D:\\Apps"),
    (Key::SetupPlaceBrowse, "Procurar…"),
    (Key::SetupPlaceChoose, "Escolher"),
    (Key::SetupPlaceFinal, "O Open Record ficará em {folder}"),
    (
        Key::SetupPlaceRoom,
        "Ele ocupa {needs}. Há {free} livres em {disk}",
    ),
    (Key::SetupPlaceNeeds, "Ele ocupa {needs}."),
    (
        Key::SetupPlaceShort,
        "Não há espaço suficiente em {disk}: o Open Record ocupa {needs} e há {free} \
         livres.",
    ),
    (
        Key::SetupPlaceNoWindow,
        "O Windows não abriu a janela de pastas. Escreva a pasta no campo.",
    ),
    (
        Key::SetupPlaceWritten,
        "Escreva o caminho completo de uma pasta em um disco deste computador, como \
         D:\\Apps.",
    ),
    (
        Key::SetupPlaceTooLong,
        "Este caminho é longo demais. Escolha uma pasta mais perto da raiz do disco.",
    ),
    (
        Key::SetupPlaceDisk,
        "Este não é um disco fixo deste computador. Unidades de rede, removíveis e \
         substituídas são recusadas.",
    ),
    (
        Key::SetupPlaceFileSystem,
        "Este disco não registra quem pode alterar um arquivo. Escolha um disco em \
         NTFS.",
    ),
    (
        Key::SetupPlaceProtected,
        "Nada é instalado na pasta do Windows nem nas pastas das contas. Escolha outra \
         pasta.",
    ),
    (
        Key::SetupPlaceLink,
        "Este caminho passa por um link ou um nome abreviado. Escreva o caminho real \
         da pasta.",
    ),
    (
        Key::SetupPlaceOpen,
        "Programas sem direitos de administrador podem alterar esta pasta ou uma acima \
         dela. Escolha a raiz de um disco, como D:\\, ou uma pasta que só \
         administradores possam alterar.",
    ),
    (
        Key::SetupPlaceTaken,
        "Esta pasta contém outra coisa. Escolha uma pasta vazia ou uma que ainda não \
         exista.",
    ),
    (Key::SetupActionChoose, "Escolher outra pasta"),
];
