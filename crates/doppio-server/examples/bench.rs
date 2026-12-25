//! Seeds one person's library and times the endpoints against the budgets in
//! docs/architecture.md. Run it with `scripts/bench.sh`.

use std::time::Instant;

use doppio_server::api::types::{
    Document, DocumentContent, DocumentPage, HighlightPage, SearchHit, SearchResults, SyncPage,
};
use doppio_server::now_ms;
use doppio_server::test_support::{Account, TestServer, corpus_word, seed_corpus};
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use uuid::Uuid;

const REQUESTS: usize = 400;
const DOCUMENTS: usize = 50_000;

struct Sample {
    server_ms: Vec<f64>,
    round_trip_ms: Vec<f64>,
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    let index = ((sorted.len() as f64 * p).ceil() as usize).clamp(1, sorted.len()) - 1;
    sorted[index]
}

async fn timed<T: DeserializeOwned>(
    account: &Account,
    method: Method,
    path: &str,
    body: Option<Value>,
    sample: &mut Sample,
) -> T {
    let mut request = account.request(method, path);
    if let Some(body) = body {
        request = request.json(&body);
    }
    let started = Instant::now();
    let response = request.send().await.expect("the server answers");
    let status = response.status();
    let server_ms = response
        .headers()
        .get("server-timing")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split("dur=").nth(1))
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|ms| ms.is_finite() && *ms >= 0.0)
        .expect("a valid server-timing duration");
    let bytes = response.bytes().await.expect("a body");
    sample
        .round_trip_ms
        .push(started.elapsed().as_secs_f64() * 1000.0);
    sample.server_ms.push(server_ms);
    assert!(status.is_success(), "{path} answered {status}");
    serde_json::from_slice(&bytes).expect("the expected response type")
}

fn report(name: &str, budget_ms: f64, sample: &mut Sample) -> bool {
    sample.server_ms.sort_by(f64::total_cmp);
    sample.round_trip_ms.sort_by(f64::total_cmp);
    let p95 = percentile(&sample.server_ms, 0.95);
    let verdict = if p95 <= budget_ms { "ok" } else { "OVER" };
    println!(
        "{name:<26} server p50 {:>7.2} ms  p95 {:>7.2} ms | round trip p50 {:>7.2} ms  p95 {:>7.2} ms | budget {budget_ms:>4} ms  {verdict}",
        percentile(&sample.server_ms, 0.5),
        p95,
        percentile(&sample.round_trip_ms, 0.5),
        percentile(&sample.round_trip_ms, 0.95),
    );
    p95 <= budget_ms
}

fn fresh() -> Sample {
    Sample {
        server_ms: Vec::new(),
        round_trip_ms: Vec::new(),
    }
}

