//! One owner per station file (SPEC section 22).

use juggler_store::{Shared, StoreError, open};

#[test]
fn a_second_open_is_refused_and_told_where_to_join() {
    let path = std::env::temp_dir().join(format!("juggler-lock-{}.juggler", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let (_, mut w) = open(&path, |_| {}).unwrap();
    match open(&path, |_| {}) {
        Err(StoreError::InUse(None)) => {}
        other => panic!("{:?}", other.map(|_| ())),
    }
    let shared = Shared {
        addr: "127.0.0.1:8641".into(),
        token: Some("t0k".into()),
    };
    w.advertise(Some(&shared)).unwrap();
    match open(&path, |_| {}) {
        Err(StoreError::InUse(Some(s))) => assert_eq!(s, shared),
        other => panic!("{:?}", other.map(|_| ())),
    }
    // Closed, the file opens again, and the old address is gone.
    w.close().unwrap();
    let (_, w) = open(&path, |_| {}).unwrap();
    drop(w);
    let (_, w) = open(&path, |_| {}).unwrap();
    w.close().unwrap();
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(juggler_store::lock_path(&path));
}
