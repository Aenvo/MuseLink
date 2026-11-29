//! macOS Spotlight search backend using `/usr/bin/mdfind`.
//!
//! Mirrors `core::everything::Everything`: returns `None` whenever Spotlight
//! cannot authoritatively cover the requested scope (unavailable, unindexed
//! directory, timeout, cancellation, or candidate overflow), so the caller
//! falls back cleanly to the built-in directory-walk index.
#![cfg(target_os = "macos")]

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const MDFIND_PATH: &str = "/usr/bin/mdfind";
const QUERY_TIMEOUT: Duration = Duration::from_secs(8);
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const INDEXED_TTL: Duration = Duration::from_secs(60);
const UNINDEXED_TTL: Duration = Duration::from_secs(15);
const MAX_EXTENSION_CLAUSES: usize = 8;
/// Match `everything.rs`'s candidate budget so large result sets fall back to
/// the built-in index, which supports full ranking and pagination.
const CANDIDATE_LIMIT: usize = 2048;
const MAX_STDOUT_BYTES: usize = 4 * 1024 * 1024;
const MAX_PROBE_BYTES: usize = 64 * 1024;
const MAX_PROBE_SAMPLES: usize = 5;

pub(super) struct Spotlight {
    coverage: Mutex<HashMap<PathBuf, (bool, Instant)>>,
}

pub(super) struct Candidates {
    pub paths: Vec<PathBuf>,
    pub scanning: bool,
    pub covered: bool,
}

impl Spotlight {
    pub(super) fn discover(_app_home: &Path) -> Option<Self> {
        Self::discover_with(
            std::env::var_os("MUSE_CONNECTOR_DISABLE_SPOTLIGHT").is_some(),
            Path::new(MDFIND_PATH),
        )
    }

    fn discover_with(disabled: bool, mdfind_path: &Path) -> Option<Self> {
        if disabled || !mdfind_path.is_file() {
            return None;
        }
        Some(Self {
            coverage: Mutex::new(HashMap::new()),
        })
    }

    pub(super) fn clear_cache(&self) {
        if let Ok(mut cache) = self.coverage.lock() {
            cache.clear();
        }
    }

    pub(super) fn query(
        &self,
        roots: &[PathBuf],
        _authorized_roots: &[PathBuf],
        name: &str,
        extensions: &[String],
        cancel: &AtomicBool,
    ) -> Option<Candidates> {
        if roots.is_empty() || roots.len() > 32 || cancel.load(Ordering::Acquire) {
            return None;
        }
        let expr = build_query(name, extensions)?;
        let canonical_roots: Vec<PathBuf> = roots
            .iter()
            .map(|root| super::access::canonicalize_direct(root).unwrap_or_else(|| root.clone()))
            .collect();

        // Fast reject if any requested root is already known to be unindexed.
        let now = Instant::now();
        {
            let cache = self.coverage.lock().ok()?;
            for root in &canonical_roots {
                if let Some(&(false, checked_at)) = cache.get(root)
                    && now.saturating_duration_since(checked_at) < UNINDEXED_TTL
                {
                    return None;
                }
            }
        }

        let (paths, covered) = run_mdfind_paths(&canonical_roots, &expr, cancel)?;
        if !covered {
            return None;
        }

        // Any root that produced at least one candidate path is proven indexed.
        let mut root_has_hit = vec![false; canonical_roots.len()];
        for path in &paths {
            for (idx, root) in canonical_roots.iter().enumerate() {
                if !root_has_hit[idx] && path.starts_with(root) {
                    root_has_hit[idx] = true;
                }
            }
        }
        let verified_at = Instant::now();
        if let Ok(mut cache) = self.coverage.lock() {
            for (idx, root) in canonical_roots.iter().enumerate() {
                if root_has_hit[idx] {
                    cache.insert(root.clone(), (true, verified_at));
                }
            }
        }

        // For roots with zero hits (including prewarm probes or unindexed dirs),
        // verify that Spotlight actually indexes that directory before claiming coverage.
        for (idx, root) in canonical_roots.iter().enumerate() {
            if !root_has_hit[idx] && !self.root_is_indexed(root, cancel) {
                return None;
            }
        }

        Some(Candidates {
            paths,
            scanning: false,
            covered: true,
        })
    }

