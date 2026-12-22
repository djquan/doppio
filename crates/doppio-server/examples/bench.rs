//! Seeds one person's library and times the endpoints against the budgets in
//! docs/architecture.md. Run it with `scripts/bench.sh`.

use std::time::Instant;

use doppio_server::now_ms;
use doppio_server::test_support::{Account, TestServer, corpus_word, seed_corpus};
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

const REQUESTS: usize = 400;

struct Sample {
    server_ms: Vec<f64>,
    round_trip_ms: Vec<f64>,
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    let index = ((sorted.len() as f64 * p).ceil() as usize).clamp(1, sorted.len()) - 1;
    sorted[index]
}

async fn timed(
    account: &Account,
    method: Method,
    path: &str,
    body: Option<Value>,
    sample: &mut Sample,
) -> Value {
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
        .unwrap_or(f64::NAN);
    let bytes = response.bytes().await.expect("a body");
    sample
        .round_trip_ms
        .push(started.elapsed().as_secs_f64() * 1000.0);
    sample.server_ms.push(server_ms);
    assert!(status.is_success(), "{path} answered {status}");
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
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
        .unwrap_or(50_000);
    let highlights: usize = std::env::var("DOPPIO_BENCH_HIGHLIGHTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20_000);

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

    // Sync: pages from random places in history.
    let head = {
        let mut ignore = fresh();
        timed(&alice, Method::GET, "/sync?limit=1", None, &mut ignore).await;
        let page = timed(
            &alice,
            Method::GET,
            "/sync?cursor=0&limit=500",
            None,
            &mut ignore,
        )
        .await;
        page["cursor"].as_i64().unwrap_or(0)
    };
    let mut sample = fresh();
    let top = documents.max(1000);
    for _ in 0..REQUESTS {
        let cursor = random(top.saturating_sub(200).max(1));
        timed(
            &alice,
            Method::GET,
            &format!("/sync?cursor={cursor}&limit=200"),
            None,
            &mut sample,
        )
        .await;
    }
    all_ok &= report("sync page (200 rows)", 10.0, &mut sample);
    let _ = head;

    // Document list: the first page, filtered pages, and pages from deep in the list.
    let mut cursors = vec![String::new()];
    let mut ignore = fresh();
    let mut path = "/documents?limit=50".to_owned();
    loop {
        let page = timed(&alice, Method::GET, &path, None, &mut ignore).await;
        match page["next"].as_str() {
            Some(next) => {
                cursors.push(next.to_owned());
                path = format!("/documents?limit=50&before={next}");
            }
            None => break,
        }
    }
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
        timed(&alice, Method::GET, &path, None, &mut sample).await;
    }
    all_ok &= report("document list (50 rows)", 10.0, &mut sample);

    let mut cursors = vec![String::new()];
    let mut path = "/highlights?limit=50".to_owned();
    loop {
        let page = timed(&alice, Method::GET, &path, None, &mut ignore).await;
        match page["next"].as_str() {
            Some(next) => {
                cursors.push(next.to_owned());
                path = format!("/highlights?limit=50&before={next}");
            }
            None => break,
        }
    }
    let mut sample = fresh();
    for _ in 0..REQUESTS {
        let cursor = &cursors[random(cursors.len())];
        let path = if cursor.is_empty() {
            "/highlights?limit=50".to_owned()
        } else {
            format!("/highlights?limit=50&before={cursor}")
        };
        timed(&alice, Method::GET, &path, None, &mut sample).await;
    }
    all_ok &= report("highlight list (50 rows)", 10.0, &mut sample);

    let mut sample = fresh();
    let base = now_ms() - 1_000_000;
    for i in 0..REQUESTS {
        let id: Uuid = corpus.documents[random(corpus.documents.len())];
        let body = json!({"seen": i % 2 == 0, "progress": (i % 10) as f64 / 10.0, "tags": [format!("t{}", i % 7)], "at": base + i as i64 * 10});
        timed(
            &alice,
            Method::PATCH,
            &format!("/documents/{id}"),
            Some(body),
            &mut sample,
        )
        .await;
    }
    all_ok &= report("patch a document", 10.0, &mut sample);

    let mut sample = fresh();
    for _ in 0..REQUESTS {
        let id: Uuid = corpus.documents[random(corpus.documents.len())];
        timed(
            &alice,
            Method::GET,
            &format!("/documents/{id}/content"),
            None,
            &mut sample,
        )
        .await;
    }
    all_ok &= report("document content", 10.0, &mut sample);

    let mut classes: Vec<(&str, Vec<String>)> = vec![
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
    for (name, words) in &mut classes {
        let mut sample = fresh();
        for i in 0..REQUESTS / 4 {
            let word = &words[i % words.len()];
            let path = doppio_server::test_support::with_query("/search", &[("q", word)]);
            timed(&alice, Method::GET, &path, None, &mut sample).await;
        }
        overall.server_ms.extend(sample.server_ms.iter());
        overall.round_trip_ms.extend(sample.round_trip_ms.iter());
        report(&format!("  search, {name}"), 50.0, &mut sample);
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
