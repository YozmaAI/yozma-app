//! Plugs the backend into what the engine asks a model to do.

use crate::client::{Cloud, CloudError};
use serde::Deserialize;
use std::sync::Arc;
use yozma_core::ports::{RewriteTask, Rewriter};

#[derive(Deserialize)]
struct Rewritten {
    text: String,
}

impl Cloud {
    /// The text goes through the backend to the model and neither keeps it.
    pub async fn rewrite(&self, task: &RewriteTask, text: &str) -> Result<String, CloudError> {
        let body = match task {
            RewriteTask::Style(style) => serde_json::json!({ "text": text, "style": style }),
            RewriteTask::Instruction(instruction) => serde_json::json!({ "text": text, "style": "custom", "instruction": instruction }),
        };
        let answer: Rewritten = self.post_json("/v1/text/rewrite", body.to_string()).await?;
        Ok(answer.text)
    }
}

pub struct CloudRewriter {
    pub cloud: Arc<Cloud>,
    pub runtime: tokio::runtime::Handle,
}

impl Rewriter for CloudRewriter {
    fn rewrite(&self, task: &RewriteTask, text: &str) -> Option<String> {
        self.runtime.block_on(self.cloud.rewrite(task, text)).map_err(|error| log::warn!("could not edit the text: {error}")).ok()
    }
}
