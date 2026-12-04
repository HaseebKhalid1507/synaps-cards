//! Every reply under its line's limit at the worst the store accepts (Shady,
//! #21 Round 1, P2-3): a folder's path is up to 4,096 bytes, which JSON can
//! write in six times that, and a row holds three. `pages.index` and
//! `pages.gone` are paged by bytes as well as by rows, each reply holding
//! what fits, and every row is given, whole, on some page.

use cards_spec::page::call::Offer;
use cards_spec::page::model::Actor;
use cards_spec::page::record::{CWD_MAX, Kept, Saved};
use cards_spec::page::{BLOCK_TITLE_MAX, Call, Conv, PAGE_ID_MAX, PAGES_MAX, SUB_MAX, TITLE_MAX, parse_call};

use super::*;

/// A real folder whose path is as long as this system takes (4,095 bytes:
/// `PATH_MAX` with its NUL), of components of 240 `\x01`s, each six bytes
/// as JSON writes it.
fn worst_folder(tmp: &Path) -> String {
    let mut p = tmp.join("w").to_str().unwrap().to_string();
    let want = 4095.min(CWD_MAX);
    while want - p.len() > 1 {
        let k = (want - p.len() - 1).min(240);
        p.push('/');
        p.push_str(&"\u{1}".repeat(k));
    }
    std::fs::create_dir_all(&p).unwrap();
    assert_eq!(std::fs::canonicalize(&p).unwrap().to_str().unwrap(), p);
    p
}

/// The longest conversation id (§1.10's reading: 64 bytes).
fn long_conv() -> Conv {
    Conv::parse(&"c".repeat(64)).unwrap()
}

/// A chat block put by the longest conversation, from `cwd_given`: the
/// page's chat binding then names both.
fn bind_chat(l: &L, id: &str, cwd_given: &str) {
    let actor = Actor { conv: long_conv(), cwd_given: cwd_given.to_string(), at_ms: WALL0, random: [3; 8] };
    l.pages
        .as_ref()
        .unwrap()
        .with_store(|s| {
            let id = PageId::parse(id).unwrap();
            let p = s.read_page(&id).unwrap().unwrap();
            let input = json!({ "page": id, "base": p.ver().to_string(), "ops": [{ "op": "put", "id": "chat", "kind": "chat", "body": { "session": "self" } }] });
            let call = parse_call(&input, &Offer::ALL).unwrap_or_else(|e| panic!("{e}"));
            let Call::Change(ch) = &call else { panic!() };
            let p = p.apply(ch, call.digest(), &actor).unwrap().page;
            assert_eq!(p.chat.as_ref().unwrap().cwd_given, cwd_given);
            s.write_page(&p).unwrap();
            s.check().unwrap();
        })
        .unwrap();
}

impl Client {
    /// A request, and its reply line as it came: its bytes and its value.
    fn raw(&mut self, method: &str, params: Value) -> (usize, Value) {
        self.id += 1;
        let req = json!({ "id": self.id, "method": method, "params": params });
        self.send(&format!("{req}\n"));
        let mut s = String::new();
        self.r.read_line(&mut s).unwrap();
        let v: Value = serde_json::from_str(&s).unwrap();
        assert!(v.get("result").is_some(), "{method}: {}", &s[..s.len().min(300)]);
        (s.len(), v["result"].clone())
    }

    /// Every page of a paged method, from the start: each reply's bytes,
    /// and the rows in order.
    fn pages_of(&mut self, method: &str, key: &str, params: Value) -> (Vec<usize>, Vec<Value>) {
        let (mut sizes, mut rows) = (Vec::new(), Vec::new());
        let mut p = params;
        loop {
            let (n, r) = self.raw(method, p.clone());
            sizes.push(n);
            let got = r[key].as_array().unwrap();
            assert!(!got.is_empty(), "{method}: a page with no rows");
            rows.extend(got.iter().cloned());
            match r.get("next") {
                Some(next) => p["after"] = next.clone(),
                None => break,
            }
        }
        (sizes, rows)
    }
}