#[tokio::main]
async fn main() {
    let documents: usize = std::env::var("DOPPIO_BENCH_DOCUMENTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DOCUMENTS);
    let highlights: usize = std::env::var("DOPPIO_BENCH_HIGHLIGHTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20_000);

    assert!(documents > 0, "seed at least one document");
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    println!("seeding {documents} documents and {highlights} highlights ...");
    let started = Instant::now();
    let corpus = seed_corpus(&server.store(), alice.id, documents, highlights).await;
    println!("seeded in {:.1} s\n", started.elapsed().as_secs_f64());

    let mut all_ok = true;
    let mut pick = 0x2545_F491_4F6C_DD1D_u64;
    let mut random = move |n: usize| {
        pick ^= pick << 13;
        pick ^= pick >> 7;
        pick ^= pick << 17;
        (pick % n as u64) as usize
    };

    // The fresh corpus has one revision per subscription, document and highlight.
    let mut ignore = fresh();
    let head: SyncPage = timed(&alice, Method::GET, "/sync?limit=1", None, &mut ignore).await;
    let total = usize::try_from(head.rev).expect("a valid revision");
    let rows = total.min(200);
    let mut sample = fresh();
    for _ in 0..REQUESTS {
        let cursor = random(total - rows + 1);
        let page: SyncPage = timed(
            &alice,
            Method::GET,
            &format!("/sync?cursor={cursor}&limit=200"),
            None,
            &mut sample,
        )
        .await;
        assert_eq!(page.changes.len(), rows);
        assert_eq!(page.cursor, (cursor + rows) as i64);
        assert_eq!(page.has_more, cursor + rows < total);
    }
    all_ok &= report(&format!("sync page ({rows} rows)"), 10.0, &mut sample);

    // Document list: the first page, filtered pages, and pages from deep in the list.
    let mut cursors = vec![String::new()];
    let mut path = "/documents?limit=50".to_owned();
    let mut listed = 0;
    loop {
        let page: DocumentPage = timed(&alice, Method::GET, &path, None, &mut ignore).await;
        listed += page.documents.len();
        assert!(listed <= documents);
        match page.next {
            Some(next) => {
                path = format!("/documents?limit=50&before={next}");
                cursors.push(next);
            }
            None => break,
        }
    }
    assert_eq!(listed, documents);
    let mut sample = fresh();
    for i in 0..REQUESTS {
        let cursor = &cursors[random(cursors.len())];
        let filter = ["", "&location=feed", "&location=inbox", "&seen=false"][i % 4];
        let before = if cursor.is_empty() {
            String::new()
        } else {
            format!("&before={cursor}")
        };
        let path = if filter == "&seen=false" || filter.is_empty() {
            format!("/documents?limit=50{filter}{before}")
        } else {
            format!("/documents?limit=50{filter}")
        };
        timed::<DocumentPage>(&alice, Method::GET, &path, None, &mut sample).await;
    }
    all_ok &= report("document list (up to 50)", 10.0, &mut sample);

    let mut cursors = vec![String::new()];
    let mut path = "/highlights?limit=50".to_owned();
    let mut listed = 0;
    loop {
        let page: HighlightPage = timed(&alice, Method::GET, &path, None, &mut ignore).await;
        listed += page.highlights.len();
        assert!(listed <= highlights);
        match page.next {
            Some(next) => {
                path = format!("/highlights?limit=50&before={next}");
                cursors.push(next);
            }
            None => break,
        }
    }
    assert_eq!(listed, highlights);
    let mut sample = fresh();
    for _ in 0..REQUESTS {
        let cursor = &cursors[random(cursors.len())];
        let path = if cursor.is_empty() {
            "/highlights?limit=50".to_owned()
        } else {
            format!("/highlights?limit=50&before={cursor}")
        };
        timed::<HighlightPage>(&alice, Method::GET, &path, None, &mut sample).await;
    }
    all_ok &= report("highlight list (up to 50)", 10.0, &mut sample);

    let mut sample = fresh();
    let base = now_ms() - 1_000_000;
    for i in 0..REQUESTS {
        let id: Uuid = corpus.documents[random(corpus.documents.len())];
        let tag = format!("t{i}");
        let body = json!({"seen": i % 2 == 0, "progress": (i % 10) as f64 / 10.0, "tags": [tag], "at": base + i as i64 * 10});
        let patched: Document = timed(
            &alice,
            Method::PATCH,
            &format!("/documents/{id}"),
            Some(body),
            &mut sample,
        )
        .await;
        assert_eq!(patched.tags, [tag]);
    }
    all_ok &= report("patch a document", 10.0, &mut sample);

    let mut sample = fresh();
    for _ in 0..REQUESTS {
        let id: Uuid = corpus.documents[random(corpus.documents.len())];
        let content: DocumentContent = timed(
            &alice,
            Method::GET,
            &format!("/documents/{id}/content"),
            None,
            &mut sample,
        )
        .await;
        assert_eq!(content.document_id, id);
        assert!(!content.html.is_empty());
    }
    all_ok &= report("document content", 10.0, &mut sample);

    let classes: [(&str, Vec<String>); 5] = [
        ("common word", (0..3).map(corpus_word).collect()),
        ("common prefix", vec!["ba".into(), "do".into(), "ki".into()]),
        ("middling word", (200..240).map(corpus_word).collect()),
        ("rare word", (2500..2540).map(corpus_word).collect()),
        (
            "two words",
            (0..40)
                .map(|n| format!("{} {}", corpus_word(n + 20), corpus_word(n + 60)))
                .collect(),
        ),
    ];
    let mut overall = fresh();
    for (name, words) in classes {
        let mut sample = fresh();
        for i in 0..REQUESTS / 4 {
            let word = &words[i % words.len()];
            let path = doppio_server::test_support::with_query("/search", &[("q", word)]);
            let result: SearchResults = timed(&alice, Method::GET, &path, None, &mut sample).await;
            // Every query fills a page in the default corpus. A smaller sample may have no hits.
            if documents >= DOCUMENTS {
                assert_eq!(result.hits.len(), 20, "a full page for {word}");
            }
            for hit in result.hits {
                let snippet = match hit {
                    SearchHit::Document { snippet, .. } | SearchHit::Highlight { snippet, .. } => {
                        snippet
                    }
                };
                assert!(
                    snippet.iter().any(|part| part.matched),
                    "a match for {word}"
                );
            }
        }
        overall.server_ms.extend(sample.server_ms.iter());
        overall.round_trip_ms.extend(sample.round_trip_ms.iter());
        all_ok &= report(&format!("  search, {name}"), 50.0, &mut sample);
    }
    all_ok &= report("search (all kinds)", 50.0, &mut overall);

    println!(
        "\n{}",
        if all_ok {
            "all within budget"
        } else {
            "OVER BUDGET"
        }
    );
    if !all_ok {
        std::process::exit(1);
    }
}