    fn root_is_indexed(&self, root: &Path, cancel: &AtomicBool) -> bool {
        if cancel.load(Ordering::Acquire) {
            return false;
        }
        let now = Instant::now();
        if let Ok(cache) = self.coverage.lock()
            && let Some(&(indexed, checked_at)) = cache.get(root)
        {
            let ttl = if indexed { INDEXED_TTL } else { UNINDEXED_TTL };
            if now.saturating_duration_since(checked_at) < ttl {
                return indexed;
            }
        }
        let indexed = probe_root_indexed(root, cancel);
        if !cancel.load(Ordering::Acquire)
            && let Ok(mut cache) = self.coverage.lock()
        {
            if cache.len() >= 64 {
                cache.clear();
            }
            cache.insert(root.to_path_buf(), (indexed, Instant::now()));
        }
        indexed
    }

    /// No-op on macOS: there is no managed Spotlight daemon to stop.
    pub(super) fn stop_managed(&self) {}
}

/// Build an `mdfind` predicate from the search `name` and/or `extensions`.
/// Returns `None` when neither constrains the filename (so the built-in index
/// handles broad scans with full sorting and pagination).
fn build_query(name: &str, extensions: &[String]) -> Option<String> {
    let trimmed = name.trim();
    if !trimmed.is_empty() {
        return Some(format!(
            "kMDItemFSName == \"*{}*\"cd",
            escape_query(trimmed)
        ));
    }
    let cleaned: Vec<String> = extensions
        .iter()
        .map(|ext| ext.trim().trim_start_matches('.'))
        .filter(|ext| !ext.is_empty() && !ext.contains(['/', '\\', '\0']))
        .map(escape_query)
        .collect();
    if cleaned.is_empty() || cleaned.len() > MAX_EXTENSION_CLAUSES {
        return None;
    }
    let clauses: Vec<String> = cleaned
        .into_iter()
        .map(|ext| format!("kMDItemFSName == \"*.{ext}\"cd"))
        .collect();
    if clauses.len() == 1 {
        Some(clauses.into_iter().next().unwrap())
    } else {
        Some(format!("({})", clauses.join(" || ")))
    }
}

/// Escape characters that carry special meaning inside a Spotlight string literal.
fn escape_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(ch, '\\' | '"' | '*' | '?') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn run_mdfind_paths(
    canonical_roots: &[PathBuf],
    expr: &str,
    cancel: &AtomicBool,
) -> Option<(Vec<PathBuf>, bool)> {
    let mut command = Command::new(MDFIND_PATH);
    for root in canonical_roots {
        command.arg("-onlyin").arg(root);
    }
    command.arg(expr).arg("-0");
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;

    let roots_for_reader = canonical_roots.to_vec();
    let overflowed = std::sync::Arc::new(AtomicBool::new(false));
    let overflowed_reader = overflowed.clone();
    // Drain stdout concurrently on a worker thread so large result sets never
    // block the child on a full pipe buffer.
    let reader = std::thread::spawn(move || -> Vec<PathBuf> {
        let mut paths = Vec::new();
        let mut pending = Vec::new();
        let mut buf = [0u8; 8192];
        let mut total_bytes = 0usize;
        loop {
            match stdout.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    total_bytes += n;
                    if total_bytes > MAX_STDOUT_BYTES {
                        overflowed_reader.store(true, Ordering::Release);
                        break;
                    }
                    pending.extend_from_slice(&buf[..n]);
                    let mut start = 0;
                    for (i, &byte) in pending.iter().enumerate() {
                        if byte == 0 {
                            if i > start {
                                push_scoped_path(&pending[start..i], &roots_for_reader, &mut paths);
                                if paths.len() >= CANDIDATE_LIMIT {
                                    overflowed_reader.store(true, Ordering::Release);
                                    return paths;
                                }
                            }
                            start = i + 1;
                        }
                    }
                    if start > 0 {
                        pending.drain(..start);
                    }
                }
                Err(_) => break,
            }
        }
        if !pending.is_empty() && !overflowed_reader.load(Ordering::Acquire) {
            push_scoped_path(&pending, &roots_for_reader, &mut paths);
            if paths.len() >= CANDIDATE_LIMIT {
                overflowed_reader.store(true, Ordering::Release);
            }
        }
        paths
    });

    let exit_ok = wait_child(&mut child, QUERY_TIMEOUT, cancel, Some(&overflowed));
    let paths = reader.join().ok()?;
    if cancel.load(Ordering::Acquire) {
        return None;
    }
    if overflowed.load(Ordering::Acquire) {
        return Some((paths, false));
    }
    if !exit_ok {
        return None;
    }
    let covered = paths.len() < CANDIDATE_LIMIT;
    Some((paths, covered))
}

