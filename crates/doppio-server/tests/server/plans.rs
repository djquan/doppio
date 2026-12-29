use doppio_server::api::types::Location;
use doppio_server::store::{
    DocumentFilter, HighlightFilter, Keyset, explain, list_documents_query, list_highlights_query,
    sync_queries,
};
use doppio_server::test_support::seed_corpus;
use doppio_server::test_support::{FeedDocument, TestServer, add_feed_document, follow_feed};
use rusqlite::params_from_iter;
use uuid::Uuid;

fn assert_plan(plan: &[String], index: &str, what: &str) {
    let text = plan.join("\n");
    assert!(text.contains(index), "{what} should use {index}:\n{text}");
    assert!(!text.contains("TEMP B-TREE"), "{what} sorts:\n{text}");
    assert!(
        !text.contains("SCAN documents") && !text.contains("SCAN highlights"),
        "{what} scans:\n{text}"
    );
}

#[tokio::test]
async fn the_list_and_sync_queries_use_their_index_and_do_not_sort() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/f", "F").await;
    add_feed_document(
        &server.store(),
        FeedDocument {
            user: alice.id,
            feed: &feed,
            guid: "g",
            title: "t",
            text: "x",
            sort_at: 5,
        },
    )
    .await;
    let user = alice.id;
    let before = Keyset {
        at: 10,
        id: Uuid::now_v7().to_string(),
    };

    let plans = server
        .store()
        .read(move |conn| {
            let mut plans = Vec::new();
            let all = DocumentFilter::default();
            let paged = DocumentFilter {
                before: Some(before.clone()),
                ..DocumentFilter::default()
            };
            let in_location = DocumentFilter {
                location: Some(Location::Inbox),
                before: Some(before.clone()),
                ..DocumentFilter::default()
            };
            for (name, filter) in [
                ("document list", all),
                ("document page", paged),
                ("document list by location", in_location),
            ] {
                let (sql, binds) = list_documents_query(user, &filter, 50);
                plans.push((name, explain(conn, &sql, params_from_iter(binds))?));
            }
            let (sql, binds) = list_highlights_query(user, &HighlightFilter::default(), 50);
            plans.push((
                "highlight list",
                explain(conn, &sql, params_from_iter(binds))?,
            ));
            let paged = HighlightFilter {
                before: Some(before),
                ..HighlightFilter::default()
            };
            let (sql, binds) = list_highlights_query(user, &paged, 50);
            plans.push((
                "highlight page",
                explain(conn, &sql, params_from_iter(binds))?,
            ));
            let [documents, highlights, subscriptions] = sync_queries();
            for (name, sql) in [
                ("document sync", documents),
                ("highlight sync", highlights),
                ("subscription sync", subscriptions),
            ] {
                plans.push((
                    name,
                    explain(
                        conn,
                        &sql,
                        rusqlite::params![user.to_string(), 0_i64, 5_i64],
                    )?,
                ));
            }
            Ok(plans)
        })
        .await
        .unwrap();

    for (name, plan) in &plans {
        let index = match *name {
            "document list" | "document page" => "documents_all",
            "document list by location" => "documents_list",
            "highlight list" | "highlight page" => "highlights_list",
            "document sync" => "documents_sync",
            "highlight sync" => "highlights_sync",
            "subscription sync" => "subscriptions_sync",
            other => unreachable!("{other}"),
        };
        assert_plan(plan, index, name);
    }
}

#[tokio::test]
async fn search_ranks_matches_first_and_looks_rows_up_by_key_without_a_temporary_index() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    seed_corpus(&server.store(), alice.id, 2000, 500).await;
    let user = alice.id.to_string();
    let [documents, highlights] = doppio_server::store::search_queries();
    for (sql, is_document) in [(documents, true), (highlights, false)] {
        let user = user.clone();
        let plan = server
            .store()
            .read(move |conn| {
                let args = rusqlite::params!["\"bababa\"", user, 20, f64::INFINITY];
                doppio_server::store::explain(
                    conn,
                    &sql,
                    if is_document { args } else { &args[..3] },
                )
            })
            .await
            .expect("plan")
            .join("\n");
        assert!(!plan.contains("AUTOMATIC"), "{plan}");
        assert!(!plan.contains("documents_by_url"), "{plan}");
        assert!(!plan.contains("highlights_list"), "{plan}");
        if is_document {
            assert!(
                plan.contains("USING COVERING INDEX documents_by_content"),
                "ranking candidates should not read full articles:\n{plan}"
            );
        }
    }
}
