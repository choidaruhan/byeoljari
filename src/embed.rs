//! Local multilingual embeddings for semantic retrieval (fastembed / ONNX).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use fastembed::{AutoDevicePolicy, EmbeddingModel, TextEmbedding, TextInitOptions};
use serde::{Deserialize, Serialize};

use crate::search::{load_skills, Skill};

const MODEL_TAG: &str = "multilingual-e5-small-v1";

fn model_choice() -> (EmbeddingModel, &'static str) {
    match std::env::var("BYEOLJARI_EMBED_MODEL").as_deref() {
        Ok("minilm") => (
            EmbeddingModel::ParaphraseMLMiniLML12V2,
            "paraphrase-multilingual-minilm-l12-v2",
        ),
        Ok("mpnet") => (
            EmbeddingModel::ParaphraseMLMpnetBaseV2,
            "paraphrase-multilingual-mpnet-base-v2",
        ),
        Ok("base") => (EmbeddingModel::MultilingualE5Base, "multilingual-e5-base"),
        Ok("large") => (EmbeddingModel::MultilingualE5Large, "multilingual-e5-large"),
        _ => (EmbeddingModel::MultilingualE5Small, MODEL_TAG),
    }
}

#[derive(Serialize, Deserialize)]
struct Cache {
    model: String,
    hash: u64,
    ids: Vec<String>,
    vectors: Vec<Vec<f32>>,
}

pub struct Index {
    pub ids: Vec<String>,
    pub vectors: Vec<Vec<f32>>,
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
}

fn cache_dir() -> PathBuf {
    home().join(".cache").join("byeoljari")
}

fn model_dir() -> PathBuf {
    cache_dir().join("fastembed")
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn passage_text(s: &Skill) -> String {
    // Long vendor descriptions dilute the signal; keep the identifying part.
    let desc: String = s.description.chars().take(240).collect();
    format!("{} {} {}", s.id, s.name, desc)
}

fn skills_hash(skills: &[Skill]) -> u64 {
    let mut buf = String::from("v2\u{1d}");
    for s in skills {
        buf.push_str(&passage_text(s));
        buf.push('\u{1e}');
    }
    fnv1a(buf.as_bytes())
}

fn normalize(v: &mut [f32]) {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

use std::sync::{Mutex, OnceLock};

pub fn open_model() -> Option<TextEmbedding> {
    let _ = fs::create_dir_all(model_dir());
    let (model, _) = model_choice();
    TextEmbedding::try_new(
        TextInitOptions::new(model)
            .with_cache_dir(model_dir())
            .with_execution_providers(vec![ort::ep::CPU::default().build()])
            .with_auto_device(AutoDevicePolicy::PreferCPU)
            .with_show_download_progress(false),
    )
    .ok()
}

static SHARED: OnceLock<Option<Mutex<TextEmbedding>>> = OnceLock::new();

/// Load the model once per process; evaluation reuses it across queries.
pub fn shared_model() -> Option<&'static Mutex<TextEmbedding>> {
    SHARED.get_or_init(|| open_model().map(Mutex::new)).as_ref()
}

pub fn ensure_index(model: &mut TextEmbedding, root: &Path) -> Option<Index> {
    let (_, tag) = model_choice();
    let skills = load_skills(root);
    if skills.is_empty() {
        return None;
    }
    let hash = skills_hash(&skills);
    let path = cache_dir().join(format!("index-{tag}-{hash:016x}.json"));

    if let Ok(text) = fs::read_to_string(&path) {
        if let Ok(cache) = serde_json::from_str::<Cache>(&text) {
            if cache.model == tag && cache.hash == hash {
                return Some(Index {
                    ids: cache.ids,
                    vectors: cache.vectors,
                });
            }
        }
    }

    eprintln!("byeol: building embedding index (first run downloads the model)...");
    let e5 = tag.starts_with("multilingual-e5");
    let texts: Vec<String> = skills
        .iter()
        .map(|s| {
            let body = passage_text(s);
            if e5 {
                format!("passage: {body}")
            } else {
                body
            }
        })
        .collect();
    let mut vectors = model.embed(&texts, Some(32)).ok()?;
    for v in &mut vectors {
        normalize(v);
    }
    let ids: Vec<String> = skills.iter().map(|s| s.id.clone()).collect();
    let cache = Cache {
        model: tag.to_string(),
        hash,
        ids: ids.clone(),
        vectors: vectors.clone(),
    };
    if let Ok(text) = serde_json::to_string(&cache) {
        let _ = fs::create_dir_all(cache_dir());
        let _ = fs::write(&path, text);
    }
    Some(Index { ids, vectors })
}

pub fn query_vector(model: &mut TextEmbedding, query: &str) -> Option<Vec<f32>> {
    let (_, tag) = model_choice();
    let text = if tag.starts_with("multilingual-e5") {
        format!("query: {query}")
    } else {
        query.to_string()
    };
    let mut out = model.embed(vec![text], Some(1)).ok()?;
    let mut v = out.pop()?;
    normalize(&mut v);
    Some(v)
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Cosine ranking over the cached index: (skill id, similarity), best first.
pub fn rank<'a>(index: &'a Index, query: &[f32]) -> Vec<(&'a str, f32)> {
    let mut scored: Vec<(&str, f32)> = index
        .ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), cosine(query, &index.vectors[i])))
        .collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scored
}

pub fn metadata(skills: &[Skill]) -> HashMap<&str, &Skill> {
    skills.iter().map(|s| (s.id.as_str(), s)).collect()
}