fn push_scoped_path(bytes: &[u8], canonical_roots: &[PathBuf], paths: &mut Vec<PathBuf>) {
    let raw = PathBuf::from(OsStr::from_bytes(bytes));
    let candidate = if canonical_roots.iter().any(|root| raw.starts_with(root)) {
        raw
    } else if let Some(canon) = super::access::canonicalize_direct(&raw)
        && canonical_roots.iter().any(|root| canon.starts_with(root))
    {
        canon
    } else {
        return;
    };
    paths.push(candidate);
}

fn probe_root_indexed(root: &Path, cancel: &AtomicBool) -> bool {
    let samples = sample_probe_names(root);
    if samples.is_empty() {
        return false;
    }
    let expr = samples
        .iter()
        .map(|name| format!("kMDItemFSName == \"{}\"", escape_query(name)))
        .collect::<Vec<_>>()
        .join(" || ");
    let mut child = match Command::new(MDFIND_PATH)
        .arg("-onlyin")
        .arg(root)
        .arg("-count")
        .arg(expr)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return false,
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    };
    let reader = std::thread::spawn(move || -> Vec<u8> {
        let mut out = Vec::new();
        let _ = stdout
            .by_ref()
            .take(MAX_PROBE_BYTES as u64)
            .read_to_end(&mut out);
        out
    });
    let ok = wait_child(&mut child, PROBE_TIMEOUT, cancel, None);
    let raw = match reader.join() {
        Ok(raw) => raw,
        Err(_) => return false,
    };
    if !ok || cancel.load(Ordering::Acquire) {
        return false;
    }
    String::from_utf8_lossy(&raw)
        .trim()
        .parse::<usize>()
        .is_ok_and(|count| count > 0)
}

