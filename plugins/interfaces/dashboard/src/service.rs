use std::collections::BTreeSet;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use tanuki::avatars;
use tanuki::prelude::*;
use tanuki::schema::avatar::BotAvatar;
use tanuki::services::{Access, Bots, Identities, Models};

use crate::extensions::Extensions;
use crate::queries;
use crate::schema::{AvatarLayerDetail, DashboardBot, ModelOption, SignInDetail, WorkspaceDetail};

#[derive(Service)]
pub struct DashboardService {
    db: Db,
    context: Dep<Context>,
    extensions: Dep<Extensions>,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    identities: Dep<dyn Identities>,
    models: Dep<dyn Models>,
}

impl DashboardService {
    pub fn sign_in(&self) -> SignInDetail {
        let sign_in_path = self.context.registry.plugins().iter().find_map(|plugin| {
            let path = plugin.identity_source()?.browser_sign_in()?;
            Some(format!("/plugins/{}{path}", plugin.name()))
        });
        SignInDetail { sign_in_path }
    }

    pub async fn sign_in_origins(&self, scope: &Scope) -> Result<BTreeSet<String>> {
        let mut origins = BTreeSet::new();

        for source in self.context.registry.identity_sources() {
            let addresses = source.browser_addresses(scope).await?;
            origins.extend(addresses.iter().map(|address| address.origin().ascii_serialization()));
        }

        Ok(origins)
    }

    pub async fn workspace(&self, user: &User, logout_path: Option<String>) -> Result<WorkspaceDetail> {
        let registry = &self.context.registry;
        let models = self.models.catalog().await?;
        let user = self.identities.detail(user);

        let mut plugins: Vec<_> = registry.plugins().iter().map(|plugin| plugin.name().to_owned()).collect();
        plugins.sort();

        let offered = models.entries().iter().map(|entry| ModelOption {
            id: entry.model_id.clone(),
            worker_runtime: (!entry.runtime().worker_tokens().is_empty())
                .then(|| entry.plugin.name().to_owned()),
            name: entry.choice.name.clone(),
            thinking: entry.choice.thinking.clone(),
            default_thinking: entry.choice.default_thinking.clone(),
        });

        Ok(WorkspaceDetail {
            extensions: self.extensions.visible(user.admin),
            logout_path,
            bots: self.visible_bots(user.id).await?,
            user,
            models: offered.collect(),
            default_model: models.default_model_id().map(str::to_owned),
            tools: registry.bot_tools().keys().map(|tool| (*tool).to_owned()).collect(),
            plugins,
        })
    }

    async fn visible_bots(&self, user_id: Uuid) -> Result<Vec<DashboardBot>> {
        let bots = self.bots.list().await?;
        let levels = self.access.levels(&bots, Some(user_id)).await?;
        let visible: Vec<_> = levels.keys().copied().collect();
        let plugins = self.context.registry.plugins().iter();
        let integrations: Vec<_> = plugins
            .filter(|plugin| plugin.integration().is_some())
            .map(|plugin| plugin.name().to_owned())
            .collect();
        let mut connections = queries::list_connections(&self.db, &visible, &integrations).await?;

        let shown = bots.iter().filter_map(|bot| {
            Some(DashboardBot {
                bot: bot.list_item(),
                id: bot.id,
                level: *levels.get(&bot.id)?,
                builtin: bot.builtin,
                portrait: portrait(&bot.avatar),
                connections: connections.remove(&bot.id).unwrap_or_default(),
            })
        });
        Ok(shown.collect())
    }
}

pub fn portrait(avatar: &BotAvatar) -> String {
    BASE64_STANDARD.encode(avatars::compose(avatar))
}

pub fn portrait_layers() -> Vec<AvatarLayerDetail> {
    let layers = avatars::layers().into_iter().map(|layer| AvatarLayerDetail {
        name: layer.name.to_owned(),
        options: layer.options.into_iter().map(|(part, svg)| (part, BASE64_STANDARD.encode(svg))).collect(),
    });
    layers.collect()
}
