//! Field coverage of one kind: for every field path seen in its records, how many entries of each volume fill it.
//! Runs on a worker thread; the window polls [`Scan`].

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ovol::format::tree::{Node, is_empty};
use ovol::models::container::kind::Kind;

use crate::library::Library;

/// One field path.
pub struct Line {
    /// The path (`races[].course`; `[]` = any item of a list).
    pub path: String,
    /// Its Rust type as first seen.
    pub ty: String,
    /// Depth (for indenting).
    pub depth: usize,
    /// Entries that fill it, by volume.
    pub filled: Vec<usize>,
    /// Entries in which it is present at all (set or empty), by volume.
    pub present: Vec<usize>,
}

/// A finished or running scan.
#[derive(Default)]
pub struct Result {
    /// Field paths in first-seen order.
    pub lines: Vec<Line>,
    /// Entries of the kind, by volume.
    pub entries: Vec<usize>,
    /// Entries that did not decode: (content ID, error), the first 50.
    pub errors: Vec<(String, String)>,
    /// Entries that did not decode, in all.
    pub error_count: usize,
}

/// A scan on a worker thread.
pub struct Scan {
    /// Entries to read.
    pub total: usize,
    /// Entries read so far.
    pub done: Arc<AtomicUsize>,
    /// Set to stop early.
    pub stop: Arc<AtomicBool>,
    /// The result so far (complete once `done == total`).
    pub result: Arc<Mutex<Result>>,
}

impl Scan {
    /// Starts scanning `kind` in `lib`.
    pub fn start(lib: Arc<Library>, kind: Kind) -> Scan {
        let todo: Vec<usize> = (0..lib.entries.len())
            .filter(|&i| lib.entries[i].kind == Some(kind))
            .collect();
        let nvol = lib.volumes.len();
        let done = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let result = Arc::new(Mutex::new(Result {
            entries: vec![0; nvol],
            ..Result::default()
        }));
        let scan = Scan {
            total: todo.len(),
            done: done.clone(),
            stop: stop.clone(),
            result: result.clone(),
        };
        std::thread::spawn(move || {
            let mut at: HashMap<String, usize> = HashMap::new();
            for i in todo {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let vol = lib.entries[i].vol;
                let got = lib.record(i);
                let Ok(mut r) = result.lock() else { break };
                r.entries[vol] += 1;
                match got {
                    Some(Ok(node)) => {
                        let mut seen: HashMap<String, (String, usize, bool)> = HashMap::new();
                        let mut order = Vec::new();
                        walk(&node, "", "", 0, &mut seen, &mut order);
                        for p in order {
                            let (ty, depth, filled) = &seen[&p];
                            let n = *at.entry(p.clone()).or_insert_with(|| {
                                r.lines.push(Line {
                                    path: p.clone(),
                                    ty: ty.clone(),
                                    depth: *depth,
                                    filled: vec![0; nvol],
                                    present: vec![0; nvol],
                                });
                                r.lines.len() - 1
                            });
                            r.lines[n].present[vol] += 1;
                            if *filled {
                                r.lines[n].filled[vol] += 1;
                            }
                        }
                    }
                    Some(Err(e)) => {
                        r.error_count += 1;
                        if r.errors.len() < 50 {
                            r.errors.push((lib.entries[i].id.clone(), e));
                        }
                    }
                    None => {}
                }
                drop(r);
                done.fetch_add(1, Ordering::Relaxed);
            }
        });
        scan
    }

    /// Whether it has read every entry (or was stopped).
    pub fn finished(&self) -> bool {
        self.done.load(Ordering::Relaxed) >= self.total || self.stop.load(Ordering::Relaxed)
    }
}

/// The element type of a list type (`Vec<Race>` to `Race`), else the type.
fn item_type(ty: &str) -> String {
    ty.strip_prefix("Vec<")
        .and_then(|t| t.strip_suffix('>'))
        .map_or_else(|| ty.to_string(), str::to_string)
}

fn mark(
    seen: &mut HashMap<String, (String, usize, bool)>,
    order: &mut Vec<String>,
    path: &str,
    ty: &str,
    depth: usize,
    filled: bool,
) {
    match seen.get_mut(path) {
        Some(s) => s.2 |= filled,
        None => {
            seen.insert(path.to_string(), (ty.to_string(), depth, filled));
            order.push(path.to_string());
        }
    }
}

fn join(path: &str, name: &str) -> String {
    if path.is_empty() {
        name.to_string()
    } else {
        format!("{path}.{name}")
    }
}

/// Marks every path under `n` (one record): filled when any occurrence holds something. A group of fields counts
/// as filled only when something inside it is filled. Returns whether `n` is filled.
fn walk(
    n: &Node,
    path: &str,
    ty: &str,
    depth: usize,
    seen: &mut HashMap<String, (String, usize, bool)>,
    order: &mut Vec<String>,
) -> bool {
    // Mark first so parents list before their fields; the fill is set once the children are known.
    if !path.is_empty() {
        mark(seen, order, path, ty, depth, false);
    }
    let d = if path.is_empty() { 0 } else { depth + 1 };
    let filled = match n {
        Node::Fields(fs) => {
            let mut any = false;
            for f in fs {
                any |= walk(&f.node, &join(path, &f.name), &f.ty, d, seen, order);
            }
            any
        }
        Node::Variant(v, fs) => {
            let vp = join(path, v);
            mark(seen, order, &vp, "variant", d, true);
            for f in fs {
                walk(&f.node, &join(&vp, &f.name), &f.ty, d + 1, seen, order);
            }
            true
        }
        Node::List(items) => {
            let ip = format!("{path}[]");
            let it = item_type(ty);
            let mut any = false;
            for x in items {
                any |= walk(x, &ip, &it, d, seen, order);
            }
            any
        }
        Node::Scalar(_) | Node::Missing | Node::Numbers { .. } => !is_empty(n),
    };
    if !path.is_empty() && filled {
        mark(seen, order, path, ty, depth, true);
    }
    filled
}