/// The index of 64 pages, each in the longest folder of `\x01`s this system
/// takes, its chat binding from that folder and by the longest
/// conversation, its title and subtitle at their caps in four-byte
/// characters: over 1 MiB whole, so it comes in pages, each under the
/// limit, and every row comes once, its paths whole. A page record at its
/// cap with its kept values at theirs; then the same 64 pages deleted,
/// listed 64 a page: paged by bytes too.
#[test]
fn the_index_and_deleted_rows_at_their_worst_are_paged_under_the_limit() {
    let mut l = served();
    let worst = worst_folder(&l.tmp.0);
    let escaped = serde_json::to_string(&worst).unwrap().len();
    assert!(escaped > 6 * 3900, "{escaped}");
    l.cwd = worst.clone();
    let title = "\u{1F600}".repeat(TITLE_MAX);
    let sub = "\u{1F600}".repeat(SUB_MAX);
    for i in 0..PAGES_MAX {
        let id = format!("p{i:0>width$}", width = PAGE_ID_MAX - 1);
        let r = l.call(json!({ "page": id, "title": title, "sub": sub, "ops": [{ "op": "put", "id": "m", "kind": "markdown", "body": { "text": "hi" } }] }));
        assert!(r.is_ok(), "{i}: {r:?}");
        bind_chat(&l, &id, &worst);
    }
    let mut c = l.conn();
    let (sizes, rows) = c.pages_of("pages.index", "pages", json!({}));
    let whole: usize = rows.iter().map(|r| serde_json::to_vec(r).unwrap().len()).sum();
    println!("the index at its worst: {whole} bytes of rows, in {} replies of {sizes:?} bytes", sizes.len());
    assert!(whole > LIMITS.reply, "not a worst case: {whole}");
    assert!(sizes.iter().all(|n| *n <= LIMITS.reply), "{sizes:?}");
    assert_eq!(rows.len(), PAGES_MAX);
    let ids: Vec<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
    let mut sorted = ids.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(ids, sorted, "rows out of order, or twice");
    for r in &rows {
        assert_eq!((r["cwd"].as_str(), r["cwd_given"].as_str()), (Some(worst.as_str()), Some(worst.as_str())));
        assert_eq!(r["chat"]["cwd_given"].as_str(), Some(worst.as_str()));
        assert_eq!(r["chat"]["conv"].as_str(), Some(long_conv().as_str()));
    }
    // A page record at its cap, its kept values at theirs: `get`.
    let id = ids[0].to_string();
    let mut v = base(&l.call(json!({ "page": id, "read": true })).unwrap());
    for b in 0..16 {
        let block = json!({ "op": "put", "id": format!("m{b}"), "kind": "markdown", "title": "\u{1F600}".repeat(BLOCK_TITLE_MAX), "body": { "text": "\\".repeat(4_000) } });
        match l.call(json!({ "page": id, "base": v, "ops": [block] })) {
            Ok(r) => v = base(&r),
            Err(e) if e.contains("bytes, over") => break,
            Err(e) => panic!("{b}: {e}"),
        }
    }
    let inc = l.inc(&id);
    l.pages
        .as_ref()
        .unwrap()
        .with_store(|s| {
            let pid = PageId::parse(&id).unwrap();
            let mut values = std::collections::BTreeMap::new();
            values.insert("v".to_string(), json!("\u{1}".repeat(660)));
            let kept = Kept { schema: cards_spec::digest::Digest::parse("0123456789abcdef").unwrap(), n: 1, values, at_ms: WALL0 };
            let saved = Saved { inc: Inc::parse(&inc).unwrap(), sgen: 1, forms: [("f".to_string(), kept)].into() };
            let n = serde_json::to_vec(&saved.forms).unwrap().len();
            assert!(n > 3900 && n <= cards_spec::page::SAVED_MAX_BYTES, "{n}");
            s.save(&pid, &saved).unwrap();
        })
        .unwrap();
    let (get, g) = c.raw("pages.get", json!({ "inc": inc }));
    assert!(g["saved"]["forms"]["f"].is_object(), "{}", g["saved"]);
    assert!(get > 120_000 && get <= LIMITS.reply, "a page: {get} bytes");
    // The 64 deleted, then listed 64 a page.
    for r in &rows {
        c.ok("pages.trash", json!({ "inc": r["inc"] }));
    }
    let (gsizes, gone) = c.pages_of("pages.gone", "gone", json!({ "limit": 64 }));
    let gwhole: usize = gone.iter().map(|r| serde_json::to_vec(r).unwrap().len()).sum();
    println!("deleted rows at their worst: {gwhole} bytes of rows, in {} replies of {gsizes:?} bytes; get {get}", gsizes.len());
    assert!(gwhole > LIMITS.reply, "not a worst case: {gwhole}");
    assert!(gsizes.iter().all(|n| *n <= LIMITS.reply), "{gsizes:?}");
    assert_eq!(gone.len(), PAGES_MAX);
    assert!(gone.iter().all(|r| r["cwd"].as_str() == Some(worst.as_str())));
}

