//! DiskANN primitives shared by native vector sets and derived search fields.
use diskann_inmem::{
    Index, Metric,
    diskann::{
        graph::{
            config::{Builder as GraphBuilder, MaxDegree as DaMaxDegree},
            search::{
                Knn,
                filtered::{AdaptiveL, InlineFilterSearch},
            },
        },
        neighbor::{BackInserter, Neighbor},
    },
    diskann_utils::views::rowmajor,
    index::Read as IndexRead,
    num::{Capacity, MaxDegree},
    repr::Full,
};
use std::io;

pub(super) mod distance;

pub(super) const CAPACITY: usize = 16_000_000;

// Keep the small-set scan bounded by both row count and vector storage.
pub(super) fn flat_limit(row_bytes: usize, packed: bool) -> usize {
    let budget = if packed { 512 * 1024 } else { 2 * 1024 * 1024 };
    4096.min(budget / row_bytes.max(1))
}

pub(super) fn create<T: diskann_inmem::repr::FullPrecision, I: diskann_inmem::index::Id>(
    start: Box<[T]>,
    metric: Metric,
    degree: usize,
    width: usize,
) -> io::Result<Index<Full<T>, I>> {
    let graph = GraphBuilder::new(degree, DaMaxDegree::default_slack(), width, metric.into())
        .build()
        .map_err(io::Error::other)?;
    let cfg = Full::config(
        Capacity::new(CAPACITY),
        MaxDegree::new(graph.max_degree().get()),
        metric,
        rowmajor::Owned::row_vector(start),
    )
    .map_err(io::Error::other)?;
    Index::new(cfg, graph).map_err(io::Error::other)
}

pub(super) fn search<
    T: diskann_inmem::repr::FullPrecision,
    I: diskann_inmem::index::Id + Copy + Default,
>(
    r: &IndexRead<'_, Full<T>, I>,
    q: &[T],
    k: usize,
    ef: usize,
    filter: Option<&(dyn Fn(&I) -> bool + Send + Sync)>,
) -> io::Result<Vec<(I, f32)>> {
    // EF bounds traversal, not the number of external IDs to resolve.
    let mut results = vec![Neighbor::new(I::default(), 0.0); k];
    let mut out = BackInserter::new(&mut results);
    if let Some(pred) = filter {
        let params = InlineFilterSearch::new(
            Knn::new_default(ef).map_err(|e| io::Error::other(format!("{e:?}")))?,
            Some(AdaptiveL::default()),
        );
        let mut s = r
            .filtered_inline(q, pred)
            .map_err(|e| io::Error::other(format!("diskann search: {e:?}")))?;
        let _ = s
            .inline_filtered(params, &mut out)
            .map_err(|e| io::Error::other(format!("diskann search: {e:?}")))?;
    } else {
        let knn = Knn::new_default(ef).map_err(|e| io::Error::other(format!("{e:?}")))?;
        let _ = r
            .search(q, knn, &mut out)
            .map_err(|e| io::Error::other(format!("diskann search: {e:?}")))?;
    }
    let count = diskann_inmem::diskann::graph::SearchOutputBuffer::current_len(&out);
    Ok(results
        .into_iter()
        .take(count)
        .map(|n| (*n.id(), *n.distance()))
        .collect())
}

#[cfg(feature = "search")]
struct Placement {
    cpus: usize,
    bind: Box<dyn Fn(usize) + Sync>,
}

#[cfg(feature = "search")]
thread_local! {
    static PLACEMENT: std::cell::OnceCell<Placement> = const { std::cell::OnceCell::new() };
}

/// A pinned caller can supply its original CPU budget and place helpers
/// without changing the calling thread's own affinity.
#[cfg(feature = "search")]
#[doc(hidden)]
pub fn set_build_placement(count: usize, place: impl Fn(usize) + Sync + 'static) {
    PLACEMENT.with(|p| {
        let _ = p.set(Placement {
            cpus: count,
            bind: Box::new(place),
        });
    });
}

#[cfg(any(feature = "search", feature = "persistence"))]
/// Use the calling thread too. No pool or per-row hand-off survives a rebuild.
pub(super) fn build_rows(
    rows: usize,
    build: impl Fn(usize) -> io::Result<()> + Sync,
) -> io::Result<()> {
    fn run(
        rows: usize,
        build: &(impl Fn(usize) -> io::Result<()> + Sync),
        cpus: usize,
        place: &(dyn Fn(usize) + Sync),
    ) -> io::Result<()> {
        let workers = cpus.min(12).min(rows.div_ceil(4096)).max(1);
        if workers == 1 {
            return (0..rows).try_for_each(build);
        }
        // Share contiguous ranges. Edge insertion cost grows with the graph,
        // and a slower CPU should not hold up every other builder at the end.
        use std::sync::atomic::{AtomicUsize, Ordering};
        let next = AtomicUsize::new(0);
        let part = || loop {
            let start = next.fetch_add(64, Ordering::Relaxed);
            if start >= rows {
                return Ok::<(), io::Error>(());
            }
            (start..(start + 64).min(rows)).try_for_each(build)?;
        };
        std::thread::scope(|scope| {
            let mut jobs = Vec::with_capacity(workers - 1);
            for i in 1..workers {
                jobs.push(std::thread::Builder::new().spawn_scoped(scope, move || {
                    place(i);
                    part()
                })?);
            }
            part()?;
            for job in jobs {
                job.join()
                    .map_err(|_| io::Error::other("vector rebuild worker failed"))??;
            }
            Ok(())
        })
    }
    #[cfg(feature = "search")]
    if let Some(result) = PLACEMENT.with(|p| {
        p.get()
            .map(|placement| run(rows, &build, placement.cpus, placement.bind.as_ref()))
    }) {
        return result;
    }
    run(
        rows,
        &build,
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8),
        &|_| {},
    )
}
