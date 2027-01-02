//! The Portuguese texts of `english_hotkeys.rs`.

use super::Key;

/// The keys of the Hotkeys page and the shortcuts it lists with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::HotkeysProduction, "Produção"),
    (
        Key::HotkeysProductionScope,
        "Em qualquer lugar da aba Produção",
    ),
    (Key::HotkeysScenes, "Cenas e fontes"),
    (
        Key::HotkeysScenesScope,
        "Enquanto a barra lateral de cenas está em foco",
    ),
    (Key::HotkeysPreview, "Prévia"),
    (
        Key::HotkeysPreviewScope,
        "Depois de clicar na tela da prévia",
    ),
    (Key::HotkeysChat, "Abrir ou fechar o chat"),
    (
        Key::HotkeysPerformance,
        "Abrir ou fechar o painel de desempenho",
    ),
    (Key::HotkeysMixer, "Recolher ou expandir o mixer"),
    (
        Key::HotkeysClose,
        "Fechar o painel aberto ou sair do modo só prévia",
    ),
    (
        Key::HotkeysPreviewOnly,
        "Mostrar só a prévia ou a aba inteira",
    ),
    (Key::HotkeysRecord, "Iniciar ou parar a gravação"),
    (Key::HotkeysStudioMode, "Ativar ou desativar o modo estúdio"),
    (
        Key::HotkeysTransition,
        "Enviar a prévia para o programa no modo estúdio",
    ),
    (
        Key::HotkeysSwap,
        "Trocar a prévia e o programa entre si no modo estúdio",
    ),
    (
        Key::HotkeysCanvas,
        "Escolher as telas em que uma transição age: ambas, PC ou Mobile",
    ),
    (
        Key::HotkeysSaveClip1,
        "Salvar um clipe com a primeira duração curta",
    ),
    (
        Key::HotkeysSaveClip2,
        "Salvar um clipe com a segunda duração curta",
    ),
    (
        Key::HotkeysSaveClip3,
        "Salvar um clipe com a terceira duração curta",
    ),
    (Key::HotkeysSaveClip, "Salvar um clipe dos últimos momentos"),
    (
        Key::HotkeysLibrary,
        "Abrir ou fechar a biblioteca de gravações",
    ),
    (
        Key::HotkeysDelayOn,
        "Ativar o último Atraso instantâneo usado",
    ),
    (Key::HotkeysDelayOff, "Desativar o Atraso instantâneo"),
    (
        Key::HotkeysDelayIncrease,
        "Aumentar o atraso para a próxima predefinição integrada",
    ),
    (
        Key::HotkeysDelayDecrease,
        "Reduzir o atraso para a próxima predefinição integrada",
    ),
    (
        Key::HotkeysDelayPreset,
        "Aplicar a próxima das suas predefinições de atraso",
    ),
    (
        Key::HotkeysDelayEmergency,
        "Proteção de emergência: reter o que for capturado a partir de agora",
    ),
    (
        Key::HotkeysDelayReturn,
        "Sair do Atraso instantâneo e voltar ao vivo",
    ),
    (Key::HotkeysScene1, "Mostrar a cena 1 da lista"),
    (Key::HotkeysScene2, "Mostrar a cena 2 da lista"),
    (Key::HotkeysScene3, "Mostrar a cena 3 da lista"),
    (Key::HotkeysScene4, "Mostrar a cena 4 da lista"),
    (Key::HotkeysScene5, "Mostrar a cena 5 da lista"),
    (Key::HotkeysScene6, "Mostrar a cena 6 da lista"),
    (Key::HotkeysScene7, "Mostrar a cena 7 da lista"),
    (Key::HotkeysScene8, "Mostrar a cena 8 da lista"),
    (Key::HotkeysScene9, "Mostrar a cena 9 da lista"),
    (Key::HotkeysUndo, "Desfazer a última edição de cena"),
    (Key::HotkeysRedo, "Refazer a última edição desfeita"),
    (Key::HotkeysRename, "Renomear a cena ou fonte em foco"),
    (
        Key::HotkeysRemove,
        "Remover a cena em foco ou as fontes selecionadas, após confirmação",
    ),
    (Key::HotkeysDuplicate, "Duplicar a cena ou fonte em foco"),
    (Key::HotkeysRowMenu, "Abrir o menu da linha em foco"),
    (
        Key::HotkeysMoveUp,
        "Subir uma linha a cena ou fonte em foco",
    ),
    (
        Key::HotkeysMoveDown,
        "Descer uma linha a cena ou fonte em foco",
    ),
    (
        Key::HotkeysCancel,
        "Fechar o menu, o campo de nome ou a pergunta de remoção",
    ),
    (Key::HotkeysVisibility, "Mostrar ou ocultar a fonte em foco"),
    (Key::HotkeysLock, "Bloquear ou desbloquear a fonte em foco"),
    (Key::HotkeysFit, "Ajustar a fonte em foco à tela"),
    (
        Key::HotkeysResetTransform,
        "Redefinir posição, tamanho, rotação e recorte da fonte em foco",
    ),
    (
        Key::HotkeysStopDrag,
        "Parar de arrastar e desfazer o movimento",
    ),
    (
        Key::HotkeysItemMenu,
        "Abrir o menu do item selecionado ou da tela",
    ),
    (
        Key::HotkeysItemVisibility,
        "Mostrar ou ocultar o item selecionado",
    ),
    (
        Key::HotkeysItemLock,
        "Bloquear ou desbloquear o item selecionado",
    ),
    (Key::HotkeysItemFit, "Ajustar o item selecionado à tela"),
    (
        Key::HotkeysItemReset,
        "Redefinir posição, tamanho, rotação e recorte do item selecionado",
    ),
    (
        Key::HotkeysItemRemove,
        "Remover os itens selecionados da tela deles",
    ),
    (
        Key::HotkeysEditTransform,
        "Abrir ou fechar o editor de transformação, em qualquer lugar da aba",
    ),
    (
        Key::HotkeysInspect,
        "Abrir o inspetor na fonte selecionada, em qualquer lugar da aba",
    ),
    (
        Key::HotkeysNudgeLeft,
        "Mover o item selecionado um pixel para a esquerda",
    ),
    (
        Key::HotkeysNudgeRight,
        "Mover o item selecionado um pixel para a direita",
    ),
    (
        Key::HotkeysNudgeUp,
        "Mover o item selecionado um pixel para cima",
    ),
    (
        Key::HotkeysNudgeDown,
        "Mover o item selecionado um pixel para baixo",
    ),
    (
        Key::HotkeysNudgeLeftFar,
        "Mover o item selecionado dez pixels para a esquerda",
    ),
    (
        Key::HotkeysNudgeRightFar,
        "Mover o item selecionado dez pixels para a direita",
    ),
    (
        Key::HotkeysNudgeUpFar,
        "Mover o item selecionado dez pixels para cima",
    ),
    (
        Key::HotkeysNudgeDownFar,
        "Mover o item selecionado dez pixels para baixo",
    ),
    (Key::HotkeysNoKeys, "sem teclas"),
    (Key::HotkeysSavedNone, "“{action}” está sem teclas de novo."),
    (Key::HotkeysFixedScenes, "Esta tecla não pode ser alterada."),
    (
        Key::HotkeysFixedPreview,
        "Esc não pode ser alterada; as outras teclas abaixo são alteradas na lista de \
         cenas e fontes.",
    ),
    (
        Key::HotkeysMovesInLists,
        "{keys} percorre as listas. Segure Ctrl ou Alt junto.",
    ),
    (
        Key::HotkeysMovesInListsMac,
        "{keys} percorre as listas. Segure Cmd, Control ou Option junto.",
    ),
    (
        Key::HotkeysMixerKeys,
        "O mixer, o patchbay e a matriz de roteamento mantêm as próprias teclas.",
    ),
    (
        Key::HotkeysHeldByMixer,
        "{keys} é usado pelo mixer, pelo patchbay e pela matriz de roteamento. Escolha \
         outras teclas.",
    ),
    (
        Key::HotkeysUnreadable,
        "{keys} não pode ser guardado como atalho. Tente outras teclas.",
    ),
    (
        Key::HotkeysControlKey,
        "{keys} é usado pelos controles: Tab, Enter, Espaço, Esc, as setas e as teclas \
         de edição não podem ser atalhos.",
    ),
    (
        Key::HotkeysNeedsModifier,
        "{keys} atrapalharia a digitação. Segure Ctrl ou Alt junto, ou use uma tecla \
         de função.",
    ),
    (
        Key::HotkeysNeedsModifierMac,
        "{keys} atrapalharia a digitação. Segure Cmd ou Control junto, ou use uma \
         tecla de função.",
    ),
    (
        Key::HotkeysSystemKey,
        "{keys} pertence ao sistema. Use Ctrl ou Alt.",
    ),
    (
        Key::HotkeysTextEditing,
        "{keys} seleciona, copia, recorta ou cola em campos de texto. Tente outras \
         teclas.",
    ),
    (
        Key::HotkeysTaken,
        "{keys} já é usado por “{action}”. Escolha outras teclas ou mude esse atalho \
         primeiro.",
    ),
    (
        Key::HotkeysTakenByPreset,
        "{keys} aplica sua predefinição de atraso “{name}”. Escolha outras teclas ou \
         mude-a primeiro na página Atraso instantâneo.",
    ),
    (Key::HotkeysRegistering, "Registrando no sistema…"),
    (
        Key::HotkeysUnfit,
        "{keys} não funciona em segundo plano; por isso, só funciona enquanto o Open \
         Record está em primeiro plano. Uma letra, um número ou F1 a F24 com Ctrl ou \
         Alt funciona.",
    ),
    (
        Key::HotkeysWindowsKey,
        "{keys} contém a tecla {key}, reservada pelo sistema; por isso, só funciona \
         enquanto o Open Record está em primeiro plano.",
    ),
    (
        Key::HotkeysF12,
        "O Windows reserva F12 para o depurador; por isso, ela só funciona enquanto o \
         Open Record está em primeiro plano. Escolha outras teclas.",
    ),
    (
        Key::HotkeysHeldByOther,
        "Outro programa usa {keys}; por isso, o Open Record não recebe estas teclas, \
         em primeiro ou segundo plano, enquanto esse programa estiver aberto. Escolha \
         outras teclas ou feche o programa.",
    ),
    (
        Key::HotkeysRefused,
        "O sistema recusou {keys}; por isso, só funciona enquanto o Open Record está \
         em primeiro plano.",
    ),
    (
        Key::HotkeysUnavailable,
        "Atalhos globais não estão disponíveis aqui. O atalho só funciona enquanto o \
         Open Record está em primeiro plano.",
    ),
    (
        Key::HotkeysNeedsPermission,
        "Atalhos globais precisam de uma permissão. O atalho só funciona enquanto o \
         Open Record está em primeiro plano.",
    ),
    (
        Key::HotkeysBusy,
        "Os atalhos globais já estão registrados. O atalho só funciona enquanto o Open \
         Record está em primeiro plano.",
    ),
    (
        Key::HotkeysNotRegistered,
        "Não foi possível registrar os atalhos globais. O atalho só funciona enquanto \
         o Open Record está em primeiro plano.",
    ),
    (
        Key::HotkeysSwitchNotSaved,
        "Não foi possível salvar esta opção: {error}. Nada mudou.",
    ),
    (Key::HotkeysOr, "ou"),
    (Key::HotkeysSpoken, "{keys}: {action}"),
    (Key::HotkeysInBackground, "Em segundo plano"),
    (
        Key::HotkeysPageHint,
        "{scope}. Mude um atalho e pressione as novas teclas.",
    ),
    (Key::HotkeysResetAll, "Redefinir tudo"),
    (
        Key::HotkeysResetAllName,
        "Devolver as teclas padrão a todos os atalhos da aba Produção",
    ),
    (Key::HotkeysCancelRecording, "Cancelar"),
    (Key::HotkeysChange, "Mudar"),
    (
        Key::HotkeysStopRecording,
        "Parar de registrar teclas para {action}",
    ),
    (
        Key::HotkeysChangeName,
        "Mudar o atalho de {action}, agora {keys}",
    ),
    (Key::HotkeysReset, "Redefinir"),
    (
        Key::HotkeysResetName,
        "Devolver a {action} as teclas padrão, {keys}",
    ),
    (
        Key::HotkeysBackgroundName,
        "{action} funciona quando o Open Record está em segundo plano",
    ),
    (
        Key::HotkeysPressName,
        "Pressione as novas teclas para {action}. Esc cancela.",
    ),
    (Key::HotkeysPress, "Pressione as novas teclas"),
    (Key::HotkeysSaved, "“{action}” agora é {keys}."),
    (Key::HotkeysSavedDefault, "“{action}” voltou para {keys}."),
    (
        Key::HotkeysAllDefault,
        "Todos os atalhos voltaram para as teclas padrão.",
    ),
    (
        Key::HotkeysNotSaved,
        "Não foi possível salvar os atalhos: {error}. Nada mudou.",
    ),
];
