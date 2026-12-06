//! Retrieval strategy: BM25, or BM25 + local embeddings fused with RRF.

use std::collections::HashMap;
use std::path::Path;

use crate::embed;
use crate::search::{bm25_rank, load_skills, Hit, Skill};

fn embed_mode() -> u8 {
    match std::env::var("BYEOLJARI_EMBED").as_deref() {
        Ok("always") => 2,
        Ok("auto") | Ok("1") => 1,
        _ => 0,
    }
}

/// Confidence threshold for the fast BM25 path in auto mode.
const BM25_CONFIDENT: f64 = 6.0;

/// Returns (skills, hits, mode). Falls back to BM25 when embeddings are unavailable.
pub fn retrieve(query: &str, limit: usize, root: &Path) -> (Vec<Skill>, Vec<Hit>, &'static str) {
    let rows = load_skills(root);
    let mut bm25 = bm25_rank(query, &rows);

    let mode = embed_mode();
    if mode == 0 {
        bm25.truncate(limit);
        return (rows, bm25, "bm25");
    }
    // Auto: a confident lexical match stays on the fast path (~10 ms).
    if mode == 1
        && bm25
            .first()
            .map(|h| h.score >= BM25_CONFIDENT)
            .unwrap_or(false)
    {
        bm25.truncate(limit);
        return (rows, bm25, "bm25");
    }

    let Some(model_cell) = embed::shared_model() else {
        bm25.truncate(limit);
        return (rows, bm25, "bm25");
    };
    let Ok(mut model) = model_cell.lock() else {
        bm25.truncate(limit);
        return (rows, bm25, "bm25");
    };
    let Some(index) = embed::ensure_index(&mut model, root) else {
        bm25.truncate(limit);
        return (rows, bm25, "bm25");
    };
    let Some(qv) = embed::query_vector(&mut model, query) else {
        bm25.truncate(limit);
        return (rows, bm25, "bm25");
    };

    let emb = embed::rank(&index, &qv);
    let by_id = embed::metadata(&rows);
    let bm25_by_id: HashMap<&str, &Hit> = bm25.iter().map(|h| (h.id.as_str(), h)).collect();

    // Reciprocal Rank Fusion: resilient to different score scales.
    const K: f64 = 60.0;
    let mut fused: HashMap<&str, f64> = HashMap::new();
    for (rank, hit) in bm25.iter().enumerate() {
        *fused.entry(hit.id.as_str()).or_default() += 1.0 / (K + rank as f64 + 1.0);
    }
    for (rank, (id, _)) in emb.iter().take(50).enumerate() {
        *fused.entry(id).or_default() += 1.0 / (K + rank as f64 + 1.0);
    }

    let mut hits: Vec<Hit> = fused
        .into_iter()
        .filter_map(|(id, score)| {
            let meta = by_id.get(id)?;
            Some(Hit {
                id: meta.id.clone(),
                name: meta.name.clone(),
                description: meta.description.clone(),
                hidden: meta.hidden,
                score,
                matched: bm25_by_id.get(id).map(|h| h.matched.clone()).unwrap_or_default(),
            })
        })
        .collect();
    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    });
    hits.truncate(limit);
    (rows, hits, "hybrid")
}
