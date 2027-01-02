//! The Portuguese texts of `english_output.rs`.

use super::Key;

/// The keys of the encoder section with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::OutputCodecLabel, "Codec da gravação"),
    (Key::OutputCodecAutomatic, "Automático"),
    (
        Key::OutputCodecAutomaticHelp,
        "Recomendado: AV1, codificado por esta placa de vídeo. Durante uma transmissão \
         ou com os clipes ativados, a gravação usa o mesmo codificador deles, em H.264.",
    ),
    (Key::OutputCodecUsual, "Igual ao da transmissão"),
    (
        Key::OutputCodecAv1Help,
        "Codificado na placa de vídeo, separado da transmissão, sem quadros B.",
    ),
    (
        Key::OutputCodecNoAv1,
        "Esta placa de vídeo não codifica AV1: escolha outro codec. Uma GeForce RTX 40 \
         ou mais nova codifica.",
    ),
    (
        Key::OutputCodecVp9Help,
        "Codificado no processador, separado da transmissão: no máximo 1280×720 a 30 \
         quadros por segundo.",
    ),
    (
        Key::OutputCodecNoVp9,
        "VP9 não está disponível: este computador não tem codificador para ele. Ele \
         vem com as Extensões de Vídeo VP9, da Microsoft Store; inicie o Open Record \
         de novo depois de instalá-las.",
    ),
    (
        Key::RemuxNotVp9,
        "Gravações em VP9 não são convertidas: o Open Record não grava VP9 em um MP4 \
         clássico.",
    ),
    (Key::OutputEncoderSection, "Codificador de vídeo"),
    (
        Key::OutputEncoderUnknown,
        "Esta versão não informa qual codificador grava, então não é possível ajustar \
         as configurações dele aqui.",
    ),
    (
        Key::OutputEncoderReading,
        "Lendo as configurações do codificador…",
    ),
    (Key::OutputEncoderBackend, "Configurações de {name}."),
    (
        Key::EncoderWhyNvenc,
        "Os vídeos são codificados em H.264 pela placa de vídeo NVIDIA, com NVENC.",
    ),
    (
        Key::EncoderWhyCard,
        "Os vídeos são codificados em H.264 pela placa de vídeo {vendor}.",
    ),
    (
        Key::EncoderWhyOtherCard,
        "Os vídeos são codificados em H.264 pela placa de vídeo.",
    ),
    (
        Key::EncoderWhyMicrosoft,
        "Os vídeos são codificados em H.264 no processador.",
    ),
    (
        Key::EncoderWhyAv1,
        "Os vídeos são codificados em AV1 no processador, em tamanho pequeno.",
    ),
    (
        Key::EncoderWhyNoNvidia,
        "O NVENC não é usado: nenhuma placa de vídeo NVIDIA foi encontrada.",
    ),
    (
        Key::EncoderWhyNvencNotOffered,
        "O NVENC não é usado: a placa de vídeo NVIDIA ou o driver dela não oferece \
         esse recurso.",
    ),
    (
        Key::EncoderWhyNoHardware,
        "Nenhuma outra placa de vídeo oferece um codificador H.264.",
    ),
    (
        Key::EncoderWhyCardNoDevice,
        "O codificador da placa de vídeo {vendor} não é usado: não foi possível abrir \
         a placa.",
    ),
    (
        Key::EncoderWhyOtherCardNoDevice,
        "O codificador da placa de vídeo não é usado: não foi possível abrir a placa.",
    ),
    (
        Key::EncoderWhyCardNotOpened,
        "O codificador da placa de vídeo {vendor} não é usado: ele não abriu.",
    ),
    (
        Key::EncoderWhyOtherCardNotOpened,
        "O codificador da placa de vídeo não é usado: ele não abriu.",
    ),
    (
        Key::EncoderWhyNoMicrosoft,
        "Este sistema não tem codificador H.264 por software.",
    ),
    (
        Key::EncoderWhyMicrosoftNotOpened,
        "O codificador H.264 por software não é usado: ele não abriu.",
    ),
    (
        Key::EncoderWhyChosenCardMissing,
        "A placa de vídeo escolhida em Configurações > Avançado não está presente: a \
         escolha automática é usada.",
    ),
    (
        Key::EncoderWhyChosenCardNotNvidia,
        "O NVENC não é usado: a placa de vídeo escolhida em Configurações > Avançado \
         não é NVIDIA.",
    ),
    (
        Key::EncoderWhyChosenCardNoEncoder,
        "A placa de vídeo escolhida em Configurações > Avançado não oferece \
         codificador H.264.",
    ),
    (Key::OutputEncoderRate, "Controle da taxa"),
    (Key::OutputEncoderRateCbr, "Taxa de bits constante"),
    (Key::OutputEncoderRateVbr, "Taxa de bits variável"),
    (Key::OutputEncoderRateCq, "Qualidade constante"),
    (Key::OutputEncoderRateCqp, "QP constante"),
    (
        Key::OutputEncoderRateHelp,
        "Taxa de bits constante é boa para transmitir; qualidade constante é boa para \
         gravar.",
    ),
    (Key::OutputEncoderBitrate, "Taxa de bits (kbit/s)"),
    (
        Key::OutputEncoderBitrateHelp,
        "O valor da taxa de bits constante, ou a média da variável.",
    ),
    (Key::OutputEncoderPeak, "Pico (kbit/s)"),
    (
        Key::OutputEncoderPeakHelp,
        "O valor mais alto de uma taxa de bits variável.",
    ),
    (
        Key::OutputEncoderPeakNotHeld,
        "Este codificador segue só a média; ele não respeita o pico.",
    ),
    (Key::OutputEncoderQuality, "Qualidade"),
    (
        Key::OutputEncoderQualityHelp,
        "De 0 a 51: quanto menor, melhor a qualidade e maior o arquivo.",
    ),
    (Key::OutputEncoderKeyframe, "Intervalo de quadros-chave (s)"),
    (
        Key::OutputEncoderKeyframeHelp,
        "As plataformas de transmissão pedem um quadro-chave a cada 2 segundos.",
    ),
    (Key::OutputEncoderBFrames, "Quadros B"),
    (
        Key::OutputEncoderBFramesHelp,
        "Imagens guardadas fora de ordem, até {max}; 0 desativa.",
    ),
    (
        Key::OutputEncoderNoBFrames,
        "Este codificador não gera quadros B.",
    ),
    (Key::OutputEncoderPreset, "Predefinição"),
    (Key::OutputEncoderPresetFastest, "Mais rápida"),
    (Key::OutputEncoderPresetFast, "Rápida"),
    (Key::OutputEncoderPresetBalanced, "Equilibrada"),
    (Key::OutputEncoderPresetQuality, "Qualidade"),
    (Key::OutputEncoderPresetBest, "Melhor"),
    (
        Key::OutputEncoderPresetHelp,
        "Neste codificador: {parameters}.",
    ),
    (Key::OutputEncoderLowLatency, "Baixa latência"),
    (
        Key::OutputEncoderLowLatencyHelp,
        "Cada imagem sai mais cedo.",
    ),
    (Key::OutputEncoderEmpty, "Digite um valor."),
    (Key::OutputEncoderNotANumber, "Digite um número inteiro."),
    (
        Key::OutputEncoderRange,
        "Digite um número de {min} a {max}.",
    ),
    (
        Key::OutputEncoderNotOffered,
        "Este codificador não oferece este controle da taxa.",
    ),
    (
        Key::OutputEncoderPeakBelow,
        "O pico deve ser igual ou maior que a média.",
    ),
    (
        Key::OutputEncoderSaved,
        "As configurações do codificador foram salvas.",
    ),
    (
        Key::OutputEncoderNotSaved,
        "Não foi possível salvar as configurações do codificador: {reason}.",
    ),
];
