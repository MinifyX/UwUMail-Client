use uwumail_core::store::Store;
#[test]
fn check() {
    let db = "/home/axu/.local/share/app.uwumail.desktop/uwumail.db";
    let store = Store::open(std::path::Path::new(db)).unwrap();
    // DLA4946 id from DB
    let id = "4bf32fde-3e3a-4951-99cf-644d0ec83a4e".to_string();
    let msgs = store.messages_by_ids(&[id]).unwrap();
    assert_eq!(msgs.len(), 1);
    let json = serde_json::to_string(&msgs[0]).unwrap();
    println!("PGPFLAG: pgp_signed={} json_has_pgpSigned={}", msgs[0].pgp_signed, json.contains("\"pgpSigned\":true"));
    println!("JSON slice: {}", &json[json.len().min(0)..json.len().min(400)]);
}
