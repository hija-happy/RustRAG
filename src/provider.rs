use anyhow::{Context, Result};
use fastembed::{Pooling, TextEmbedding, TokenizerFiles, UserDefinedEmbeddingModel};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

/// Providers must return one vector per input, in order, in a stable embedding space.
pub trait EmbeddingProvider {
    fn identity(&self) -> &str;
    fn dimension(&self) -> usize;
    fn embed(&mut self, texts: &[&str]) -> Result<Vec<Vec<f32>>>;
}

/// CPU FastEmbed with local all-MiniLM-L6-v2 model assets.
pub struct MiniLm {
    model: TextEmbedding,
    id: String,
}
impl MiniLm {
    pub fn load(dir: &Path, runtime: &Path) -> Result<Self> {
        let runtime = runtime
            .canonicalize()
            .with_context(|| format!("missing ONNX Runtime at {}", runtime.display()))?;
        let environment = ort::init_from(runtime)?.with_telemetry(false).build()?;
        let mut hash = Sha256::new();
        let mut read = |name: &str| -> Result<Vec<u8>> {
            let path = dir.join(name);
            let data = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
            hash.update(Sha256::digest(&data));
            Ok(data)
        };
        let definition = UserDefinedEmbeddingModel::new(
            read("model.onnx")?,
            TokenizerFiles {
                tokenizer_file: read("tokenizer.json")?,
                config_file: read("config.json")?,
                special_tokens_map_file: read("special_tokens_map.json")?,
                tokenizer_config_file: read("tokenizer_config.json")?,
            },
        )
        .with_pooling(Pooling::Mean);
        let options = fastembed::InitOptionsUserDefined::default().with_environment(environment);
        let model = TextEmbedding::try_new_from_user_defined(definition, options)?;
        Ok(Self {
            model,
            id: format!("minilm-mean-v1:{:x}", hash.finalize()),
        })
    }
}
impl EmbeddingProvider for MiniLm {
    fn identity(&self) -> &str {
        &self.id
    }
    fn dimension(&self) -> usize {
        384
    }
    fn embed(&mut self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        Ok(self.model.embed(texts, Some(16))?)
    }
}
