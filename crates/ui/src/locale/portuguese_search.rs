//! The Portuguese texts of `english_search.rs`.

use super::Key;

/// The keys of the Settings search with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SearchField, "Buscar nas configurações"),
    (Key::SearchResults, "Resultados da busca"),
    (
        Key::SearchNone,
        "Nada nas Configurações corresponde a “{query}”. Tente outra palavra.",
    ),
    (
        Key::SearchKeys,
        "As setas para cima e para baixo escolhem um resultado, Enter abre e Esc limpa \
         a busca.",
    ),
    (Key::SearchWordsTheme, "Tema, escuro, claro, cores"),
    (
        Key::SearchWordsGlass,
        "Vidro, transparência, translúcido, fosco",
    ),
    (
        Key::SearchWordsDisplay,
        "Exibição, monitor, tela, tamanho, zoom, animação",
    ),
    (
        Key::SearchWordsOpacity,
        "Opacidade da janela, transparência, transparente, translúcido",
    ),
    (Key::SearchWordsBlur, "Desfoque, fosco, fundo, atrás"),
    (Key::SearchWordsMaterial, "Acrílico, Mica, papel de parede"),
    (Key::SearchWordsLight, "Luz ambiente, cor, reflexos, bordas"),
    (Key::SearchWordsGlow, "Halo, brilho, controles ativos"),
    (
        Key::SearchWordsOpaque,
        "Opaco, sólido, sem vidro, transparência",
    ),
    (
        Key::SearchWordsOpaqueCanvases,
        "Telas opacas, prévia, sólido, fundo",
    ),
    (Key::SearchWordsPointer, "Mouse, cursor, ponteiro, reflexo"),
    (
        Key::SearchWordsScale,
        "Escala, tamanho, zoom, maior, menor, texto",
    ),
    (
        Key::SearchWordsMotion,
        "Animação, reduzir animações, movimento",
    ),
    (
        Key::SearchWordsPreviewQuality,
        "Qualidade da prévia, resolução, desempenho, pixels",
    ),
    (
        Key::SearchWordsLayout,
        "Layout, organizar, painéis, foco, mixer, predefinições",
    ),
    (Key::SearchWordsSelection, "Faixas, telas, gravadas"),
    (
        Key::SearchWordsClips,
        "Replay, últimos momentos, jogo, duração, som, inicialização",
    ),
    (
        Key::SearchWordsEncoder,
        "Codificador, codec, taxa de bits, bitrate, qualidade, H.264, HEVC, AV1, placa \
         de vídeo",
    ),
    (
        Key::SearchWordsSources,
        "Microfone, entrada, aplicativo, jogo, adicionar, atraso, sincronia, buffer, \
         latência",
    ),
    (
        Key::SearchWordsSystem,
        "Sistema, computador, GPU, placa de vídeo, recursos, drivers",
    ),
    (
        Key::SearchWordsOther,
        "OBS Studio, Streamlabs, Medal, importar, perfil, coleção de cenas, clipes",
    ),
    (
        Key::SearchWordsNotifications,
        "Notificações, alertas, avisos, sistema, Windows, segundo plano",
    ),
    (
        Key::SearchWordsBackground,
        "Globais, atalhos, teclas, jogo, segundo plano",
    ),
];
