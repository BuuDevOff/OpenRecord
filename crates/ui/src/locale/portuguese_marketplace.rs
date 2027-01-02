//! The Portuguese texts of `english_marketplace.rs`.

use super::Key;

/// The keys of the registry's list with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::MarketplaceBrowseTitle, "Plugins do registro"),
    (Key::MarketplaceSearch, "Pesquisar plugins"),
    (Key::MarketplaceCategory, "Categoria"),
    (Key::MarketplaceAll, "Todos"),
    (Key::MarketplaceRead, "Carregar a lista"),
    (Key::MarketplaceRefresh, "Atualizar a lista"),
    (Key::MarketplaceReading, "Carregando a lista do registro…"),
    (
        Key::MarketplaceNeverRead,
        "A lista ainda não foi carregada. O Open Record só se conecta ao registro \
         quando você clica no botão.",
    ),
    (
        Key::MarketplaceExpired,
        "Esta lista está desatualizada. Atualize-a antes de instalar um plugin dela.",
    ),
    (
        Key::MarketplaceEmpty,
        "O registro não tem nenhum plugin na lista.",
    ),
    (
        Key::MarketplaceNothingFound,
        "Nenhum plugin corresponde a esta pesquisa e categoria.",
    ),
    (
        Key::MarketplaceMore,
        "Mais {count} plugins correspondem. Refine a pesquisa para vê-los.",
    ),
    (Key::MarketplaceAsks, "Permissões: {list}"),
    (Key::MarketplaceAskStorage, "Guardar dados próprios"),
    (
        Key::MarketplaceAskUnknown,
        "{word} (desconhecida nesta versão)",
    ),
    (Key::MarketplaceAdded, "Adicionados por você"),
    (
        Key::MarketplaceAddedBody,
        "Você adicionou estes plugins com o comando “or plugin add”. O registro não os \
         verificou. Para tirar um desta lista, use “or plugin delete”.",
    ),
    (
        Key::MarketplaceAddedFailed,
        "Não foi possível ler o pacote de {name} no local de onde você o adicionou, ou \
         não é mais o mesmo arquivo. Adicione-o de novo com “or plugin add”.",
    ),
    (Key::MarketplaceInstall, "Instalar…"),
    (Key::MarketplaceInstallName, "Instalar {name} {version}"),
    (Key::MarketplaceUpdate, "Atualizar para {version}…"),
    (
        Key::MarketplaceUpdateName,
        "Atualizar {name} de {from} para {version}",
    ),
    (Key::MarketplaceInstalled, "Instalado"),
    (Key::MarketplaceDownloading, "Baixando {name}…"),
    (
        Key::MarketplaceWhyOffline,
        "Não foi possível acessar o registro. Verifique sua conexão e tente de novo.",
    ),
    (
        Key::MarketplaceWhyNotSetUp,
        "A lista precisa ser carregada antes de instalar um plugin dela.",
    ),
    (
        Key::MarketplaceWhyUntrusted,
        "A lista do registro não está assinada pela chave em que o Open Record confia, \
         por isso foi recusada.",
    ),
    (
        Key::MarketplaceWhyUnreadable,
        "Não foi possível ler a resposta do registro. Nada foi alterado.",
    ),
    (
        Key::MarketplaceWhyNewer,
        "A lista do registro precisa de uma versão mais recente do Open Record.",
    ),
    (
        Key::MarketplaceWhyOutOfDate,
        "A lista do registro está desatualizada, por isso foi recusada.",
    ),
    (
        Key::MarketplaceWhyNotOffered,
        "O registro não oferece mais esta versão. Atualize a lista.",
    ),
    (
        Key::MarketplaceWhyStorage,
        "Não foi possível gravar os arquivos do registro neste computador.",
    ),
    (Key::MarketplaceManage, "Neste computador"),
    (
        Key::MarketplaceManageBody,
        "Configurações > Plugins mostra os plugins instalados e o que cada um pode \
         fazer, atualiza, volta à versão anterior e desinstala os plugins, e instala \
         um plugin que você tem em arquivos. Para adicionar um plugin a esta página a \
         partir do GitHub ou de uma pasta, use o comando “or plugin add” em um \
         terminal.",
    ),
    (Key::MarketplaceDiscover, "Descobrir"),
    (Key::MarketplaceMine, "Meus plugins"),
    (Key::MarketplaceTrending, "Em alta"),
    (Key::MarketplaceFresh, "Novos"),
    (Key::MarketplaceUpdated, "Atualizados recentemente"),
    (Key::MarketplaceFeatured, "Destaques"),
    (Key::MarketplaceAllPlugins, "Todos os plugins"),
    (Key::MarketplaceResults, "Resultados"),
    (Key::MarketplaceDetails, "Detalhes"),
    (Key::MarketplaceDetailsName, "Detalhes de {name}"),
    (Key::MarketplaceBack, "Voltar"),
    (Key::MarketplaceDownloads, "{count} downloads"),
    (Key::MarketplaceDownloadOne, "1 download"),
    (Key::MarketplaceVersion, "Versão {version}"),
    (Key::MarketplacePermissions, "Permissões"),
    (Key::MarketplacePictures, "Imagens"),
    (Key::MarketplaceBefore, "Anteriores em {row}"),
    (Key::MarketplaceAfter, "Próximos em {row}"),
    (
        Key::MarketplaceStart,
        "Encontre plugins para suas cenas e transmissões",
    ),
    (
        Key::MarketplaceNoneMine,
        "Nenhum plugin instalado neste computador ainda.",
    ),
    (
        Key::MarketplaceUnchecked,
        "O registro não verificou este plugin.",
    ),
];
