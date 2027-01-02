//! The Portuguese texts of `english_other_programs.rs`.

use super::Key;

/// The keys with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::OtherTitle, "De outro programa"),
    (
        Key::OtherIntro,
        "O Open Record apenas lê os arquivos dos outros programas. As chaves de \
         transmissão nunca são lidas.",
    ),
    (
        Key::OtherLooking,
        "Procurando os arquivos de outros programas…",
    ),
    (
        Key::OtherNothing,
        "Nenhuma coleção de cenas e nenhum perfil do OBS Studio foram encontrados \
         neste computador.",
    ),
    (
        Key::OtherMore,
        "Mais {count} não aparecem nesta lista. Importar coleção, no painel Cenas, \
         abre qualquer arquivo.",
    ),
    (
        Key::OtherCollectionAbout,
        "Coleção de cenas de {program}. Ela é adicionada como uma nova coleção.",
    ),
    (
        Key::OtherCollectionAdded,
        "A coleção foi adicionada e agora está aberta.",
    ),
    (
        Key::OtherNoLibrary,
        "As coleções de cenas não estão disponíveis nesta sessão.",
    ),
    (
        Key::OtherProfileAbout,
        "Configurações de gravação e vídeo de um perfil do OBS Studio. Você vê as \
         mudanças antes.",
    ),
    (Key::OtherImport, "Importar"),
    (Key::OtherImporting, "Importando…"),
    (Key::OtherSee, "Ver mudanças"),
    (Key::OtherReading, "Lendo…"),
    (Key::OtherChange, "{setting}: {before} → {after}"),
    (Key::OtherContainer, "Formato de gravação"),
    (Key::OtherBitrate, "Taxa de bits do vídeo"),
    (Key::OtherSize, "Tamanho da tela PC"),
    (Key::OtherRate, "Taxa de quadros da tela PC"),
    (Key::OtherClips, "Duração dos clipes"),
    (Key::OtherDelay, "Atraso instantâneo"),
    (Key::OtherKbps, "{count} kbit/s"),
    (Key::OtherFps, "{rate} fps"),
    (Key::OtherSeconds, "{count} s"),
    (
        Key::OtherProfileQuestion,
        "Trocar estas configurações pelas do perfil “{name}”?",
    ),
    (Key::OtherApply, "Alterar configurações"),
    (Key::OtherCancel, "Cancelar"),
    (Key::OtherProfileDone, "As configurações foram alteradas."),
    (
        Key::OtherProfileSame,
        "Nada para alterar: as configurações deste perfil que o Open Record também tem \
         são iguais aqui, ou o perfil não as informa.",
    ),
    (
        Key::OtherProfileFailed,
        "Nem todas as configurações foram alteradas ({saved} de {count}): {reason}",
    ),
    (Key::OtherLeftOut, "Não importado: {names}."),
    (Key::OtherLeftContainer, "formato da gravação"),
    (Key::OtherLeftQuality, "qualidade da gravação"),
    (Key::OtherLeftBitrate, "taxa de bits do vídeo"),
    (Key::OtherLeftSize, "tamanho da imagem"),
    (Key::OtherLeftRate, "taxa de quadros"),
    (Key::OtherLeftClips, "duração do replay"),
    (Key::OtherLeftDelay, "atraso da transmissão"),
    (Key::OtherLeftSound, "taxa de bits do áudio"),
    (Key::OtherLeftSplit, "divisão de arquivos"),
    (Key::OtherLeftReconnect, "reconexão"),
    (
        Key::OtherWhyProfileUnreadable,
        "Não foi possível ler as configurações deste perfil.",
    ),
    (
        Key::OtherWhyProfileLarge,
        "O arquivo de configurações deste perfil é grande demais.",
    ),
    (
        Key::OtherWhyProfileNone,
        "Este arquivo não contém as configurações de um perfil.",
    ),
    (Key::OtherMedal, "Clipes do Medal"),
    (
        Key::OtherMedalFound,
        "A pasta do Medal foi encontrada neste computador. Os clipes são copiados, \
         nunca movidos.",
    ),
    (
        Key::OtherMedalChoose,
        "Escolha a pasta onde o Medal guarda os clipes. Eles são copiados, nunca \
         movidos.",
    ),
    (Key::OtherMedalLook, "Procurar clipes"),
    (Key::OtherMedalPick, "Escolher pasta"),
    (
        Key::OtherMedalQuestionOne,
        "Copiar 1 clipe ({size}) para a sua pasta de gravações?",
    ),
    (
        Key::OtherMedalQuestion,
        "Copiar {count} clipes ({size}) para a sua pasta de gravações?",
    ),
    (Key::OtherMedalAlready, "Já copiados: {count}."),
    (
        Key::OtherMedalMore,
        "Esta pasta tem mais clipes do que cabem em uma importação. Importe de novo \
         para trazer os outros.",
    ),
    (Key::OtherMedalCopy, "Copiar clipes"),
    (Key::OtherMedalCopying, "Copiando clipes: {percent}%"),
    (Key::OtherMedalNone, "Não há nenhum clipe nesta pasta."),
    (
        Key::OtherMedalNoNew,
        "Todos os clipes desta pasta já foram copiados antes.",
    ),
    (
        Key::OtherMedalDone,
        "Clipes copiados: {count}. Eles estão na Biblioteca, em Clipes.",
    ),
    (
        Key::OtherMedalFailed,
        "Clipes que não puderam ser copiados: {count}. Importe de novo para tentar \
         outra vez.",
    ),
    (
        Key::OtherNoDialog,
        "Não foi possível abrir a janela de seleção de arquivos.",
    ),
    (Key::OtherWhyFolder, "Não foi possível ler esta pasta."),
    (
        Key::OtherWhyOwnFolder,
        "O Open Record guarda os próprios clipes nesta pasta ou dentro dela. Escolha a \
         do Medal.",
    ),
    (
        Key::OtherWhyNoRecordings,
        "A pasta de gravações não pode ser usada. Verifique-a em Configurações, \
         Gravação.",
    ),
    (
        Key::OtherWhyNoSpace,
        "Não há espaço livre suficiente no disco da pasta de gravações.",
    ),
    (Key::OtherWhyCancelled, "A cópia foi cancelada."),
    (Key::OtherWhyClip, "Não foi possível ler um clipe."),
    (Key::OtherWhyWrite, "Não foi possível gravar uma cópia."),
];
