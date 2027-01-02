//! The Portuguese texts of `english_browser.rs`.

use super::Key;

/// The keys of the browser sources with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceKindBrowser, "Navegador"),
    (Key::BrowserNoPage, "Nenhuma página escolhida."),
    (Key::BrowserAddress, "Endereço web…"),
    (Key::BrowserFile, "Escolher uma página local…"),
    (Key::BrowserSize, "Tamanho…"),
    (Key::BrowserFps, "Quadros por segundo"),
    (Key::BrowserCss, "Folha de estilo personalizada…"),
    (
        Key::BrowserMuted,
        "A página fica muda: o som dela não é gravado, transmitido nem ouvido.",
    ),
    (Key::BrowserReload, "Recarregar a página"),
    (Key::BrowserSwitch, "Todas as fontes de navegador"),
    (Key::BrowserAddressField, "Endereço web, http ou https"),
    (
        Key::BrowserSizeField,
        "Largura e altura em pixels, por exemplo 1920×1080",
    ),
    (
        Key::BrowserCssField,
        "Folha de estilo, \\\n para uma nova linha",
    ),
    (
        Key::BrowserNotChanged,
        "Configuração não alterada. {reason}",
    ),
    (
        Key::BrowserRefusedScheme,
        "Só é possível abrir endereços http e https. Para um arquivo, escolha uma \
         página local.",
    ),
    (
        Key::BrowserRefusedAddress,
        "Isto não é um endereço web: confira o nome do site e não use espaços nem \
         nomes de usuário.",
    ),
    (
        Key::BrowserRefusedLong,
        "O endereço tem mais de 2048 bytes.",
    ),
    (
        Key::BrowserRefusedFile,
        "O caminho deste arquivo não pode ser usado.",
    ),
    (
        Key::BrowserRefusedSize,
        "Digite dois lados entre 16 e 4096 pixels, por exemplo 1920×1080.",
    ),
    (
        Key::BrowserRefusedFps,
        "Escolha entre 1 e 60 quadros por segundo.",
    ),
    (
        Key::BrowserRefusedCss,
        "A folha de estilo tem mais de 8192 bytes ou contém um caractere de controle.",
    ),
    (
        Key::PageNoPage,
        "Escolha uma página web ou um arquivo local.",
    ),
    (
        Key::PageNotInThisBuild,
        "Esta versão não consegue desenhar páginas web.",
    ),
    (
        Key::PageTurnedOff,
        "As fontes de navegador estão desativadas.",
    ),
    (
        Key::PageRuntimeMissing,
        "O Microsoft Edge WebView2 Runtime não está instalado ou é antigo demais. O \
         Open Record não o instala.",
    ),
    (
        Key::PageBrowserMissing,
        "Nenhum navegador capaz de desenhar páginas web foi encontrado. Instale \
         Chromium, Google Chrome, Microsoft Edge, Brave ou Vivaldi e recarregue a \
         página.",
    ),
    (
        Key::PageNotLoaded,
        "Não foi possível carregar a página. Uma nova tentativa é feita de tempos em \
         tempos.",
    ),
    (
        Key::PageFileMissing,
        "O arquivo da página não foi encontrado. Ele é procurado de novo de tempos em \
         tempos.",
    ),
    (Key::PageStopped, "A página parou; ela está sendo reaberta."),
    (
        Key::PageStoppedTooOften,
        "A página parou várias vezes. Recarregue-a para tentar de novo.",
    ),
    (
        Key::PageTooMuchMemory,
        "A página usou mais memória do que o permitido e foi fechada. Recarregue-a \
         para tentar de novo.",
    ),
    (
        Key::PageNotOpened,
        "Não foi possível abrir a página. Recarregue-a para tentar de novo.",
    ),
];
