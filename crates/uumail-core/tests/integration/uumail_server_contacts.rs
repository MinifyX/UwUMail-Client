//! End-to-end test of JMAP Contacts against a real UUMail server.
//!
//! Start a server like for `uumail_server.rs` (UUMail-Server docs/development.md, "Without
//! Docker", `UUMAIL_LISTEN__PROXY=127.0.0.1:18080`), create an account with CardDAV on, then:
//!
//!   UUMAIL_TEST_SERVER=http://127.0.0.1:18080 UUMAIL_TEST_LOGIN=mini@a.test \
//!   UUMAIL_TEST_PASSWORD=… cargo test -p uumail-core --test integration uumail_server_contacts:: -- --test-threads=1
//!
//! Skipped when `UUMAIL_TEST_SERVER` isn't set, or when the server doesn't offer JMAP Contacts.
//! The test works in an address book of its own and deletes it again.

use serde_json::{Map, json};
use uumail_core::contacts::jmap_contacts;
use uumail_core::jmap::Client;

async fn client() -> Option<Client> {
    let url = std::env::var("UUMAIL_TEST_SERVER").ok()?;
    let login = std::env::var("UUMAIL_TEST_LOGIN").expect("UUMAIL_TEST_LOGIN");
    let password = std::env::var("UUMAIL_TEST_PASSWORD").expect("UUMAIL_TEST_PASSWORD");
    let session = format!("{}/.well-known/jmap", url.trim_end_matches('/'));
    let http = reqwest::Client::builder().build().unwrap();
    Some(Client::connect(&http, &session, &login, &password).await.expect("sign in"))
}

#[tokio::test]
async fn contacts_travel_through_the_server() {
    let Some(client) = client().await else {
        eprintln!("UUMAIL_TEST_SERVER not set, skipping");
        return;
    };
    if client.session.contacts_account_id.is_none() {
        eprintln!("The server has no JMAP Contacts, skipping");
        return;
    }
    let book = jmap_contacts::create_book(&client, "UUMail test").await.unwrap();
    assert!(jmap_contacts::books(&client).await.unwrap().iter().any(|b| b.id == book && b.name == "UUMail test"));

    let card = json!({
        "@type": "Card",
        "name": { "full": "Lea Muster", "components": [
            { "kind": "given", "value": "Lea" }, { "kind": "surname", "value": "Muster" }
        ] },
        "emails": { "e1": { "address": "lea@example.net" } },
    })
    .as_object()
    .cloned()
    .unwrap();
    let id = jmap_contacts::create_card(&client, &book, card).await.unwrap();
    let stored = jmap_contacts::card(&client, &id).await.unwrap();
    assert_eq!(stored.book_remote, book);
    assert_eq!(stored.card["emails"]["e1"]["address"], "lea@example.net");
    assert!(stored.card.get("vCard").is_none(), "the raw vCard stays on the server");

    let mut patch = Map::new();
    patch.insert("emails/e1/address".into(), json!("lea@example.org"));
    jmap_contacts::update_card(&client, &id, patch).await.unwrap();
    let changed = jmap_contacts::card(&client, &id).await.unwrap();
    assert_eq!(changed.card["emails"]["e1"]["address"], "lea@example.org");
    assert!(jmap_contacts::cards(&client).await.unwrap().iter().any(|c| c.remote == id));

    jmap_contacts::destroy_card(&client, &id).await.unwrap();
    assert!(jmap_contacts::card(&client, &id).await.is_err());
    jmap_contacts::delete_book(&client, &book).await.unwrap();
}
