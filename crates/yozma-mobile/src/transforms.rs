//! Edits of selected text, reached from Android's text-selection menu in any app. The same
//! transforms as Win+Alt+digit on the desktop: the other alphabet by rule, the rest by model.

use crate::{MobileError, Yozma};
use yozma_core::pipeline::{in_other_latin, in_other_script};
use yozma_core::ports::SessionStore;
use yozma_core::transforms::TransformAction;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TransformItem {
    /// `polish`, `formal`, `script`, `alphabet`, or the key of one the person wrote.
    pub key: String,
    /// Empty for the built-in ones, whose names the app translates.
    pub name: String,
    pub custom: bool,
    /// Edited by a model, which is for paid plans. Changing the alphabet is not, and is for everyone.
    pub needs_model: bool,
}

#[uniffi::export]
impl Yozma {
    pub fn transforms(&self) -> Vec<TransformItem> {
        SessionStore::transforms(&self.store)
            .into_iter()
            .map(|transform| TransformItem {
                needs_model: matches!(transform.action(), TransformAction::Edit(_)),
                name: if transform.custom { transform.name } else { String::new() },
                key: transform.key,
                custom: transform.custom,
            })
            .collect()
    }

    /// The selected text, edited. The other alphabet is instant and offline; everything else asks
    /// the backend's model and blocks for up to a few seconds. The backend keeps that to paid
    /// plans: on Free it answers `PlanRequired`, and the app shows the way to the plans.
    pub fn run_transform(&self, key: String, text: String) -> Result<String, MobileError> {
        if text.trim().is_empty() {
            return Err(MobileError::Invalid);
        }
        let transforms = SessionStore::transforms(&self.store);
        let transform = transforms.iter().find(|transform| transform.key == key).ok_or(MobileError::Invalid)?;
        match transform.action() {
            TransformAction::OtherScript => {
                let settings = SessionStore::settings(&self.store);
                Ok(in_other_script(&text, &settings, &SessionStore::dictionary(&self.store)))
            }
            TransformAction::OtherLatin => {
                let settings = SessionStore::settings(&self.store);
                Ok(in_other_latin(&text, &settings, &SessionStore::dictionary(&self.store)))
            }
            TransformAction::Edit(task) => self.runtime.block_on(self.cloud.rewrite(&task, &text)).map_err(|error| {
                log::warn!("could not edit the text: {error}");
                MobileError::from(error)
            }),
        }
    }
}