/// One row at every cap, each of its strings at its longest and each
/// character at its most bytes as JSON writes it (`\u0001`, six): so long a
/// row still fits a reply beside the longest head and envelope, so every
/// reply holds at least one row and a reader always moves on.
#[test]
fn one_row_at_every_cap_fits_a_reply() {
    let path = "\u{1}".repeat(CWD_MAX);
    let wide = |n: usize| "\u{1}".repeat(n);
    let conv = "c".repeat(64);
    let index_row = json!({
        "id": "p".repeat(PAGE_ID_MAX), "inc": "pg-000000000000000000000000", "state": "unsupported",
        "cwd": path, "cwd_given": path, "rev": 999_999_999, "title": wide(TITLE_MAX), "sub": wide(SUB_MAX),
        "updated_ms": u64::MAX, "writer": { "conv": conv, "at_ms": u64::MAX }, "blocks": usize::MAX,
        "sources": usize::MAX, "sgen": u64::MAX,
        "chat": { "bind": "cb-0000000000000000", "conv": conv, "cwd_given": path },
    });
    let gone_row = json!({
        "id": "p".repeat(PAGE_ID_MAX), "inc": "pg-000000000000000000000000", "by": "agent", "hold": false,
        "at_ms": u64::MAX, "until_ms": u64::MAX, "title": wide(TITLE_MAX), "cwd": path,
    });
    // The longest heads: a real index's, its counts and `next` at their
    // longest; and the longest envelope, its id 128 characters of six
    // bytes each, with its newline.
    let l = served();
    let mut index_head = l.conn().ok("pages.index", Value::Null);
    index_head["seq"] = json!(u64::MAX);
    index_head["gone_n"] = json!(usize::MAX);
    index_head["next"] = json!("p".repeat(PAGE_ID_MAX));
    let gone_head = json!({ "gone": [], "next": format!("{}.pg-000000000000000000000000", u64::MAX) });
    let envelope = serde_json::to_vec(&json!({ "id": "\u{1}".repeat(128), "result": null })).unwrap().len() - "null".len() + 1;
    for (what, row, head) in [("index", &index_row, &index_head), ("gone", &gone_row, &gone_head)] {
        let n = serde_json::to_vec(row).unwrap().len();
        let head = serde_json::to_vec(head).unwrap().len();
        println!("{what}: one row at every cap is {n} bytes, beside a head of {head} and an envelope of {envelope}");
        assert!(n + head + envelope <= LIMITS.reply, "{what}: {n}");
    }
}

