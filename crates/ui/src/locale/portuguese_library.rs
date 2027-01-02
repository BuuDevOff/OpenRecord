//! The Portuguese texts of `english_library.rs`.

use super::Key;

/// The keys of the recordings library with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::LibraryUnavailable,
        "A biblioteca de gravações não está disponível nesta versão.",
    ),
    (Key::LibraryReading, "Lendo a pasta de gravações…"),
    (
        Key::LibraryNoFolder,
        "Nenhuma pasta de gravações definida. Escolha uma em Configurações, Gravação.",
    ),
    (
        Key::LibraryNoFolderYet,
        "Ainda não há pasta de gravações para abrir.",
    ),
    (
        Key::LibraryEmpty,
        "Nenhuma gravação nesta pasta ainda. Clique em Gravar e o arquivo aparece aqui.",
    ),
    (
        Key::LibraryConvertUnavailable,
        "Converter gravações não está disponível nesta versão.",
    ),
    (
        Key::LibraryDeleteUnavailable,
        "Excluir gravações não está disponível nesta versão.",
    ),
    (
        Key::LibraryDeleteRecording,
        "Este arquivo está sendo gravado.",
    ),
    (
        Key::LibraryBusy,
        "Outro arquivo está sendo convertido, exportado ou excluído.",
    ),
    (
        Key::LibraryStemsUnavailable,
        "Exportar faixas separadas não está disponível nesta versão.",
    ),
    (Key::LibraryDateUnknown, "Data desconhecida"),
    (Key::LibraryJustNow, "Agora mesmo"),
    (Key::LibraryMinutesAgo, "Há {count} min"),
    (Key::LibraryHoursAgo, "Há {count} h"),
    (Key::LibraryYesterday, "Ontem"),
    (Key::LibraryDaysAgo, "Há {count} dias"),
    (Key::LibraryFragmentedMp4, "MP4 fragmentado"),
    (
        Key::LibraryInterrupted,
        "Interrompido: o relatório de recuperação pode repará-lo",
    ),
    (Key::LibraryUnreadable, "Não pode ser lido"),
    (Key::LibraryBeingRecorded, "Sendo gravado"),
    (
        Key::LibraryNewerVersion,
        "Criado por uma versão mais recente",
    ),
    (Key::LibraryRepairedCopy, "Cópia reparada"),
    (Key::LibraryBrought, "De outro programa"),
    (Key::LibraryRefresh, "Atualizar"),
    (Key::LibraryRefreshName, "Atualizar as gravações"),
    (Key::LibraryRefreshHint, "Lê a pasta de gravações de novo."),
    (Key::LibraryOpenFolder, "Abrir pasta"),
    (Key::LibraryOpenFolderName, "Abrir a pasta das gravações"),
    (
        Key::LibraryOpenFolderHint,
        "Abre a pasta de gravações no gerenciador de arquivos.",
    ),
    (Key::LibraryShowInFolder, "Mostrar na pasta"),
    (
        Key::LibraryShowInFolderHint,
        "Abre a pasta do arquivo com ele selecionado.",
    ),
    (Key::LibraryConvert, "Converter para MP4"),
    (
        Key::LibraryConvertHint,
        "Copia a gravação para um MP4 clássico ao lado dela; a gravação permanece.",
    ),
    (Key::LibraryCancel, "Cancelar"),
    (Key::LibraryCancelName, "Cancelar a conversão"),
    (Key::LibraryDelete, "Excluir"),
    (
        Key::LibraryDeleteHint,
        "Pergunta antes de mover o arquivo para a Lixeira.",
    ),
    (Key::LibraryDeleteName, "Excluir {name}"),
    (
        Key::LibraryDeleteQuestion,
        "Mover {name} para a Lixeira? Você poderá restaurar de lá. As cópias \
         convertidas e as faixas exportadas ficam.",
    ),
    (Key::LibraryKeep, "Manter"),
    (Key::LibraryRecordings, "Gravações"),
    (Key::LibraryStems, "Exportar faixas separadas"),
    (Key::LibraryCopyName, "Copiar nome"),
    (
        Key::LibraryCopyNameName,
        "Copiar o nome da pasta de gravações",
    ),
    (
        Key::LibraryCopyNameHint,
        "Coloca o nome da pasta de gravações na área de transferência.",
    ),
    (
        Key::LibraryConvertedBody,
        "A cópia em MP4 está ao lado da gravação, que continua como estava.",
    ),
    (
        Key::LibraryNotConvertedBody,
        "A gravação continua como estava.",
    ),
    (
        Key::LibraryStemsHint,
        "Salva cada faixa de áudio AAC ou PCM em um arquivo WAV com o nome da faixa, \
         em uma pasta ao lado da gravação; a gravação permanece. As faixas Opus e FLAC \
         ficam de fora: o Open Record ainda não consegue decodificá-las.",
    ),
    (
        Key::LibraryStemsCancelName,
        "Cancelar a exportação das faixas separadas",
    ),
    (
        Key::LibraryStemsProgress,
        "Exportando faixas separadas… {percent}%",
    ),
    (Key::LibraryConverted, "Convertido em {name}."),
    (
        Key::LibraryCancelled,
        "A conversão foi cancelada; nada ficou para trás.",
    ),
    (
        Key::LibraryNotConverted,
        "Não foi possível converter {name}: {reason}",
    ),
    (Key::LibraryDeleted, "{name} foi para a Lixeira."),
    (
        Key::LibraryNotDeleted,
        "Não foi possível excluir {name}: {reason}",
    ),
    (
        Key::LibraryStemsExportedOne,
        "{count} faixa exportada para {folder}.",
    ),
    (
        Key::LibraryStemsExportedMany,
        "{count} faixas exportadas para {folder}.",
    ),
    (Key::LibraryStemSkipped, "Faixa {track} ignorada: {reason}"),
    (
        Key::LibraryStemsCancelled,
        "A exportação foi cancelada; nada ficou para trás.",
    ),
    (
        Key::LibraryStemsNotExported,
        "Não foi possível exportar as faixas separadas de {name}: {reason}",
    ),
    (Key::LibraryMissing, "{name} não está mais na pasta."),
    (
        Key::LibraryNoMatch,
        "Nenhuma gravação aqui corresponde ao filtro.",
    ),
    (
        Key::LibraryNoRecordings,
        "O Open Record ainda não salvou nenhuma gravação nesta pasta. Clique em Gravar \
         em Produção e ela aparece aqui.",
    ),
    (
        Key::LibraryNoReplays,
        "Nenhum replay nesta pasta ainda. Salve um com Replay em Produção e ele \
         aparece aqui.",
    ),
    (
        Key::LibraryNoScreenshots,
        "Nenhuma captura de tela nesta pasta ainda. Faça uma com Captura de tela em \
         Produção e ela aparece aqui.",
    ),
    (Key::LibraryReplays, "Replays"),
    (Key::LibraryScreenshots, "Capturas de tela"),
    (Key::LibraryKinds, "O que a biblioteca mostra"),
    (Key::LibraryPlace, "{index} de {count}"),
    (Key::LibraryPrevious, "Anterior"),
    (Key::LibraryNext, "Próximo"),
    (
        Key::LibraryNoResult,
        "Nada corresponde à busca e aos filtros.",
    ),
    (Key::LibrarySearch, "Buscar por nome"),
    (Key::LibrarySort, "Ordenar"),
    (Key::LibraryShow, "Mostrar"),
    (Key::LibraryPeriod, "Data"),
    (Key::LibraryPeriodAny, "Qualquer data"),
    (Key::LibraryPeriodDay, "Últimas 24 horas"),
    (Key::LibraryPeriodWeek, "Últimos 7 dias"),
    (Key::LibraryPeriodMonth, "Últimos 30 dias"),
    (Key::LibraryShelf, "Jogo"),
    (Key::LibraryShelfEvery, "Todos os jogos"),
    (Key::LibraryShelfFavourites, "Favoritos"),
    (Key::LibraryShelfNoGame, "Sem jogo"),
    (Key::LibraryMark, "Adicionar aos favoritos"),
    (Key::LibraryUnmark, "Remover dos favoritos"),
    (
        Key::LibraryMarkHint,
        "Um favorito nunca é removido para liberar espaço.",
    ),
    (Key::LibraryFavouriteName, "{name}, favorito"),
    (
        Key::LibraryNotMarked,
        "Não foi possível salvar os favoritos para {name}.",
    ),
    (Key::LibraryTrimStart, "Começar aqui"),
    (Key::LibraryTrimEnd, "Terminar aqui"),
    (Key::LibraryTrimPart, "De {start} a {end}"),
    (Key::LibraryTrimSave, "Salvar este trecho"),
    (
        Key::LibraryTrimSaveHint,
        "Cria um novo arquivo e mantém este. Sem recodificar, o trecho pode começar \
         alguns segundos antes.",
    ),
    (
        Key::LibraryTrimNothing,
        "Escolha primeiro onde o trecho começa ou termina.",
    ),
    (
        Key::LibraryTrimBackwards,
        "O fim não está depois do início.",
    ),
    (Key::LibraryTrimSaved, "Trecho salvo como {name}."),
    (
        Key::LibraryTrimCancelled,
        "O trecho não foi salvo: cancelado.",
    ),
    (
        Key::LibraryTrimNotSaved,
        "Nenhum trecho de {name} foi salvo. {reason}",
    ),
    (Key::LibraryTrimExact, "Salvar o trecho exato"),
    (
        Key::LibraryTrimExactHint,
        "Cria um novo arquivo que começa e termina nos quadros exatos. Só os poucos \
         quadros necessários para o corte são recodificados.",
    ),
    (
        Key::LibraryEditsUnavailable,
        "O Open Record ainda não consegue recodificar as imagens de um vídeo neste \
         sistema.",
    ),
    (
        Key::LibraryTrimOffer,
        "Não foi possível salvar o trecho exato. Ele pode começar um pouco antes, sem \
         recodificar.",
    ),
    (Key::LibraryTrimOfferSave, "Salvar começando um pouco antes"),
    (Key::LibraryTall, "Versão vertical"),
    (
        Key::LibraryTallHint,
        "Cria uma cópia 9:16 para celulares. Você escolhe qual parte da imagem ela \
         mostra.",
    ),
    (
        Key::LibraryTallNoPicture,
        "O vídeo precisa mostrar uma imagem primeiro.",
    ),
    (Key::LibraryTallAlready, "Este vídeo já é vertical."),
    (Key::LibraryTallFrame, "Moldura vertical"),
    (
        Key::LibraryTallWhere,
        "{percent}% da esquerda para a direita",
    ),
    (
        Key::LibraryTallMove,
        "Arraste a moldura ou mova-a com as setas do teclado.",
    ),
    (Key::LibraryTallSave, "Salvar a versão vertical"),
    (
        Key::LibraryTallSaveHint,
        "Cria um novo arquivo e mantém este. Todos os quadros são recodificados, então \
         um vídeo longo demora.",
    ),
    (Key::LibraryTallCancelHint, "Volta sem salvar nada."),
    (Key::LibraryTallSaved, "Versão vertical salva como {name}."),
    (
        Key::LibraryTallCancelled,
        "A versão vertical não foi salva: cancelada.",
    ),
    (
        Key::LibraryTallNotSaved,
        "Nenhuma versão vertical de {name} foi salva. {reason}",
    ),
    (Key::LibraryTrimSaving, "Salvando…"),
    (Key::LibraryCloseFile, "Fechar"),
    (
        Key::LibraryPlayLater,
        "Este arquivo está sendo gravado. Ele poderá ser reproduzido quando a gravação \
         terminar.",
    ),
    (Key::LibraryPlayer, "Player de vídeo"),
    (
        Key::LibraryPlayerUnavailable,
        "O Open Record ainda não consegue reproduzir vídeos neste sistema. Use Mostrar \
         na pasta para abrir com outro programa.",
    ),
    (Key::LibraryOpening, "Abrindo o vídeo…"),
    (Key::LibraryPlay, "Reproduzir"),
    (Key::LibraryPause, "Pausar"),
    (Key::LibraryPosition, "Posição no vídeo"),
    (Key::LibraryMute, "Silenciar o player"),
    (Key::LibraryUnmute, "Reativar o som do player"),
    (Key::LibraryVolume, "Volume do player"),
    (Key::LibraryPhoto, "Captura de tela"),
    (
        Key::LibraryPhotoUnavailable,
        "Não é possível mostrar imagens nesta versão.",
    ),
    (Key::LibraryZoom, "Zoom"),
    (Key::LibraryZoomFit, "Inteira"),
    (
        Key::LibraryTrashUnavailable,
        "Excluir move os arquivos para a Lixeira, que o Open Record ainda não acessa \
         neste sistema.",
    ),
    (Key::LibraryOrderName, "Ordenar: {order}"),
    (Key::LibraryOrderHint, "Muda a ordem da lista."),
    (Key::LibraryOrderNewest, "Mais recentes primeiro"),
    (Key::LibraryOrderOldest, "Mais antigos primeiro"),
    (Key::LibraryOrderByName, "Por nome"),
    (Key::LibraryOrderLargest, "Maiores primeiro"),
    (Key::LibraryOrderLongest, "Mais longos primeiro"),
    (Key::LibraryFilterName, "Mostrar: {filter}"),
    (
        Key::LibraryFilterHint,
        "Muda quais arquivos a lista mostra.",
    ),
    (Key::LibraryFilterAll, "Todos os arquivos"),
    (Key::LibraryFilterFinished, "Concluídos"),
    (Key::LibraryFilterRepaired, "Cópias reparadas"),
    (Key::LibraryFilterAttention, "Precisa de atenção"),
    (Key::LibraryFilterInProgress, "Sendo gravados"),
    (
        Key::LibraryFolderMissing,
        "A pasta de gravações não está lá. A próxima gravação cria a pasta; se ela \
         fica em outra unidade, conecte essa unidade.",
    ),
    (
        Key::LibraryUnreadFolder,
        "{count} subpasta não pôde ser aberta: verifique as permissões. As gravações \
         dela não aparecem na lista.",
    ),
    (
        Key::LibraryUnreadFolders,
        "{count} subpastas não puderam ser abertas: verifique as permissões. As \
         gravações delas não aparecem na lista.",
    ),
    (Key::LibraryConverting, "Convertendo para MP4…"),
    (
        Key::LibraryStemsExportedBody,
        "A pasta das faixas separadas está ao lado da gravação, que continua como \
         estava.",
    ),
    (
        Key::ServiceLibraryFolderMissing,
        "A pasta de gravações não está mais lá: foi movida, renomeada ou excluída. \
         Escolha-a de novo em Configurações, Gravação; caso contrário, a próxima \
         gravação a recria, vazia.",
    ),
    (
        Key::ServiceLibraryFolderUnreachable,
        "Não é possível acessar a pasta de gravações. Conecte a unidade ou a rede em \
         que ela está e clique em Atualizar.",
    ),
    (
        Key::ServiceLibraryFolderDenied,
        "Você não tem permissão para ler a pasta de gravações. Altere as permissões \
         dela ou escolha outra em Configurações, Gravação.",
    ),
];
