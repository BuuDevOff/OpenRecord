//! The registry's news of the plugins installed (ADR-0346), over a host
//! and a registry in a folder.

use openrecord_application::ports::plugin_registry::PluginRegistryPort;
use openrecord_application::services::plugin_news::news;

use super::*;
use crate::host::HostRegistry;

#[test]
fn a_list_read_again_tells_the_update_and_the_withdrawal_it_turned_off() {
    let rig = Rig::new("host-news");
    rig.install(0);
    let data = rig.data();
    let host = Arc::new(PackageHost::open(config(data, trust())).unwrap());
    let catalog = PluginCatalog::new(host.clone(), HOST_API_VERSION);
    let told = |registry: &dyn PluginRegistryPort| {
        news(registry, &catalog.installed().unwrap()).map(|said| {
            let of = |news: &openrecord_application::services::plugin_news::PluginNews| {
                (news.id.clone(), news.withdrawn, news.update)
            };
            said.plugins.iter().map(of).collect::<Vec<_>>()
        })
    };
    let first = HostRegistry::new(host.clone(), mirror(&rig, 1, &publisher(), false));
    assert_eq!(told(&first), None, "nothing is read before it is asked");
    assert_eq!(first.refresh(), Ok(Vec::new()));
    assert_eq!(told(&first), Some(vec![(id(), false, Some(v(1)))]));

    let second = HostRegistry::new(host, mirror(&rig, 2, &publisher(), true));
    assert!(!second.is_withdrawn(&id(), v(0)), "the list accepted still");
    assert_eq!(second.refresh(), Ok(vec![id()]));
    assert_eq!(told(&second), Some(vec![(id(), true, Some(v(1)))]));
    assert_eq!(catalog.enable(&id()), Err(PluginHostError::Revoked));

    // Updated, there is nothing left to tell.
    let package = second.download(&id(), v(1)).unwrap();
    let plan = catalog.plan_install(&package, Some(&id())).unwrap();
    catalog.install_planned(&plan).unwrap();
    assert_eq!(told(&second), Some(Vec::new()));
}
