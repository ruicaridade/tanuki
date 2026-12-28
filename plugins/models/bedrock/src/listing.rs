use std::collections::HashSet;
use std::time::Duration;

use aws_config::SdkConfig;
use aws_sdk_bedrock::Client;
use aws_sdk_bedrock::error::DisplayErrorContext;
use aws_sdk_bedrock::types::{
    FoundationModelLifecycleStatus, InferenceProfileStatus, InferenceProfileSummary, InferenceProfileType,
    InferenceType, ModelModality,
};
use rig_bedrock::completion::Converse;
use tanuki_provider::{ModelChoice, OFFERED_MODELS};
use thiserror::Error;
use tokio::time::error::Elapsed;
use tokio::time::timeout;
use tracing::warn;

use crate::rig::with_efforts;

const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Error)]
enum ListingError {
    #[error("{0}")]
    Refused(String),
    #[error("AWS took too long to answer")]
    Slow(#[from] Elapsed),
}

pub async fn list(configuration: &SdkConfig) -> Vec<ModelChoice> {
    let client = Client::new(configuration);
    let listed = timeout(TIMEOUT, read(&client)).await.map_err(ListingError::from).flatten();

    listed.unwrap_or_else(|error| {
        warn!(%error, "Bedrock's models can't be listed, so an admin has to type their IDs");
        Vec::new()
    })
}

async fn read(client: &Client) -> Result<Vec<ModelChoice>, ListingError> {
    let models = client.list_foundation_models().by_output_modality(ModelModality::Text).send();
    let profiles = client
        .list_inference_profiles()
        .type_equals(InferenceProfileType::SystemDefined)
        .into_paginator()
        .items()
        .send()
        .collect::<Result<Vec<_>, _>>();
    let models = models.await.map_err(refused)?;
    let profiles = profiles.await.map_err(refused)?;

    let mut known = HashSet::new();
    let mut choices = Vec::new();

    for model in models.model_summaries() {
        let active = model
            .model_lifecycle()
            .is_none_or(|lifecycle| *lifecycle.status() == FoundationModelLifecycleStatus::Active);

        if !active || !suits_bots(model.model_id()) {
            continue;
        }

        known.insert(model.model_id());

        if model.inference_types_supported().contains(&InferenceType::OnDemand) {
            choices.push(choice(model.model_id(), model.model_name().unwrap_or(model.model_id())));
        }
    }

    let usable = profiles.iter().filter(|profile| {
        *profile.status() == InferenceProfileStatus::Active
            && source(profile).is_some_and(|model| known.contains(model))
    });
    choices.extend(
        usable.map(|profile| choice(profile.inference_profile_id(), profile.inference_profile_name())),
    );

    choices.retain(ModelChoice::is_valid);
    choices.sort_by_cached_key(|choice| choice.name.to_lowercase());
    choices.truncate(OFFERED_MODELS);
    Ok(choices)
}

fn source(profile: &InferenceProfileSummary) -> Option<&str> {
    profile.models().first()?.model_arn()?.rsplit('/').next()
}

fn suits_bots(model: &str) -> bool {
    Converse::new(model).spec(model).is_none_or(|spec| spec.tools)
}

fn choice(id: &str, name: &str) -> ModelChoice {
    let named = ModelChoice { name: name.to_owned(), ..id.into() };

    match Converse::new(id).spec(id) {
        Some(spec) => with_efforts(named, &spec.reasoning),
        None => named,
    }
}

fn refused(error: impl std::error::Error) -> ListingError {
    ListingError::Refused(DisplayErrorContext(error).to_string())
}
