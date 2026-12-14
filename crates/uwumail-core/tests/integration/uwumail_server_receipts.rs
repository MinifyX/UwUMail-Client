//! End-to-end test of receipts against a real UwUMail server (`urn:uwumail:jmap:receipts`,
//! UwUMail-Server docs/jmap-receipts.md). Needs a server whose account already holds a shop
//! invoice with a PDF from an authenticated sender (payee „Beispiel Hosting“), e.g. the dev stack
//! of UwUMail-Server with DNS for DKIM. Same variables as `uwumail_server`:
//!
//!   UWUMAIL_TEST_SERVER=http://127.0.0.1:18080 UWUMAIL_TEST_LOGIN=mini@a.test \
//!   UWUMAIL_TEST_PASSWORD=… cargo test -p uwumail-core --test integration uwumail_server_receipts::
//!
//! Skipped when `UWUMAIL_TEST_SERVER` isn't set. Marks the receipt business, deletes it into the
//! trash and takes it back out.

use std::io::Read;

use uwumail_core::jmap::Client;
use uwumail_core::jmap_receipts::{self, ReceiptExport, ReceiptFilter, ReceiptPatch};

#[tokio::test]
async fn receipts_through_the_server() {
    let Ok(url) = std::env::var("UWUMAIL_TEST_SERVER") else {
        eprintln!("UWUMAIL_TEST_SERVER not set, skipping");
        return;
    };
    let login = std::env::var("UWUMAIL_TEST_LOGIN").expect("UWUMAIL_TEST_LOGIN");
    let password = std::env::var("UWUMAIL_TEST_PASSWORD").expect("UWUMAIL_TEST_PASSWORD");
    let url = format!("{}/.well-known/jmap", url.trim_end_matches('/'));
    let http = reqwest::Client::builder().build().unwrap();
    let client = Client::connect(&http, &url, &login, &password).await.expect("sign in");
    let session = client.session.receipts.clone().expect("the server offers urn:uwumail:jmap:receipts");
    assert_eq!(session.grace_days, 30);

    let (list, _) = jmap_receipts::list(&client, &ReceiptFilter::default()).await.expect("list");
    let invoice = list.iter().find(|r| r.payee == "Beispiel Hosting").expect("the shop invoice is a receipt");
    assert_eq!((invoice.kind.as_str(), invoice.amount, invoice.currency.as_str()), ("invoice", 124900, "EUR"));
    assert_eq!(invoice.invoice_ref.as_deref(), Some("RE-2026-0412"));
    let pdf = invoice.documents.first().expect("its PDF");
    let (_, bytes) = jmap_receipts::document(&client, &pdf.blob_id, &pdf.name).await.expect("the PDF");
    assert!(bytes.starts_with(b"%PDF"));

    let id = invoice.id.clone();
    jmap_receipts::update(&client, &id, &ReceiptPatch { business: Some(true), ..Default::default() })
        .await
        .expect("mark business");
    let business = ReceiptFilter { business: Some(true), ..Default::default() };
    let (list, _) = jmap_receipts::list(&client, &business).await.expect("business ones");
    assert!(list.iter().any(|r| r.id == id));

    let export = |format: &str| ReceiptExport {
        after: "2026-01-01".into(),
        before: "2027-01-01".into(),
        business: true,
        format: format.into(),
    };
    let (name, csv) = jmap_receipts::export(&client, &export("csv")).await.expect("CSV");
    assert!(name.ends_with(".csv"));
    let csv = String::from_utf8(csv).unwrap();
    assert!(csv.contains("Beispiel Hosting") && csv.contains("RE-2026-0412"), "{csv}");
    let (name, zip) = jmap_receipts::export(&client, &export("zip")).await.expect("ZIP");
    assert!(name.ends_with(".zip"));
    assert!(zip.starts_with(b"PK"));
    let mut names = Vec::new();
    let mut rest = &zip[..];
    // Local file headers only (stored entries): enough to name what is inside.
    while rest.len() > 30 && rest.starts_with(b"PK\x03\x04") {
        let len = |at: usize| u16::from_le_bytes([rest[at], rest[at + 1]]) as usize;
        let size = u32::from_le_bytes([rest[18], rest[19], rest[20], rest[21]]) as usize;
        let (name_len, extra) = (len(26), len(28));
        let mut name = String::new();
        (&rest[30..30 + name_len]).read_to_string(&mut name).unwrap();
        names.push(name);
        rest = &rest[30 + name_len + extra + size..];
    }
    assert!(names.iter().any(|n| n.ends_with(".csv")) && names.iter().any(|n| n.ends_with(".pdf")), "{names:?}");

    // Deleting a business receipt: first into the trash, a second time is refused until it is due.
    let until = jmap_receipts::destroy(&client, &id).await.expect("into the trash");
    assert!(until.is_some(), "a business receipt waits in the trash");
    let again = jmap_receipts::destroy(&client, &id).await;
    assert!(again.is_err(), "deleting from the trash before its day is refused");
    let trashed = ReceiptFilter { trashed: Some(true), ..Default::default() };
    let (list, _) = jmap_receipts::list(&client, &trashed).await.expect("trash");
    assert!(list.iter().any(|r| r.id == id && r.purge_after.is_some()));

    jmap_receipts::update(&client, &id, &ReceiptPatch { restore: true, ..Default::default() }).await.expect("restore");
    let (list, _) = jmap_receipts::list(&client, &ReceiptFilter::default()).await.expect("list");
    assert!(list.iter().any(|r| r.id == id && r.trashed_at.is_none()));
}
