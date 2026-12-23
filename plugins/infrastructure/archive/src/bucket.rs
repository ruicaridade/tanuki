use std::io::Write;
use std::time::Duration;

use aws_config::Region;
use aws_config::timeout::TimeoutConfig;
use aws_sdk_s3::Client;
use aws_sdk_s3::config::Builder;
use aws_sdk_s3::error::DisplayErrorContext;
use flate2::Compression;
use flate2::write::GzEncoder;
use futures::future::try_join_all;
use tanuki::prelude::*;
use tanuki::schema::hook::ArchivedEvent;

use crate::errors::ArchiveError;
use crate::settings::ArchiveSettings;

const PARALLEL_UPLOADS: usize = 16;
const PRECONDITION_FAILED: u16 = 412;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const READ_TIMEOUT: Duration = Duration::from_secs(30);

pub struct ArchiveBucket {
    client: Client,
    name: String,
}

impl ArchiveBucket {
    pub fn new(client: Client, name: impl Into<String>) -> Self {
        Self { client, name: name.into() }
    }

    pub async fn connect(settings: &ArchiveSettings) -> Self {
        let timeouts =
            TimeoutConfig::builder().connect_timeout(CONNECT_TIMEOUT).read_timeout(READ_TIMEOUT).build();
        let mut loader = aws_config::from_env().timeout_config(timeouts);

        if let Some(region) = &settings.region {
            loader = loader.region(Region::new(region.clone()));
        }
        if let Some(endpoint) = &settings.endpoint_url {
            loader = loader.endpoint_url(endpoint);
        }

        let configuration =
            Builder::from(&loader.load().await).force_path_style(settings.endpoint_url.is_some());
        Self::new(Client::from_conf(configuration.build()), &settings.bucket)
    }

    pub async fn store(&self, events: &[ArchivedEvent]) -> Result {
        for batch in events.chunks(PARALLEL_UPLOADS) {
            try_join_all(batch.iter().map(|event| self.upload(event))).await?;
        }
        Ok(())
    }

    async fn upload(&self, event: &ArchivedEvent) -> Result {
        let day = event.occurred_at.date_naive();
        let uploaded = self
            .client
            .put_object()
            .bucket(&self.name)
            .key(format!("events/date={day}/type={}/{}.jsonl.gz", event.kind, event.id.simple()))
            .body(compressed(event)?.into())
            .content_type("application/x-ndjson")
            .content_encoding("gzip")
            .if_none_match("*")
            .send()
            .await;

        let Err(error) = uploaded else { return Ok(()) };
        let stored =
            error.raw_response().is_some_and(|answer| answer.status().as_u16() == PRECONDITION_FAILED);

        if stored {
            return Ok(());
        }
        Err(ArchiveError::Upload { reason: DisplayErrorContext(error).to_string() }.into())
    }
}

fn compressed(event: &ArchivedEvent) -> Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
    serde_json::to_writer(&mut encoder, event)?;
    encoder.write_all(b"\n")?;

    Ok(encoder.finish()?)
}
