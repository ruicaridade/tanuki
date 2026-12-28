use std::num::NonZeroUsize;
use std::thread::{self, available_parallelism};

use xshell::{Shell, cmd};

use crate::errors::{Error, Result, fail};

const CHART: &str = "deploy/helm/tanuki";
const PEERS: &str = r#"networkPolicy.from=[{"podSelector":{"matchLabels":{"app":"ingress"}}}]"#;
const WORKER: &str = r#"workers=[{"name":"one","image":"worker:1","provider":"example","url":"https://core.example","secretName":"one","models":["model"]}]"#;
const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";
const COMPUTERS: &[&str] = &["--namespace", "bots", "--show-only", "templates/computers.yaml"];
const OWN: &str = "image.tag=0.2.0-0123456789ab";

enum Outcome {
    Contains,
    Lacks,
    Refuses,
}

struct Expectation {
    outcome: Outcome,
    text: String,
    arguments: Vec<String>,
}

#[derive(Default)]
struct Expectations(Vec<Expectation>);

impl Expectations {
    fn contains(&mut self, text: &str, arguments: &[&[&str]]) {
        self.add(Outcome::Contains, text, arguments);
    }

    fn lacks(&mut self, text: &str, arguments: &[&[&str]]) {
        self.add(Outcome::Lacks, text, arguments);
    }

    fn refuses(&mut self, text: &str, arguments: &[&[&str]]) {
        self.add(Outcome::Refuses, text, arguments);
    }

    fn add(&mut self, outcome: Outcome, text: &str, arguments: &[&[&str]]) {
        let arguments = arguments.concat().into_iter().map(str::to_owned).collect();
        self.0.push(Expectation { outcome, text: text.to_owned(), arguments });
    }
}

impl Expectation {
    fn check(&self, shell: &Shell) -> Result {
        let Self { outcome, text, arguments } = self;
        let output =
            cmd!(shell, "helm template release {CHART} {arguments...}").quiet().ignore_status().output()?;
        let rendered = String::from_utf8_lossy(&output.stdout);
        let problems = String::from_utf8_lossy(&output.stderr);

        match (outcome, output.status.success()) {
            (Outcome::Refuses, false) if problems.contains(text) => Ok(()),
            (Outcome::Contains, true) if rendered.contains(text) => Ok(()),
            (Outcome::Lacks, true) if !rendered.contains(text) => Ok(()),
            (Outcome::Refuses, true) => fail(format!("the chart should refuse: {text}")),
            (Outcome::Contains, true) => fail(format!("the chart should render: {text}")),
            (Outcome::Lacks, true) => fail(format!("the chart shouldn't render: {text}")),
            (_, false) => fail(problems),
        }
    }
}

pub fn check(shell: &Shell) -> Result {
    cmd!(shell, "helm lint --strict --quiet {CHART}").run()?;

    let mut expected = Expectations::default();
    expect_addresses(&mut expected);
    expect_network_policies(&mut expected);
    expect_secrets_and_ports(&mut expected);
    expect_workers(&mut expected);
    expect_computers(&mut expected);
    expect_own_images(&mut expected);
    expect_folder(&mut expected);

    let expected = expected.0;
    let share = expected.len().div_ceil(available_parallelism().map_or(1, NonZeroUsize::get));
    let failures: Vec<Error> = thread::scope(|scope| {
        let threads: Vec<_> = expected
            .chunks(share)
            .map(|expected| {
                let shell = shell.clone();
                scope.spawn(move || {
                    expected.iter().filter_map(|expected| expected.check(&shell).err()).collect::<Vec<_>>()
                })
            })
            .collect();
        threads.into_iter().flat_map(|thread| thread.join().expect("a check doesn't panic")).collect()
    });

    if !failures.is_empty() {
        let failures: Vec<_> = failures.iter().map(Error::to_string).collect();
        return fail(failures.join("\n"));
    }

    println!("The chart meets {} expectations.", expected.len());
    Ok(())
}

fn expect_addresses(expected: &mut Expectations) {
    expected.refuses("needs networkPolicy.from", &[&["--set", "networkPolicy.enabled=true"]]);
    expected.refuses("needs ingress.host or publicUrl", &[&["--set", "ingress.enabled=true"]]);
    expected.refuses("an image digest must look like", &[&["--set", "image.digest=latest"]]);
    expected.contains(
        r#"host: "bots.example""#,
        &[&["--set", "ingress.enabled=true,publicUrl=https://bots.example:8443/path"]],
    );
    expected.contains(&format!("tanuki:0.1.0@{DIGEST}"), &[&["--set", &format!("image.digest={DIGEST}")]]);
}