fn sample_probe_names(root: &Path) -> Vec<String> {
    if root == Path::new("/") {
        let fast: Vec<String> = ["Applications", "Users"]
            .into_iter()
            .filter(|name| root.join(name).exists())
            .map(str::to_owned)
            .collect();
        if !fast.is_empty() {
            return fast;
        }
    }
    let mut names = Vec::new();
    let mut first_subdir = None;
    let Ok(entries) = std::fs::read_dir(root) else {
        return names;
    };
    for entry in entries.flatten().take(32) {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.is_empty() || name.starts_with('.') {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() && first_subdir.is_none() {
            first_subdir = Some(entry.path());
        }
        if !names.contains(&name) {
            names.push(name);
        }
        if names.len() >= MAX_PROBE_SAMPLES {
            return names;
        }
    }
    if names.len() < MAX_PROBE_SAMPLES
        && let Some(subdir) = first_subdir
        && let Ok(entries) = std::fs::read_dir(subdir)
    {
        for entry in entries.flatten().take(16) {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if name.is_empty() || name.starts_with('.') {
                continue;
            }
            if entry.file_type().is_ok_and(|ft| !ft.is_symlink()) && !names.contains(&name) {
                names.push(name);
            }
            if names.len() >= MAX_PROBE_SAMPLES {
                break;
            }
        }
    }
    names
}

fn wait_child(
    child: &mut Child,
    timeout: Duration,
    cancel: &AtomicBool,
    stop_early: Option<&AtomicBool>,
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::Acquire)
            || stop_early.is_some_and(|flag| flag.load(Ordering::Acquire))
        {
            let _ = child.kill();
            let _ = child.wait();
            return false;
        }
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_escaping_neutralizes_quotes_and_wildcards() {
        assert_eq!(escape_query("a\"b\\c*d?e"), "a\\\"b\\\\c\\*d\\?e");
        assert_eq!(escape_query("plain"), "plain");
    }

    #[test]
    fn build_query_handles_name_extensions_and_empty() {
        assert_eq!(
            build_query("report", &[]).as_deref(),
            Some("kMDItemFSName == \"*report*\"cd")
        );
        assert_eq!(
            build_query("", &[".PDF".into(), "md".into()]).as_deref(),
            Some("(kMDItemFSName == \"*.PDF\"cd || kMDItemFSName == \"*.md\"cd)")
        );
        assert_eq!(build_query("   ", &[]), None);
    }

    #[test]
    fn discover_respects_disable_flag_and_binary_presence() {
        assert!(Spotlight::discover_with(true, Path::new(MDFIND_PATH)).is_none());
        assert!(
            Spotlight::discover_with(false, Path::new("/nonexistent/muselink-mdfind")).is_none()
        );
        if Path::new(MDFIND_PATH).is_file() {
            assert!(Spotlight::discover_with(false, Path::new(MDFIND_PATH)).is_some());
        }
    }

    #[test]
    fn unindexed_temp_directory_falls_back_to_built_in_index() {
        let Some(engine) = Spotlight::discover(Path::new("/tmp")) else {
            return;
        };
        // Use a hidden dot-directory under `/tmp` with `.metadata_never_index`
        // rather than `std::env::temp_dir()` (GitHub Actions sets `TMPDIR`
        // inside `/Users/runner`, which Spotlight actively indexes).
        let dir = Path::new("/tmp").join(format!(
            ".muse-spotlight-unindexed-{}",
            super::super::token::generate()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".metadata_never_index"), b"").unwrap();
        std::fs::write(dir.join("report.pdf"), b"demo").unwrap();
        let cancel = AtomicBool::new(false);
        let result = engine.query(std::slice::from_ref(&dir), &[], "report", &[], &cancel);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            result.is_none(),
            "unindexed directory must fall back instead of returning empty Spotlight results"
        );
    }

    #[test]
    fn cancelled_query_returns_none_immediately() {
        let Some(engine) = Spotlight::discover(Path::new("/tmp")) else {
            return;
        };
        let cancel = AtomicBool::new(true);
        assert!(
            engine
                .query(&[PathBuf::from("/")], &[], "Applications", &[], &cancel)
                .is_none()
        );
    }

    #[test]
    fn indexed_applications_dir_returns_spotlight_candidates_when_spotlight_enabled() {
        let Some(engine) = Spotlight::discover(Path::new("/tmp")) else {
            return;
        };
        let apps = PathBuf::from("/Applications");
        let cancel = AtomicBool::new(false);
        if !apps.is_dir() || !probe_root_indexed(&apps, &cancel) {
            return;
        }
        // Query a specific top-level entry name (preferring an `.app` bundle
        // or the longest entry name) rather than a broad substring like "app",
        // so CI runners with large Xcode bundles stay well under `CANDIDATE_LIMIT`.
        let samples = sample_probe_names(&apps);
        let Some(target) = samples
            .iter()
            .filter(|name| name.ends_with(".app"))
            .max_by_key(|name| name.len())
            .or_else(|| samples.iter().max_by_key(|name| name.len()))
        else {
            return;
        };
        let candidates = engine
            .query(std::slice::from_ref(&apps), &[], target, &[], &cancel)
            .expect("indexed /Applications should be served by Spotlight");
        assert!(candidates.covered);
        assert!(candidates.paths.iter().all(|p| p.starts_with(&apps)));
    }
}
