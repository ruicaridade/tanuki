use aws_sdk_bedrockagentcorecontrol::Client;
use aws_sdk_bedrockagentcorecontrol::error::{DisplayErrorContext, ProvideErrorMetadata};
use aws_sdk_bedrockagentcorecontrol::types::{
    CodeInterpreterNetworkConfiguration, CodeInterpreterNetworkMode, CodeInterpreterStatus, ResourceType,
};
use tokio::time::{sleep, timeout};

use crate::errors::CodeInterpreterError;
use crate::settings::CodeInterpreterSettings;

const DESCRIPTION: &str = "Tanuki bot sandboxes with internet access";

pub struct Provisioner<'a> {
    client: Client,
    settings: &'a CodeInterpreterSettings,
}

type Result<T> = std::result::Result<T, CodeInterpreterError>;

impl<'a> Provisioner<'a> {
    pub fn new(client: Client, settings: &'a CodeInterpreterSettings) -> Self {
        Self { client, settings }
    }

    pub async fn ensure_public(&self) -> Result<String> {
        let id = match self.find().await? {
            Some(id) => id,
            None => self.create().await?,
        };
        let limit = self.settings.ready_timeout();

        timeout(limit, self.wait_until_ready(&id))
            .await
            .map_err(|_| self.refused(format!("it took longer than {} seconds", limit.as_secs_f64())))??;
        Ok(id)
    }

    async fn find(&self) -> Result<Option<String>> {
        let mut found =
            self.client.list_code_interpreters().r#type(ResourceType::Custom).into_paginator().items().send();

        while let Some(summary) = found.next().await {
            let summary = summary.map_err(|error| self.unanswered(&error))?;
            let leaving =
                matches!(summary.status, CodeInterpreterStatus::Deleting | CodeInterpreterStatus::Deleted);

            if !leaving && summary.name.as_deref() == Some(&self.settings.public_name) {
                return Ok(Some(summary.code_interpreter_id));
            }
        }

        Ok(None)
    }

    async fn create(&self) -> Result<String> {
        let network = CodeInterpreterNetworkConfiguration::builder()
            .network_mode(CodeInterpreterNetworkMode::Public)
            .build();
        let created = self
            .client
            .create_code_interpreter()
            .name(&self.settings.public_name)
            .description(DESCRIPTION)
            .network_configuration(network)
            .send()
            .await;

        match created {
            Ok(created) => Ok(created.code_interpreter_id),
            Err(error) => {
                let refusal = self.unanswered(&error);
                let conflict = error.as_service_error().is_some_and(|error| error.is_conflict_exception());

                if conflict { self.find().await?.ok_or(refusal) } else { Err(refusal) }
            }
        }
    }

    async fn wait_until_ready(&self, id: &str) -> Result<()> {
        loop {
            let found = self
                .client
                .get_code_interpreter()
                .code_interpreter_id(id)
                .send()
                .await
                .map_err(|error| self.unanswered(&error))?;
            let network = found.network_configuration.map(|network| network.network_mode);

            if network != Some(CodeInterpreterNetworkMode::Public) {
                return Err(self.refused("it exists without internet access"));
            }

            match found.status {
                CodeInterpreterStatus::Ready => return Ok(()),
                CodeInterpreterStatus::CreateFailed => {
                    let reason = found.failure_reason.filter(|reason| !reason.is_empty());
                    return Err(self.refused(reason.unwrap_or_else(|| "AWS couldn't create it".to_owned())));
                }
                _ => sleep(self.settings.ready_poll_interval()).await,
            }
        }
    }

    fn unanswered(&self, error: &(impl std::error::Error + ProvideErrorMetadata)) -> CodeInterpreterError {
        self.refused(match (error.message(), error.code()) {
            (Some(message), Some(code)) => format!("{message} ({code})"),
            _ => DisplayErrorContext(error).to_string(),
        })
    }

    fn refused(&self, reason: impl Into<String>) -> CodeInterpreterError {
        CodeInterpreterError::Provision { name: self.settings.public_name.clone(), reason: reason.into() }
    }
}