fn expect_network_policies(expected: &mut Expectations) {
    let policies: &[&str] = &[
        "--set",
        "networkPolicy.enabled=true",
        "--set-json",
        PEERS,
        "--set-json",
        WORKER,
        "--show-only",
        "templates/networkpolicy.yaml",
    ];
    expected.contains("policyTypes: [Ingress, Egress]", &[policies]);
    expected.contains("- 169.254.0.0/16", &[policies]);
    expected.contains(
        "cidr: 10.1.2.3/32",
        &[
            policies,
            &["--set-json", r#"networkPolicy.workerEgress=[{"to":[{"ipBlock":{"cidr":"10.1.2.3/32"}}]}]"#],
        ],
    );
    expected.contains("cidr: 0.0.0.0/0", &[policies]);
    expected.contains(
        r#"- "2001:db8::/32""#,
        &[
            policies,
            &["--set-json", r#"networkPolicy.workerEgressExcept=["203.0.113.0/24","2001:db8::/32"]"#],
        ],
    );
}

fn expect_secrets_and_ports(expected: &mut Expectations) {
    let theirs = "existingSecret=mine,postgresql.existingSecret=theirs";
    let others = "computers.adapter.existingSecret=ours,pluginHost.existingSecret=hosts";
    expected.lacks("kind: Secret", &[&["--set", theirs, "--set", others]]);
    expected.contains("name: mine", &[&["--set", theirs]]);
    expected.contains("name: theirs", &[&["--set", theirs]]);
    expected.lacks("port: 7435", &[&["--show-only", "templates/service.yaml"]]);
    expected.contains("containerPort: 7435", &[&["--show-only", "templates/deployment.yaml"]]);
}

fn expect_workers(expected: &mut Expectations) {
    let workers: &[&str] = &["--show-only", "templates/workers.yaml", "--set-json", WORKER];
    expected.contains(r#"command: ["tanuki-worker"]"#, &[workers]);
    expected.contains(r#"command: ["my-worker"]"#, &[workers, &["--set", "workers[0].command={my-worker}"]]);
    expected.contains(r#"image: "worker:1""#, &[workers]);
    let default_image: &[&str] = &[
        "--show-only",
        "templates/workers.yaml",
        "--set-json",
        &WORKER.replace(r#""image":"worker:1","#, ""),
    ];
    expected.contains(r#"image: "ghcr.io/ruicaridade/tanuki-worker:0.1.0""#, &[default_image]);
    expected.contains(
        r#"image: "ghcr.io/ruicaridade/tanuki-worker:2""#,
        &[default_image, &["--set-string", "image.tag=2"]],
    );
    expected.contains(
        r#"image: "ghcr.io/ruicaridade/tanuki-worker:3""#,
        &[default_image, &["--set-string", "image.tag=2,workerImage.tag=3"]],
    );
    expected.contains(
        &format!("tanuki-worker:0.1.0@{DIGEST}"),
        &[default_image, &["--set", &format!("workerImage.digest={DIGEST}")]],
    );
    expected.contains("name: TANUKI_WORKER_PROVIDER", &[workers]);
    expected.contains("name: TANUKI_WORKER_TURNS", &[workers, &["--set", "workers[0].turns=4"]]);
    expected.lacks("kind: PersistentVolumeClaim", &[workers]);
    expected.contains(
        "claimName: release-tanuki-worker-one",
        &[workers, &["--set", "workers[0].storage.size=1Gi"]],
    );
    expected.contains("claimName: mine", &[workers, &["--set", "workers[0].storage.existingClaim=mine"]]);
    expected.refuses(
        "can only have one replica",
        &[&["--set-json", WORKER, "--set", "workers[0].storage.size=1Gi,workers[0].replicas=2"]],
    );
    expected.contains("key: dedicated", &[workers, &["--set", "workers[0].tolerations[0].key=dedicated"]]);
    expected.contains(
        r#"value: "http://127.0.0.1:7434""#,
        &[&[
            "--set-json",
            r#"workers=[{"name":"two","provider":"example","secretName":"two","storage":{"size":"1Gi"}}]"#,
        ]],
    );
}

fn expect_computers(expected: &mut Expectations) {
    expected.refuses(
        "must differ from the release's namespace",
        &[&["--namespace", "tanuki", "--set", "computers.namespace=tanuki"]],
    );
    expected
        .refuses("workers require an HTTPS core URL", &[&["--set-json", &WORKER.replace("https:", "http:")]]);
    expected.contains("name: bots-computers", &[COMPUTERS]);
    expected.contains("kubernetes.io/metadata.name: bots", &[COMPUTERS]);
    expected.contains(
        r#"cidr: "172.20.0.10/32""#,
        &[COMPUTERS, &["--set", "computers.dnsAddresses={172.20.0.10/32}"]],
    );
    expected.lacks("kind: Namespace", &[COMPUTERS, &["--set", "computers.createNamespace=false"]]);
    expected.contains("name: TANUKI_COMPUTERS_BROWSER", &[&["--show-only", "templates/deployment.yaml"]]);
    expected.lacks("TANUKI_COMPUTERS", &[&["--set", "computers.enabled=false"]]);
    expected.lacks("serviceAccountToken", &[&["--show-only", "templates/deployment.yaml"]]);
    expected.contains("TANUKI_KUBERNETES_IMAGE", &[COMPUTERS]);
    expected.contains("app.kubernetes.io/name: tanuki-computers", &[COMPUTERS]);
    expected.refuses(
        "needs computers.adapter.existingSecret",
        &[&["--set", "computers.adapter.url=https://computers.example"]],
    );
    let elsewhere: &[&str] = &[
        "--set",
        "computers.adapter.url=https://computers.example,computers.adapter.existingSecret=elsewhere",
    ];
    expected.contains(r#"value: "https://computers.example""#, &[elsewhere]);
    expected.lacks("tanuki-kubernetes", &[elsewhere]);
}

fn expect_own_images(expected: &mut Expectations) {
    expected.contains(
        "tanuki:0.2.0-0123456789ab",
        &[&["--show-only", "templates/deployment.yaml", "--set", OWN]],
    );
    expected.contains(r#"tanuki-computer:0.2.0""#, &[COMPUTERS, &["--set", OWN]]);
    expected.contains(r#"tanuki-kubernetes:0.2.0""#, &[COMPUTERS, &["--set", OWN]]);
    expected.contains(
        "ghcr.io/ruicaridade/tanuki-plugins:0.2.0",
        &[&["--show-only", "templates/deployment.yaml", "--set", OWN]],
    );
    expected.contains("restartPolicy: Always", &[&["--show-only", "templates/deployment.yaml"]]);
    expected.contains(
        "name: hosts",
        &[&["--show-only", "templates/deployment.yaml", "--set", "pluginHost.existingSecret=hosts"]],
    );
}

fn expect_folder(expected: &mut Expectations) {
    let folder: &[&str] = &["--show-only", "templates/deployment.yaml"];
    expected.lacks("TANUKI_FOLDER", &[folder]);
    let skill: &[&str] = &[
        "--set-file",
        r#"folder.skills.release-notes.SKILL\.md=examples/folder/skills/release-notes/SKILL.md"#,
    ];
    expected.contains(r#"path: "folder/skills/release-notes/SKILL.md""#, &[folder, skill]);
    expected.contains("checksum/folder", &[folder, skill]);
    expected.contains("# Release notes", &[&["--show-only", "templates/folder.yaml"], skill]);
    expected.contains(
        "claimName: mine",
        &[folder, &["--set", "folder.volume.persistentVolumeClaim.claimName=mine"]],
    );
    let template: &[&str] = &[
        "--set-file",
        r#"folder.templates.release-writer.BOT\.md=examples/folder/templates/release-writer/BOT.md"#,
    ];
    expected.contains(r#"path: "folder/templates/release-writer/BOT.md""#, &[folder, template]);
    expected.contains("display_name: Release Writer", &[&["--show-only", "templates/folder.yaml"], template]);
    let plugin: &[&str] =
        &["--set-file", r#"folder.plugins.dice.plugin\.json=examples/folder/plugins/dice/plugin.json"#];
    expected.contains(r#"path: "folder/plugins/dice/plugin.json""#, &[folder, plugin]);
    expected.refuses("has no plugin.json", &[&["--set", r#"folder.plugins.broken.main\.py=text"#]]);
    expected.refuses("has no BOT.md", &[&["--set", r#"folder.templates.broken.notes\.md=text"#]]);
    expected.refuses("has no SKILL.md", &[&["--set", r#"folder.skills.broken.notes\.md=text"#]]);
    expected.refuses(
        "folder.volume replaces",
        &[skill, &["--set", "folder.volume.persistentVolumeClaim.claimName=mine"]],
    );
}
