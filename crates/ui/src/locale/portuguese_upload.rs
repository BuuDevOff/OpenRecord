//! The Portuguese texts of `english_upload.rs`.

use super::Key;

/// The keys of the upload and the relay with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::DestinationPlainRtmp,
        "RTMP não é criptografado: qualquer pessoa no caminho pode ler a chave de \
         transmissão. Escolha RTMPS quando o serviço oferecer.",
    ),
    (Key::UploadSection, "Upload e relay"),
    (
        Key::UploadUnavailable,
        "Não é possível configurar o upload e o relay nesta versão.",
    ),
    (Key::UploadReading, "Lendo as configurações de upload…"),
    (
        Key::UploadReadFailed,
        "Não foi possível ler as configurações de upload: {reason}",
    ),
    (Key::UploadSpeed, "Velocidade de upload (kb/s)"),
    (
        Key::UploadSpeedHelp,
        "Entrar ao vivo avisa quando a transmissão precisa de mais. Deixe vazio se \
         você não souber.",
    ),
    (
        Key::UploadSpeedNotANumber,
        "Digite um número inteiro de kb/s ou deixe o campo vazio.",
    ),
    (Key::UploadSpeedOutOfRange, "Digite um número de 1 a {max}."),
    (Key::UploadSpeedSave, "Salvar velocidade de upload"),
    (Key::UploadRelay, "Relay"),
    (
        Key::UploadRelayHelp,
        "Seu próprio servidor recebe a transmissão uma vez e a repassa para os seus \
         canais.",
    ),
    (Key::UploadRelayUrl, "URL do servidor de relay"),
    (
        Key::UploadRelayUrlHelp,
        "Um endereço rtmp:// ou rtmps://, sem a chave de transmissão.",
    ),
    (
        Key::UploadRelayUrlRefused,
        "Este endereço não pode ser usado: {reason}.",
    ),
    (Key::UploadRelayKeyField, "Chave de transmissão do relay"),
    (
        Key::UploadRelayKeyNew,
        "Cole a chave de transmissão do relay, se ele pedir uma",
    ),
    (
        Key::UploadRelayKeySaved,
        "Há uma chave salva; digite uma nova para substituí-la",
    ),
    (Key::UploadRelaySwitch, "Transmitir pelo relay"),
    (
        Key::UploadRelaySwitchHelp,
        "Desativado: Entrar ao vivo envia a transmissão diretamente a cada destino \
         ativado.",
    ),
    (Key::UploadRelaySave, "Salvar relay"),
    (Key::UploadRelayRemove, "Remover relay"),
    (
        Key::UploadSaved,
        "Salvo. Entrar ao vivo usa isto a partir do próximo início.",
    ),
    (
        Key::UploadNotSaved,
        "Não foi possível salvar a alteração: {reason}",
    ),
    (
        Key::SearchWordsUpload,
        "Largura de banda, velocidade, upload, relay, retransmissão, restream, servidor",
    ),
];
