//! The Portuguese texts of `english_import_report.rs`.

use super::Key;

/// The keys of the report with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::ImportReportTitle, "Relatório de importação"),
    (
        Key::ImportReportIntro,
        "O que aconteceu com cada item do arquivo. O Open Record só leu o arquivo e \
         não o alterou.",
    ),
    (Key::ImportReportClose, "Fechar o relatório de importação"),
    (Key::ImportReportShow, "Mostrar por estado"),
    (
        Key::ImportReportAgain,
        "Mostrar o último relatório de importação",
    ),
    (Key::ImportReportCount, "{state} ({count})"),
    (Key::ImportReportAll, "Tudo"),
    (Key::ImportReportCompatible, "Compatível"),
    (Key::ImportReportConverted, "Convertido"),
    (Key::ImportReportPartly, "Importado em parte"),
    (Key::ImportReportPluginNeeded, "Precisa de plugin"),
    (Key::ImportReportNotSupported, "Não compatível"),
    (Key::ImportReportNone, "Nada está neste estado."),
    (Key::ImportReportMore, "Mostrar mais {count}"),
    (Key::ImportReportScene, "Cena"),
    (Key::ImportReportGroup, "Grupo"),
    (Key::ImportReportSource, "Fonte"),
    (Key::ImportReportFilter, "Filtro"),
    (Key::ImportReportFilterOf, "Filtro de {name}"),
    (Key::ImportReportShortcuts, "Atalhos de teclado"),
    (Key::ImportReportTransition, "Transição"),
    (Key::ImportReportScript, "Script"),
    (Key::ImportReportRow, "{name}. {thing}. {state}. {why}"),
    (
        Key::ImportReportOffered,
        "O plugin {plugin} foi feito para isso. Depois de instalar, adicione-o você \
         mesmo às suas cenas.",
    ),
    (Key::ImportReportOpen, "Ver no Marketplace"),
    (
        Key::ImportReportOpenName,
        "Ver {plugin} no Marketplace, para {name}",
    ),
    (
        Key::ImportReportNotYet,
        "O Open Record ainda não tem um equivalente.",
    ),
    (
        Key::ImportReportNothing,
        "O Open Record não tem nada desse tipo.",
    ),
    (
        Key::ImportWhyTarget,
        "O que este item captura não foi encontrado aqui. Escolha de novo.",
    ),
    (
        Key::ImportWhyContent,
        "Não foi possível usar o arquivo, endereço ou texto. Defina de novo.",
    ),
    (
        Key::ImportWhySound,
        "Os sons são configurados no mixer. Adicione-o lá.",
    ),
    (
        Key::ImportWhySoundEffect,
        "Os efeitos de um som são configurados no mixer. Adicione-o lá.",
    ),
    (
        Key::ImportWhyVolume,
        "O volume, balanço, atraso de áudio, monitoramento ou mudo não foi importado. \
         Defina-os no mixer.",
    ),
    (
        Key::ImportWhyUnused,
        "Nenhuma cena importada mostra este item, então ele ficou de fora.",
    ),
    (
        Key::ImportWhyMissing,
        "Uma cena mostra este item, mas ele não está no arquivo.",
    ),
    (
        Key::ImportWhyOwnerLeftOut,
        "O item em que ele estava ficou de fora.",
    ),
    (
        Key::ImportWhyNotOnSource,
        "Estava em uma cena ou em um grupo. Aqui, os filtros ficam só nas fontes.",
    ),
    (
        Key::ImportWhyBlend,
        "O modo de mesclagem não foi importado.",
    ),
    (
        Key::ImportWhyScaling,
        "O filtro de escala não foi importado como era.",
    ),
    (
        Key::ImportWhyBounds,
        "Agora pode ser desenhado maior do que o próprio tamanho.",
    ),
    (
        Key::ImportWhyGroupBox,
        "O recorte ou a caixa do grupo não foi importado.",
    ),
    (
        Key::ImportWhyItemTransition,
        "A transição usada quando ele aparece ou some não foi importada.",
    ),
    (
        Key::ImportWhyNested,
        "As cenas que esta mostrava foram retiradas: formavam um ciclo ou estavam \
         aninhadas demais.",
    ),
    (
        Key::ImportWhyFolders,
        "As pastas não foram importadas. O conteúdo delas foi.",
    ),
    (
        Key::ImportWhyTooMany,
        "O arquivo contém mais do que o Open Record consegue manter em um só lugar.",
    ),
    (
        Key::ImportWhyFont,
        "A fonte das letras não foi importada. O Open Record desenha os textos com a \
         dele.",
    ),
    (
        Key::ImportWhyCropOff,
        "Este recorte estava desativado, então ficou de fora.",
    ),
    (
        Key::ImportWhyCropBySize,
        "Este recorte define um tamanho e uma posição. Só recortes a partir das bordas \
         são importados.",
    ),
    (
        Key::ImportWhyMaskKind,
        "Esta máscara soma ou multiplica uma imagem. Só máscaras que escondem são \
         importadas.",
    ),
    (
        Key::ImportWhyStrength,
        "Os valores foram importados, mas a imagem pode ficar um pouco diferente.",
    ),
    (
        Key::ImportWhySettings,
        "Estas configurações não foram lidas: {names}.",
    ),
    (
        Key::ImportWhyNeverBrought,
        "O Open Record não importa isto. Configure de novo aqui.",
    ),
];
