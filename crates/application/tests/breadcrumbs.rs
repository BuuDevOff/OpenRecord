//! The last breadcrumb of a process, in a test program of its own: the
//! atomic and the listener are the process's.

use std::sync::{Arc, Mutex};

use openrecord_application::services::breadcrumbs::{last, leave, listen, Breadcrumb, Step};
use openrecord_domain::source::SourceKindTag;

#[test]
fn the_last_one_left_is_kept_and_told_to_the_first_listener() {
    assert_eq!(last(), Breadcrumb::of(Step::Starting));
    leave(Breadcrumb::adding_source(SourceKindTag::Browser));
    assert_eq!(last().to_string(), "adding-source browser");

    let told = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&told);
    assert!(listen(move |doing| heard
        .lock()
        .unwrap()
        .push(doing.to_string())));
    assert!(!listen(|_| panic!("the second listener is never told")));
    leave(Breadcrumb::of(Step::Exiting));
    assert_eq!(*told.lock().unwrap(), ["exiting"]);
    assert_eq!(last(), Breadcrumb::of(Step::Exiting));
}
