//! The Portuguese texts of `english_welcome.rs`.

use super::Key;

/// The keys of the first steps with their text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::WelcomeName, "Primeiros passos"),
    (Key::WelcomeStepTheme, "Tema"),
    (Key::WelcomeStepTour, "Tour"),
    (Key::WelcomeStepChannels, "Canais"),
    (Key::WelcomeTheme, "Escolha seu tema"),
    (
        Key::WelcomeThemeHelp,
        "Ele muda na hora. O vidro, a luz e o desfoque ficam nas configurações, na \
         página Aparência.",
    ),
    (Key::WelcomeDark, "Escuro"),
    (Key::WelcomeLight, "Claro"),
    (Key::WelcomePlace, "{at} de {count}"),
    (Key::WelcomeScenes, "Monte uma cena"),
    (
        Key::WelcomeScenesHelp,
        "Uma cena é o que as pessoas veem. Clique em Adicionar, em Fontes, para \
         colocar nela um jogo, um monitor, uma webcam ou uma imagem.",
    ),
    (Key::WelcomeSound, "Confira seu som"),
    (
        Key::WelcomeSoundHelp,
        "Cada som tem um controle no mixer. Fale: o nível do seu microfone deve se \
         mexer. Se não se mexer, abra Dispositivos ali mesmo.",
    ),
    (Key::WelcomeRecord, "Grave ou guarde um clipe"),
    (
        Key::WelcomeRecordHelp,
        "Gravar guarda tudo neste computador. Com os clipes ativados nas \
         configurações, uma tecla guarda o que acabou de acontecer.",
    ),
    (Key::WelcomeLive, "Entre ao vivo em todo lugar"),
    (
        Key::WelcomeLiveHelp,
        "Ative os canais que quiser e clique em Entrar ao vivo. Todos recebem a \
         transmissão ao mesmo tempo.",
    ),
    (Key::WelcomeChannels, "Adicione seus canais"),
    (
        Key::WelcomeChannelsHelp,
        "Entre na conta e o canal fica pronto, ou cole a chave de transmissão. Suas \
         chaves ficam neste computador.",
    ),
    (
        Key::WelcomeKeysHelp,
        "Cole a chave de transmissão que cada plataforma fornece. Suas chaves ficam \
         neste computador.",
    ),
    (
        Key::WelcomeAsk,
        "Enviar relatórios de falhas e estatísticas?",
    ),
    (
        Key::WelcomeAskHelp,
        "Eles nos ajudam a corrigir bugs e melhorar o aplicativo. Nada é enviado sem o \
         seu sim.",
    ),
    (
        Key::WelcomeAskReports,
        "O erro e onde ele aconteceu no programa, as últimas linhas do log, as versões \
         do aplicativo e do sistema.",
    ),
    (
        Key::WelcomeAskStatistics,
        "Como foi cada gravação ou transmissão: as peças do seu computador, as \
         configurações de vídeo, os tipos de fontes e plataformas, o que se perdeu.",
    ),
    (
        Key::WelcomeAskUsage,
        "Com que frequência e por quanto tempo você usa o aplicativo, à medida que \
         usa, com o idioma e o tema.",
    ),
    (
        Key::WelcomeAskChange,
        "Você pode escolher cada um, e mudar de ideia, em Configurações > Privacidade.",
    ),
    (
        Key::WelcomeAskNeeded,
        "Esta versão beta precisa deles: sem o seu sim, nada é enviado e o aplicativo \
         continua fechado.",
    ),
    (
        Key::WelcomeAskNeededChange,
        "Você pode parar em Configurações > Privacidade. Esta versão beta então se \
         fecha até você ativar o envio de novo.",
    ),
    (
        Key::ClosedTitle,
        "Esta versão de teste precisa dos seus relatórios",
    ),
    (
        Key::ClosedHelp,
        "Nada está sendo enviado agora. Para usar esta versão beta, permita os \
         relatórios de falhas e as estatísticas.",
    ),
    (
        Key::ClosedStable,
        "As versões estáveis vão deixar a escolha com você.",
    ),
    (Key::ClosedQuit, "Sair"),
    (Key::PrivacySending, "Relatórios e estatísticas"),
    (Key::PrivacyMore, "Mais informações no site"),
    (Key::WelcomeAskYes, "Sim, enviar"),
    (Key::WelcomeAskNo, "Não, não enviar nada"),
    (Key::WelcomeSkip, "Pular"),
    (Key::WelcomePassTour, "Pular o tour"),
    (Key::WelcomeBack, "Voltar"),
    (Key::WelcomeNext, "Continuar"),
    (Key::WelcomeFinish, "Abrir o estúdio"),
    (Key::WelcomeAgain, "Mostrar de novo"),
    (
        Key::WelcomeAgainHelp,
        "O tema, um tour rápido pelo estúdio e seus canais.",
    ),
];
