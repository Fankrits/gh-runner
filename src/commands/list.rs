//! `list`: local folders, service state and what GitHub reports.

use std::collections::HashMap;

use anyhow::Result;
use serde::Serialize;

use super::{AppContext, select};
use crate::{
    cli::Selection,
    github::{GitHubClient, Scope, models::RemoteRunner},
    runner::instance::Instance,
    service,
    ui::output,
};

#[derive(Serialize)]
struct Row {
    name: String,
    target: String,
    service: &'static str,
    github: String,
    version: String,
}

pub async fn run(context: &AppContext, selection: &Selection) -> Result<()> {
    let instances = select(&context.root, selection)?;
    if instances.is_empty() && !context.json {
        println!("no runners in {}", context.root.display());
        return Ok(());
    }

    let client = context.optional_client();
    if client.is_none() {
        eprintln!("note: no GitHub token, showing local state only");
    }
    let mut remote: HashMap<String, Option<Vec<RemoteRunner>>> = HashMap::new();
    let mut versions: HashMap<(String, String), String> = HashMap::new();
    let mut rows = Vec::new();
    for instance in &instances {
        let target = instance.scope.to_string();
        let mut github = "unknown".to_owned();
        let mut version = instance.installed_version();
        if let Some(client) = &client {
            if !remote.contains_key(&target) {
                let runners = fetch(client, &instance.scope).await;
                remote.insert(target.clone(), runners);
            }
            if let Some(runners) = &remote[&target] {
                github = describe(runners, instance);
            }
            let key = (target.clone(), version.clone());
            if !versions.contains_key(&key) {
                let note = end_of_life(client, &instance.scope, &version).await;
                versions.insert(key.clone(), note);
            }
            version.push_str(&versions[&key]);
        }
        rows.push(Row {
            name: instance.name.clone(),
            target,
            service: service_state(instance).await,
            github,
            version,
        });
    }
    output::rows(
        context.json,
        ["NAME", "TARGET", "SERVICE", "GITHUB", "VERSION"],
        &rows,
        |r| {
            [
                r.name.clone(),
                r.target.clone(),
                r.service.into(),
                r.github.clone(),
                r.version.clone(),
            ]
        },
    )
}

async fn fetch(client: &GitHubClient, scope: &Scope) -> Option<Vec<RemoteRunner>> {
    client
        .runners(scope)
        .await
        .map_err(|error| eprintln!("warning: {error:#}"))
        .ok()
}

fn describe(runners: &[RemoteRunner], instance: &Instance) -> String {
    match runners.iter().find(|r| r.name == instance.name) {
        Some(r) if r.busy => "busy".into(),
        Some(r) if r.status == "online" => "idle".into(),
        Some(r) => r.status.clone(),
        None => "not registered".into(),
    }
}

async fn end_of_life(client: &GitHubClient, scope: &Scope, version: &str) -> String {
    match client.deprecation(scope, version).await {
        Ok(d) => d
            .runtime_deprecates_at
            .map(|date| format!(" (update before {})", date.get(..10).unwrap_or(&date)))
            .unwrap_or_default(),
        Err(_) => String::new(),
    }
}

async fn service_state(instance: &Instance) -> &'static str {
    if !instance.service {
        "none"
    } else if service::is_running(instance).await {
        "running"
    } else {
        "stopped"
    }
}
