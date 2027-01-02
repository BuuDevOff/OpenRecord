//! The Portuguese texts of `english_inspect.rs`.

use super::Key;

/// The keys of the source inspector's panel with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::InspectCloseName, "Fechar o inspetor"),
    (Key::InspectClose, "Fechar"),
    (
        Key::InspectInstances,
        "Esta fonte é usada em {count} lugares. O que você ajusta aqui vale só para \
         este.",
    ),
    (Key::InspectItemOpacity, "Opacidade do item"),
    (Key::InspectBlend, "Modo de mesclagem"),
    (Key::InspectBlendName, "Modo de mesclagem {mode}"),
    (Key::InspectFilterOn, "{filter} {number} ativado"),
    (Key::InspectUp, "Subir"),
    (Key::InspectDown, "Descer"),
    (Key::InspectRemove, "Remover"),
    (Key::InspectUpName, "Subir {filter} {number}"),
    (Key::InspectDownName, "Descer {filter} {number}"),
    (Key::InspectRemoveName, "Remover {filter} {number}"),
    (Key::InspectKeyColor, "Cor do chroma key"),
    (Key::InspectKeyColorName, "Cor do chroma key {name}"),
    (Key::InspectChooseName, "Escolher a imagem da máscara"),
    (Key::InspectChoose, "Escolher…"),
    (Key::InspectNoImage, "Nenhuma imagem: nada é mascarado."),
    (Key::InspectClearName, "Limpar a imagem da máscara"),
    (Key::InspectClear, "Limpar"),
    (Key::InspectMaskChannel, "Canal da máscara"),
    (Key::InspectChannel, "Canal"),
    (Key::InspectAlpha, "Alfa"),
    (Key::InspectLuma, "Luminância"),
    (Key::InspectMaskChannelName, "Canal da máscara {name}"),
    (Key::InspectInvertName, "Inverter a máscara"),
    (Key::InspectInvert, "Inverter"),
    (Key::InspectTitle, "Efeitos de {name}"),
    (
        Key::InspectFilters,
        "Filtros, na ordem em que são aplicados",
    ),
    (Key::InspectNoFilter, "Nenhum filtro ainda."),
    (
        Key::InspectNoSource,
        "Só um item que mostra uma fonte aceita opacidade, modo de mesclagem ou \
         filtros.",
    ),
    (
        Key::InspectNotApplied,
        "A mudança não foi aplicada: {error}.",
    ),
    (Key::InspectMagenta, "Magenta"),
    (Key::InspectReconnectName, "Reconectar a fonte"),
];
