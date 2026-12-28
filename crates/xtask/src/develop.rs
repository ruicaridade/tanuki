use std::env;
use std::path::Path;

use xshell::{Shell, cmd};

use crate::errors::Result;
use crate::project;

const KUBERNETES: &str = "rancher/k3s:v1.37.2-k3s1";
const PASSWORDS: &str = "go-template={{.data.passwords | base64decode}}";

pub fn develop(shell: &Shell, helm: &[String]) -> Result {
    let cluster = env::var("TANUKI_CLUSTER").unwrap_or_else(|_| "tanuki".to_owned());
    let state = project::root().join("data").join(&cluster);
    let kubeconfig = state.join("kubeconfig");
    shell.set_var("KUBECONFIG", &kubeconfig);
    create_cluster(shell, &cluster, &state, &kubeconfig)?;

    println!("Building the images. The first time takes several minutes.");
    let core = build_image(shell, &cluster, &state, "tanuki", "tanuki")?;
    let plugins = build_image(shell, &cluster, &state, "plugins", "tanuki-plugins")?;
    let worker = build_image(shell, &cluster, &state, "worker", "tanuki-worker")?;
    let computer = build_image(shell, &cluster, &state, "computer", "tanuki-computer")?;
    let adapter = build_image(shell, &cluster, &state, "kubernetes", "tanuki-kubernetes")?;
    let tags = format!(
        "image.tag={core},pluginHost.image.tag={plugins},workerImage.tag={worker},\
         computers.image.tag={computer},computers.adapter.image.tag={adapter}"
    );
    cmd!(shell, "helm upgrade --install tanuki deploy/helm/tanuki --namespace tanuki --create-namespace")
        .args(["--values", "deploy/helm/development.yaml", "--set-string", &tags])
        .args(["--wait", "--timeout", "5m"])
        .args(helm)
        .run()?;

    let passwords = cmd!(shell, "kubectl get secret tanuki-sign-in --namespace tanuki --output {PASSWORDS}")
        .quiet()
        .read()?;
    println!("\nTanuki runs on http://localhost:7434/plugins/dashboard/");
    println!("Sign in with {passwords}");
    println!("Use the cluster with: export KUBECONFIG={}", kubeconfig.display());
    println!("Delete it with: k3d cluster delete {cluster}");
    Ok(())
}

fn create_cluster(shell: &Shell, cluster: &str, state: &Path, kubeconfig: &Path) -> Result {
    shell.create_dir(state)?;
    let found = cmd!(shell, "k3d cluster get {cluster}").quiet().ignore_status().output()?;

    if !found.status.success() {
        cmd!(shell, "k3d cluster create {cluster} --image {KUBERNETES}")
            .args(["--port", "127.0.0.1:7434:7434@loadbalancer"])
            .args(["--port", "127.0.0.1:5556:5556@loadbalancer"])
            .args(["--k3s-arg", "--kubelet-arg=image-gc-high-threshold=100@server:*"])
            .args(["--kubeconfig-update-default=false", "--wait"])
            .run()?;
    }

    let credentials = cmd!(shell, "k3d kubeconfig get {cluster}").quiet().read()?;
    shell.write_file(kubeconfig, credentials)?;
    Ok(cmd!(shell, "chmod 600 {kubeconfig}").run()?)
}

fn build_image(shell: &Shell, cluster: &str, state: &Path, target: &str, name: &str) -> Result<String> {
    let identifier = state.join(format!("{name}.id"));
    let loaded = state.join(format!("{name}.loaded"));
    cmd!(shell, "docker build --quiet --target {target} --build-arg LTO=off --build-arg OPTIMIZATION=1")
        .args(["--file", "deploy/docker/Dockerfile", "--iidfile"])
        .arg(&identifier)
        .arg(".")
        .ignore_stdout()
        .run()?;

    let identifier = shell.read_file(identifier)?;
    let tag: String = identifier.trim_start_matches("sha256:").chars().take(12).collect();
    let image = format!("{name}:{tag}");
    cmd!(shell, "docker tag {identifier} {image}").run()?;

    if !shell.path_exists(&loaded) || shell.read_file(&loaded)?.trim() != image {
        cmd!(shell, "k3d image import --cluster {cluster} {image}").run()?;
        shell.write_file(&loaded, &image)?;
    }

    Ok(tag)
}
