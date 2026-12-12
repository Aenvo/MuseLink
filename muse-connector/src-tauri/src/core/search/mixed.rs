//! A cursor owns two sorted streams, including the unconsumed heads of their
//! current pages. Never compare a candidate with an exhausted page until its
//! successor has been fetched. Child cursors stay server-side.
use super::*;
const MAX_PAGES: usize = 16;

#[derive(Clone, PartialEq, Eq)]
struct RootStamp {
    alias: String,
    path: PathBuf,
    object: Option<crate::core::handle::DirectoryId>,
    modified: Option<std::time::SystemTime>,
}

impl RootStamp {
    fn read(alias: &str, path: &Path) -> Self {
        Self {
            alias: alias.to_owned(),
            path: path.to_owned(),
            object: crate::core::handle::directory_id(path).ok(),
            modified: fs::symlink_metadata(path).and_then(|m| m.modified()).ok(),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Binding {
    query: Vec<u8>,
    identity: Option<String>,
    version: u64,
    roots: Vec<RootStamp>,
    generations: [u64; 2],
}
impl Binding {
    pub(crate) fn new(
        req: &SearchRequest,
        identity: (Option<&str>, u64),
        roots: &BTreeMap<String, PathBuf>,
        indexes: [&SearchIndex; 2],
    ) -> Self {
        let mut query = req.clone();
        query.cursor = None;
        query.refresh = false;
        Self {
            query: serde_json::to_vec(&query).unwrap(),
            identity: identity.0.map(str::to_owned),
            version: identity.1,
            roots: roots.iter().map(|(k, p)| RootStamp::read(k, p)).collect(),
            generations: indexes.map(|i| i.generation.load(AtomicOrdering::Acquire)),
        }
    }
}

struct Stream {
    buffered: VecDeque<SearchHit>,
    page: SearchResponse,
}
impl From<SearchResponse> for Stream {
    fn from(mut page: SearchResponse) -> Self {
        let mut hits = std::mem::take(&mut page.hits);
        hits.sort_by(rank);
        Self {
            buffered: hits.into(),
            page,
        }
    }
}
fn rank(a: &SearchHit, b: &SearchHit) -> Ordering {
    b.modified_ms
        .cmp(&a.modified_ms)
        .then_with(|| a.root.cmp(&b.root))
        .then_with(|| a.path.cmp(&b.path))
}
struct Pending {
    key: Binding,
    expires: Instant,
    streams: [Stream; 2],
    last: Option<SearchHit>,
}
#[derive(Default)]
pub(crate) struct Pages(Mutex<VecDeque<(String, Pending)>>);

impl Pages {
    pub(crate) fn page(
        &self,
        req: &SearchRequest,
        key: impl Fn() -> Binding,
        mut fetch: impl FnMut(usize, &SearchRequest) -> Result<SearchResponse, SearchError>,
        valid: impl Fn(&SearchHit) -> bool,
    ) -> Result<SearchResponse, SearchError> {
        let limit = req.limit.unwrap_or(DEFAULT_RESULTS);
        if !(1..=MAX_RESULTS).contains(&limit) {
            return Err(SearchError::Invalid);
        }
        let mut pending = if let Some(token) = &req.cursor {
            if req.refresh {
                return Err(SearchError::CursorExpired);
            }
            let binding = key();
            let mut pages = self.0.lock().unwrap();
            pages.retain(|(_, p)| p.expires > Instant::now());
            let pos = pages
                .iter()
                .position(|(t, _)| t == token)
                .ok_or(SearchError::CursorExpired)?;
            let page = pages.remove(pos).unwrap().1;
            if page.key != binding {
                return Err(SearchError::CursorExpired);
            }
            page
        } else {
            let streams = [fetch(0, req)?.into(), fetch(1, req)?.into()];
            Pending {
                streams,
                key: key(),
                expires: Instant::now() + CURSOR_TTL,
                last: None,
            }
        };
        let [a, b] = &pending.streams;
        let scanning = a.page.scanning || b.page.scanning;
        let mut scopes = a.page.scopes.clone();
        scopes.extend(b.page.scopes.clone());
        scopes.sort_by(|a, b| a.root.cmp(&b.root));
        let retry = a
            .page
            .retry_after_ms
            .into_iter()
            .chain(b.page.retry_after_ms)
            .min();
        let mut out = SearchResponse {
            hits: vec![],
            scanning,
            backend: a.page.backend,
            scopes,
            complete: false,
            next_cursor: Some(format!("mx-{}", super::super::token::generate())),
            retry_after_ms: retry.or(scanning.then_some(3000)),
        };
        let mut bytes = serde_json::to_vec(&out).unwrap().len();
        if bytes > MAX_RESPONSE_BYTES {
            return Err(SearchError::Invalid);
        }
        while out.hits.len() < limit {
            for (i, stream) in pending.streams.iter_mut().enumerate() {
                if !scanning
                    && stream.buffered.is_empty()
                    && let Some(token) = stream.page.next_cursor.take()
                {
                    let child = SearchRequest {
                        cursor: Some(token),
                        refresh: false,
                        ..req.clone()
                    };
                    let page = fetch(i, &child)?;
                    if page.scanning
                        || page.backend != stream.page.backend
                        || page.scopes.iter().map(|s| (&s.root, s.state)).ne(stream
                            .page
                            .scopes
                            .iter()
                            .map(|s| (&s.root, s.state)))
                        || (page.hits.is_empty() && page.next_cursor.is_some())
                    {
                        return Err(SearchError::CursorExpired);
                    }
                    *stream = page.into();
                }
            }
            let Some((side, hit)) = pending
                .streams
                .iter()
                .enumerate()
                .filter_map(|(i, s)| Some((i, s.buffered.front()?)))
                .min_by(|a, b| rank(a.1, b.1))
            else {
                break;
            };
            if pending
                .last
                .as_ref()
                .is_some_and(|prev| rank(prev, hit) != Ordering::Less)
                // An offline root with no hits may be reported as partial. A
                // buffered hit, however, needs a verifiable directory identity.
                || pending.key.roots.iter().any(|root| root.alias == hit.root && root.object.is_none())
                || !valid(hit)
            {
                return Err(SearchError::CursorExpired);
            }
            let size = serde_json::to_vec(hit).unwrap().len() + 1;
            if bytes + size > MAX_RESPONSE_BYTES {
                if out.hits.is_empty() {
                    return Err(SearchError::Invalid);
                }
                break;
            }
            bytes += size;
            pending.last = Some(hit.clone());
            out.hits
                .push(pending.streams[side].buffered.pop_front().unwrap());
        }
        if !scanning && (pending.key != key() || Instant::now() >= pending.expires) {
            return Err(SearchError::CursorExpired);
        }
        let more = pending
            .streams
            .iter()
            .any(|s| !s.buffered.is_empty() || s.page.next_cursor.is_some());
        if !scanning && more {
            let mut pages = self.0.lock().unwrap();
            pages.retain(|(_, p)| p.expires > Instant::now());
            if pages.len() >= MAX_PAGES {
                pages.pop_front();
            }
            pages.push_back((out.next_cursor.clone().unwrap(), pending));
        } else {
            out.next_cursor = None;
            out.complete = !scanning && pending.streams.iter().all(|s| s.page.complete);
        }
        Ok(out)
    }
}

pub(crate) fn revalidate(
    hit: &SearchHit,
    roots: &BTreeMap<String, PathBuf>,
    allows: &impl Fn(&str, &str) -> bool,
) -> bool {
    let Some(root) = roots.get(&hit.root) else {
        return false;
    };
    if !allows(&hit.root, &hit.path) {
        return false;
    }
    let path = root.join(&hit.path);
    fs::symlink_metadata(path).is_ok_and(|m| {
        !is_reparse(&m)
            && modified_ms(&m) == hit.modified_ms
            && match hit.kind {
                FileKind::File => m.is_file() && m.len() == hit.size,
                FileKind::Directory => m.is_dir(),
            }
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn child(i: usize, req: &SearchRequest, count: usize, pad: usize) -> SearchResponse {
        let start = req
            .cursor
            .as_ref()
            .map_or(0, |s| s.parse::<usize>().unwrap());
        let end = (start + 2).min(count);
        let root = ["local", "network"][i];
        SearchResponse {
            hits: (start..end)
                .map(|n| SearchHit {
                    root: root.into(),
                    path: format!("{n:04}{}", "x".repeat(pad)),
                    kind: FileKind::File,
                    size: 0,
                    modified_ms: Some(1000 - n as u64 / 2),
                })
                .collect(),
            scopes: vec![SearchScope {
                root: root.into(),
                state: "ready",
            }],
            complete: end == count,
            scanning: false,
            next_cursor: (end < count).then(|| end.to_string()),
            backend: if i == 0 { "everything" } else { "built_in" },
            retry_after_ms: None,
        }
    }
    fn key(q: &SearchRequest) -> Binding {
        Binding {
            query: q.name.as_bytes().to_vec(),
            identity: Some("a".into()),
            version: 1,
            roots: vec![],
            generations: [1, 2],
        }
    }
    #[test]
    fn merge_consumes_both_streams_in_order_under_both_budgets() {
        for (counts, limit, pad) in [
            ([1, 1], 2, 0),
            ([2, 1], 2, 0),
            ([5, 2], 3, 0),
            ([40, 40], 100, 900),
        ] {
            let pages = Pages::default();
            let mut req = SearchRequest {
                limit: Some(limit),
                ..Default::default()
            };
            let mut expected = vec![];
            for (i, n) in counts.iter().enumerate() {
                for start in (0..*n).step_by(2) {
                    expected.extend(
                        child(
                            i,
                            &SearchRequest {
                                cursor: Some(start.to_string()),
                                ..Default::default()
                            },
                            *n,
                            pad,
                        )
                        .hits,
                    );
                }
            }
            expected.sort_by(rank);
            let mut all = vec![];
            loop {
                let fetch = |i: usize, q: &SearchRequest| Ok(child(i, q, counts[i], pad));
                let page = pages.page(&req, || key(&req), fetch, |_| true).unwrap();
                assert!(!page.hits.is_empty() && page.hits.len() <= limit);
                assert!(serde_json::to_vec(&page).unwrap().len() <= MAX_RESPONSE_BYTES);
                if req.cursor.is_some() {
                    assert_eq!(
                        pages.page(&req, || key(&req), fetch, |_| true).unwrap_err(),
                        SearchError::CursorExpired
                    );
                }
                all.extend(page.hits);
                assert_eq!(page.complete, all.len() == expected.len());
                req.cursor = page.next_cursor;
                if req.cursor.is_none() {
                    break;
                }
            }
            assert_eq!(all, expected);
        }
    }
    #[test]
    fn changed_identity_scope_query_generation_expiry_and_path_refuse_continuation() {
        let pages = Pages::default();
        let mut req = SearchRequest {
            limit: Some(1),
            ..Default::default()
        };
        let fetch = |i, q: &SearchRequest| Ok(child(i, q, 3, 0));
        for change in 0..5 {
            req.cursor = None;
            req.cursor = pages
                .page(&req, || key(&req), fetch, |_| true)
                .unwrap()
                .next_cursor;
            let mut k = key(&req);
            match change {
                0 => k.identity = None,
                1 => k.version += 1,
                2 => k.generations[1] += 1,
                3 => k.query.push(1),
                _ => k.roots.push(RootStamp::read("new", Path::new(""))),
            }
            assert_eq!(
                pages.page(&req, || k.clone(), fetch, |_| true).unwrap_err(),
                SearchError::CursorExpired
            );
        }
        req.cursor = None;
        req.cursor = pages
            .page(&req, || key(&req), fetch, |_| true)
            .unwrap()
            .next_cursor;
        assert_eq!(
            pages
                .page(&req, || key(&req), fetch, |_| false)
                .unwrap_err(),
            SearchError::CursorExpired
        );
        req.cursor = None;
        req.cursor = pages
            .page(&req, || key(&req), fetch, |_| true)
            .unwrap()
            .next_cursor;
        pages.0.lock().unwrap()[0].1.expires = Instant::now();
        assert_eq!(
            pages.page(&req, || key(&req), fetch, |_| true).unwrap_err(),
            SearchError::CursorExpired
        );
    }
    #[test]
    fn continuation_capacity_rejects_oldest_and_unverifiable_hits() {
        let pages = Pages::default();
        let mut req = SearchRequest {
            limit: Some(1),
            ..Default::default()
        };
        let fetch = |i, q: &SearchRequest| Ok(child(i, q, 3, 0));
        let mut unknown = key(&req);
        unknown.roots.push(RootStamp::read("local", Path::new("")));
        assert_eq!(
            pages
                .page(&req, || unknown.clone(), fetch, |_| true)
                .unwrap_err(),
            SearchError::CursorExpired
        );
        let cursors = (0..=MAX_PAGES)
            .map(|_| {
                pages
                    .page(&req, || key(&req), fetch, |_| true)
                    .unwrap()
                    .next_cursor
            })
            .collect::<Vec<_>>();
        assert_eq!(pages.0.lock().unwrap().len(), MAX_PAGES);
        req.cursor = cursors[0].clone();
        assert_eq!(
            pages.page(&req, || key(&req), fetch, |_| true).unwrap_err(),
            SearchError::CursorExpired
        );
        req.cursor = cursors[1].clone();
        assert_eq!(
            pages
                .page(&req, || key(&req), fetch, |_| true)
                .unwrap()
                .hits
                .len(),
            1
        );
    }

    #[test]
    fn offline_share_keeps_local_hits_and_reports_partial() {
        let req = SearchRequest::default();
        let mut offline = key(&req);
        offline
            .roots
            .push(RootStamp::read("network", Path::new("")));
        let page = Pages::default()
            .page(
                &req,
                || offline.clone(),
                |i, q| {
                    let mut page = child(i, q, if i == 0 { 3 } else { 0 }, 0);
                    if i == 1 {
                        page.scopes[0].state = "partial";
                        page.complete = false;
                    }
                    Ok(page)
                },
                |_| true,
            )
            .unwrap();
        assert_eq!(page.hits.len(), 3);
        assert!(!page.complete && !page.scanning && page.next_cursor.is_none());
        assert_eq!(page.scopes[1].state, "partial");
    }
    #[test]
    fn disconnect_then_reconnect_requires_a_new_search() {
        let pages = Pages::default();
        let mut req = SearchRequest {
            limit: Some(1),
            ..Default::default()
        };
        let fetch = |i, q: &SearchRequest| Ok(child(i, q, 3, 0));
        req.cursor = pages
            .page(&req, || key(&req), fetch, |_| true)
            .unwrap()
            .next_cursor;
        let disconnected = || {
            let mut k = key(&req);
            k.roots.push(RootStamp::read("network", Path::new("")));
            k
        };
        assert_eq!(
            pages.page(&req, disconnected, fetch, |_| true).unwrap_err(),
            SearchError::CursorExpired
        );
        // Once the mismatch has been observed the old continuation must stay retired.
        assert_eq!(
            pages.page(&req, || key(&req), fetch, |_| true).unwrap_err(),
            SearchError::CursorExpired
        );
        req.cursor = None;
        assert!(
            pages
                .page(&req, || key(&req), fetch, |_| true)
                .unwrap()
                .next_cursor
                .is_some()
        );
    }

    #[cfg(unix)]
    #[test]
    fn mixed_cursor_rejects_replaced_root_with_same_timestamp() {
        let base = std::env::temp_dir().join(crate::core::token::generate());
        let root = base.join("network");
        fs::create_dir_all(&root).unwrap();
        let original = fs::metadata(&root).unwrap().modified().unwrap();
        let index = SearchIndex::new(base.join("test.json"));
        let roots = BTreeMap::from([("network".to_string(), root.clone())]);
        let pages = Pages::default();
        let mut req = SearchRequest {
            limit: Some(1),
            ..Default::default()
        };
        let run = |q: &SearchRequest| {
            pages.page(
                q,
                || Binding::new(q, (Some("a"), 1), &roots, [&index, &index]),
                |i, r| Ok(child(i, r, 3, 0)),
                |_| true,
            )
        };
        req.cursor = run(&req).unwrap().next_cursor;
        fs::rename(&root, base.join("old")).unwrap();
        fs::create_dir(&root).unwrap();
        fs::File::open(&root)
            .unwrap()
            .set_modified(original)
            .unwrap();
        assert_eq!(fs::metadata(&root).unwrap().modified().unwrap(), original);
        let next = run(&req);
        fs::remove_dir_all(base).unwrap();
        assert!(matches!(next, Err(SearchError::CursorExpired)));
    }

    #[test]
    fn live_indexes_and_rebuild_invalidate_buffered_hits() {
        let base = std::env::temp_dir().join(crate::core::token::generate());
        let indexes = [
            SearchIndex::new(base.join("a.json")),
            SearchIndex::new(base.join("b.json")),
        ];
        let mut roots = BTreeMap::new();
        for name in ["a", "b"] {
            let root = base.join(name);
            fs::create_dir_all(&root).unwrap();
            for i in 0..4 {
                fs::write(root.join(format!("hit-{i}")), "test").unwrap();
            }
            roots.insert(name.to_owned(), root);
        }
        let pages = Pages::default();
        let fetch = |i: usize, q: &SearchRequest| {
            indexes[i].search(
                &roots
                    .iter()
                    .skip(i)
                    .take(1)
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
                &[],
                q,
                &AtomicBool::new(false),
                |_, _| true,
            )
        };
        let run = |q: &SearchRequest| {
            pages.page(
                q,
                || Binding::new(q, (Some("test"), 0), &roots, [&indexes[0], &indexes[1]]),
                fetch,
                |h| revalidate(h, &roots, &|_, _| true),
            )
        };
        let mut q = SearchRequest {
            name: "hit".into(),
            limit: Some(2),
            ..Default::default()
        };
        let first = run(&q).unwrap();
        q.cursor = first.next_cursor;
        assert!(q.cursor.is_some());
        assert_eq!(run(&q).unwrap().hits.len(), 2);
        q.cursor = None;
        q.cursor = run(&q).unwrap().next_cursor;
        indexes[1].reset();
        assert_eq!(run(&q).unwrap_err(), SearchError::CursorExpired);
        fs::remove_dir_all(base).unwrap();
    }
}
