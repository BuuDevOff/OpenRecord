//! The Portuguese texts of `english_software_encoding.rs`.

use super::Key;

/// The keys of encoding on the processor with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::SoftwareLargeMemory,
        "Este computador codifica com o processador, e gravar e transmitir estas telas \
         pode usar até {needed} GB de memória, dos quais {free} GB estão livres agora. \
         Antes de começar, feche outros programas, desative uma tela ou diminua o \
         tamanho dela.",
    ),
    (
        Key::SoftwareLargeMemorySmall,
        "Este computador codifica com o processador, e gravar e transmitir estas telas \
         pode usar até {needed} GB de memória, dos quais {free} GB estão livres agora. \
         Antes de começar, feche outros programas ou desative uma tela.",
    ),
    (
        Key::SoftwareBehind,
        "Este computador não codifica rápido o bastante: {percent}% das imagens ficam \
         de fora.",
    ),
    (
        Key::SoftwareBehindFasterPreset,
        "O som está completo, e uma gravação é reproduzida normalmente. Na próxima \
         vez, escolha uma predefinição mais rápida em Configurações > Saída, ou uma \
         tela menor ou uma taxa de quadros mais baixa em Configurações > Vídeo.",
    ),
    (
        Key::SoftwareBehindSmallerPicture,
        "O som está completo, e uma gravação é reproduzida normalmente. Na próxima \
         vez, escolha uma tela menor ou uma taxa de quadros mais baixa em \
         Configurações > Vídeo.",
    ),
    (
        Key::SoftwareBehindLessWork,
        "O som está completo, e uma gravação é reproduzida normalmente. Na próxima \
         vez, escolha uma taxa de quadros mais baixa ou desative uma tela em \
         Configurações > Vídeo, ou feche outros programas. Configurações > Saída \
         explica por que um codificador mais rápido não é usado.",
    ),
];