/// The index's pages by a small reply limit: `next` is the last row's id,
/// `after` gives the rows after it in id order, and the last page has no
/// `next`. A page made between two reads, before the cursor, is in the
/// wait from the first read's `seq`, so a reader of every page and then of
/// the wait misses nothing. An `after` that isn't a page's id is
/// `bad_params`; one no page has now still pages on.
#[test]
fn the_index_pages_on_by_id() {
    let limits = Limits { reply: 6 * 1024, ..LIMITS };
    let mut l = served_with(limits, None);
    let deep = l.tmp.0.join(format!("Projects/{}/{}", "d".repeat(200), "d".repeat(200)));
    std::fs::create_dir_all(&deep).unwrap();
    l.cwd = deep.to_string_lossy().into_owned();
    for i in 0..12 {
        l.make(&format!("p{i:02}"));
    }
    let mut c = l.conn();
    let first = c.ok("pages.index", json!({}));
    let n = first["pages"].as_array().unwrap().len();
    assert!(n > 1 && n < 12, "{first}");
    assert_eq!(first["next"], first["pages"][n - 1]["id"]);
    let (sizes, rows) = c.pages_of("pages.index", "pages", json!({}));
    assert!(sizes.len() > 2 && sizes.iter().all(|s| *s <= limits.reply), "{sizes:?}");
    let ids: Vec<String> = rows.iter().map(|r| r["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids, (0..12).map(|i| format!("p{i:02}")).collect::<Vec<_>>());
    // Between two reads: one made before the cursor, one changed after it.
    let since = json!({ "boot": first["boot"], "seq": first["seq"] });
    l.make("a0");
    let second = c.ok("pages.index", json!({ "after": first["next"] }));
    assert!(second["pages"].as_array().unwrap().iter().all(|r| r["id"].as_str().unwrap() > first["next"].as_str().unwrap()));
    let w = c.ok("pages.wait", json!({ "since": since, "timeout_ms": 0 }));
    assert_eq!(w["pages"][0]["id"], "a0", "{w}");
    // A cursor no page has now: the rows after it.
    let after = c.ok("pages.index", json!({ "after": "p05x" }));
    assert_eq!(after["pages"][0]["id"], "p06");
    for bad in [json!(""), json!("P0"), json!(5), json!("x".repeat(PAGE_ID_MAX + 1))] {
        assert_eq!(code(&c.err("pages.index", json!({ "after": bad }))), "bad_params", "{bad}");
    }
    assert_eq!(code(&c.err("pages.index", json!({ "limit": 3 }))), "bad_params");
}

/// Deleted rows by a small reply limit: fewer than `limit` when they don't
/// fit, with `next`; every row once, newest first.
#[test]
fn deleted_rows_page_by_bytes_too() {
    let limits = Limits { reply: 4 * 1024, ..LIMITS };
    let mut l = served_with(limits, None);
    let deep = l.tmp.0.join(format!("Projects/{}/{}", "d".repeat(200), "d".repeat(200)));
    std::fs::create_dir_all(&deep).unwrap();
    l.cwd = deep.to_string_lossy().into_owned();
    for i in 0..10 {
        let id = format!("p{i}");
        let v = l.make(&id);
        l.call(json!({ "page": id, "base": v, "delete": true })).unwrap();
    }
    let mut c = l.conn();
    let one = c.ok("pages.gone", json!({ "limit": 64 }));
    let n = one["gone"].as_array().unwrap().len();
    assert!(n > 1 && n < 10 && one.get("next").is_some(), "{one}");
    let (sizes, rows) = c.pages_of("pages.gone", "gone", json!({ "limit": 64 }));
    assert!(sizes.iter().all(|s| *s <= limits.reply), "{sizes:?}");
    let ids: Vec<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["p9", "p8", "p7", "p6", "p5", "p4", "p3", "p2", "p1", "p0"]);
}

/// A reply's rows fill its room exactly: with the reply limit at the head,
/// the longest envelope and `n` rows (and a comma between each two), the
/// index gives `n`; one byte less, `n - 1`.
#[test]
fn a_reply_holds_rows_up_to_exactly_its_room() {
    let mut l = served();
    for id in ["p0", "p1", "p2", "p3"] {
        l.make(id);
    }
    let whole = l.conn().ok("pages.index", Value::Null);
    let rows = whole["pages"].as_array().unwrap().clone();
    let mut head = whole.clone();
    head["pages"] = json!([]);
    head["next"] = json!("x".repeat(PAGE_ID_MAX));
    let len = |v: &Value| serde_json::to_vec(v).unwrap().len();
    let envelope = r#"{"id":,"result":}"#.len() + 1 + 2 + 128 * 6;
    let exact = |n: usize| envelope + len(&head) + rows[..n].iter().map(len).sum::<usize>() + (n - 1);
    for (limit, n) in [(exact(3), 3), (exact(3) - 1, 2), (exact(2), 2), (exact(2) - 1, 1)] {
        l.lane.take().unwrap().stop();
        l.lane = Some(l.bind(cfg(Limits { reply: limit, ..LIMITS })).unwrap());
        let r = l.conn().ok("pages.index", Value::Null);
        assert_eq!(r["pages"].as_array().unwrap().len(), n, "{limit}: {r}");
        assert_eq!(r["next"], rows[n - 1]["id"], "{limit}");
        assert_eq!(r["pages"][0], rows[0]);
    }
}
