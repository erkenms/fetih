//! Two copies of the repo share a store.

use std::fs;

use publish::inputs::{pull, push};
use publish::store::Store;

#[test]
fn inputs_go_up_and_come_back_and_nothing_is_lost_unasked() {
    let dir = std::env::temp_dir().join(format!("fetih-inputs-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let store = Store::open(&format!("{}/store", dir.display())).unwrap();
    let (one, two) = (dir.join("one"), dir.join("two"));
    let held = |name: &str| {
        store
            .get(name)
            .unwrap()
            .map(|b| String::from_utf8(b).unwrap())
    };
    let names = ["game".to_string(), "originals".to_string()];
    let odd = "originals/a b+c%20#ğ/é.txt";
    fs::create_dir_all(one.join("assets/originals/a b+c%20#ğ")).unwrap();
    fs::create_dir_all(one.join("assets/game")).unwrap();
    fs::write(one.join("assets").join(odd), "odd").unwrap();
    fs::write(one.join("assets/game/a"), "first").unwrap();
    fs::write(one.join("assets/game/b"), "").unwrap();
    fs::write(one.join("assets/game/.DS_Store"), "Finder's").unwrap();
    push(&store, &one, &names, false).unwrap();
    assert_eq!(held(odd).as_deref(), Some("odd"));
    assert_eq!(held("game/.DS_Store"), None);

    pull(&store, &two, &[], false).unwrap();
    assert_eq!(fs::read(two.join("assets").join(odd)).unwrap(), b"odd");
    assert_eq!(fs::read(two.join("assets/game/b")).unwrap(), b"");

    // A file changed on both sides stays as it is until told.
    let ours = two.join("assets/game/a");
    fs::write(one.join("assets/game/a"), "second").unwrap();
    push(&store, &one, &names, false).unwrap();
    fs::write(&ours, "ours").unwrap();
    pull(&store, &two, &names, false).unwrap();
    assert_eq!(fs::read(&ours).unwrap(), b"ours");
    pull(&store, &two, &names, true).unwrap();
    assert_eq!(fs::read(&ours).unwrap(), b"second");

    fs::remove_file(one.join("assets/game/b")).unwrap();
    push(&store, &one, &names, false).unwrap();
    assert!(held("game/b").is_some());
    push(&store, &one, &names, true).unwrap();
    assert!(held("game/b").is_none());
    assert!(push(&store, &one, &["fonts".into()], false).is_err());
    store.put(r"game/a\..\out", b"", "").unwrap();
    assert!(pull(&store, &two, &names, false).is_err());
    fs::remove_dir_all(dir).unwrap();
}
