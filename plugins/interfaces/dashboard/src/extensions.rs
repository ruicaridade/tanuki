use axum::response::{IntoResponse, Response};
use axum::routing::get;
use sha2::{Digest, Sha256};
use tanuki::http::{OpenApiRouter, Path, header};
use tanuki::prelude::*;
use tanuki::schema::parse;
use tanuki::tracing::error;

use crate::errors::DashboardError;
use crate::schema::{ExtensionDetail, ExtensionManifest, PluginName};
use crate::shell::{IMMUTABLE, content_type};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().route("/extensions/{name}/{version}/{asset}", get(extension_asset))
}

async fn extension_asset(
    Path((name, version, asset)): Path<(String, String, String)>,
    extensions: Dep<Extensions>,
) -> Result<Response> {
    let content = extensions.find(&name, &version, &asset).ok_or(DashboardError::AssetNotFound)?;
    let headers = [
        (header::CONTENT_TYPE, content_type(&asset)),
        (header::CACHE_CONTROL, IMMUTABLE.to_owned()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
    ];
    Ok((headers, content).into_response())
}

pub struct Extensions(Vec<Bundle>);

struct Bundle {
    version: String,
    detail: ExtensionDetail,
    files: Vec<String>,
    assets: DashboardAssets,
}

impl Extensions {
    pub fn load(plugins: &[Arc<dyn Plugin>]) -> Self {
        let mut bundles = Vec::new();

        for plugin in plugins {
            let Some(frontend) = plugin.dashboard_frontend() else {
                continue;
            };

            match Bundle::load(plugin.name(), frontend.dashboard_assets()) {
                Ok(bundle) => bundles.push(bundle),
                Err(error) => error!(%error, plugin = plugin.name(), "skipping a dashboard extension"),
            }
        }

        Self(bundles)
    }

    pub fn visible(&self, admin: bool) -> Vec<ExtensionDetail> {
        let visible = self.0.iter().filter(|bundle| admin || !bundle.assets.admin_only);
        visible.map(|bundle| bundle.detail.clone()).collect()
    }

    fn find(&self, name: &str, version: &str, asset: &str) -> Option<Vec<u8>> {
        let bundle = self.0.iter().find(|bundle| bundle.detail.name == name && bundle.version == version)?;
        let file = bundle.files.iter().find(|file| *file == asset)?;
        Some(bundle.assets.find(file)?.into_owned())
    }
}

impl Bundle {
    fn load(plugin: &str, assets: DashboardAssets) -> Result<Self> {
        let invalid = |reason| DashboardError::InvalidBundle { plugin: plugin.to_owned(), reason };
        let name: PluginName = plugin.parse().map_err(|_| invalid("its name doesn't fit in a URL"))?;
        let manifest = assets.find("manifest.json").ok_or_else(|| invalid("it has no manifest"))?;
        let manifest: ExtensionManifest = parse(serde_json::from_slice(&manifest)?)?;
        let mut files: Vec<_> = manifest.files.iter().map(|file| file.as_str().to_owned()).collect();

        if !files.iter().any(|file| file == manifest.entry.as_str()) {
            return Err(invalid("its files don't include its entry").into());
        }

        files.sort();
        let mut digest = Sha256::new();

        for file in &files {
            let content = assets.find(file).ok_or_else(|| invalid("a file in its manifest is missing"))?;
            digest.update(file);
            digest.update([0]);
            digest.update(Sha256::digest(&content));
        }

        let version = hex::encode(digest.finalize());
        let address =
            |file: &str| format!("/plugins/dashboard/extensions/{}/{version}/{file}", name.as_str());
        let listed = manifest.files.iter().map(|file| file.as_str());

        let detail = ExtensionDetail {
            name: plugin.to_owned(),
            sdk: manifest.sdk,
            entry: address(manifest.entry.as_str()),
            styles: listed.filter(|file| file.ends_with(".css")).map(address).collect(),
        };
        Ok(Self { version, detail, files, assets })
    }
}
