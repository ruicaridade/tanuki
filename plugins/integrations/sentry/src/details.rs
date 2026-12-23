use std::collections::BTreeSet;

use serde::de::DeserializeOwned;

use crate::schema::{
    Breadcrumb, EventDetail, EventListItem, Exception, Frame, IssueListItem, ProjectListItem, Thread, Trace,
    WebRequest,
};
use crate::wire::{self, Values};

const EXCEPTIONS: usize = 5;
const FRAMES: usize = 30;
const BREADCRUMBS: usize = 20;
const TAGS: usize = 40;
const TEXT: usize = 2000;
const LINE: usize = 300;

impl From<wire::Project> for ProjectListItem {
    fn from(project: wire::Project) -> Self {
        Self { slug: project.slug, name: project.name, platform: project.platform }
    }
}

impl From<wire::Issue> for IssueListItem {
    fn from(issue: wire::Issue) -> Self {
        let status = match &issue.substatus {
            Some(substatus) => format!("{} ({substatus})", issue.status),
            None => issue.status,
        };

        Self {
            short_id: issue.short_id.unwrap_or_else(|| issue.id.clone()),
            id: issue.id,
            title: clip(issue.title, LINE),
            culprit: issue.culprit.map(|culprit| clip(culprit, LINE)),
            status,
            substatus: issue.substatus,
            level: issue.level,
            project: issue.project.slug,
            events: issue.count,
            users: issue.user_count,
            first_seen: issue.first_seen,
            last_seen: issue.last_seen,
            assigned_to: issue.assigned_to.and_then(describe),
            url: issue.permalink,
        }
    }
}

impl From<wire::Event> for EventListItem {
    fn from(event: wire::Event) -> Self {
        Self {
            release: tag(&event, "release"),
            environment: tag(&event, "environment"),
            event_id: event.event_id,
            occurred_at: event.date_created,
            message: Some(clip(filled(event.message).unwrap_or(event.title), LINE)),
        }
    }
}

impl From<wire::Exception> for Exception {
    fn from(exception: wire::Exception) -> Self {
        let Trace { frames, omitted_frames } = exception.stacktrace.map(Trace::from).unwrap_or_default();

        Self {
            kind: exception.kind,
            value: exception.value.map(|value| clip(value, TEXT)),
            handled: exception.mechanism.and_then(|mechanism| mechanism.handled),
            frames,
            omitted_frames,
        }
    }
}

impl From<wire::Stacktrace> for Trace {
    fn from(trace: wire::Stacktrace) -> Self {
        let total = trace.frames.len();
        let innermost = total.saturating_sub(1);
        let own = |index: &usize| *index == innermost || trace.frames[*index].in_app == Some(true);
        let mut kept: BTreeSet<_> = (0..total).rev().filter(own).take(FRAMES).collect();

        for index in (0..total).rev() {
            if kept.len() == FRAMES {
                break;
            }

            kept.insert(index);
        }

        let frames = trace.frames.into_iter().enumerate();
        Self {
            omitted_frames: total - kept.len(),
            frames: frames.filter(|(index, _)| kept.contains(index)).map(|(_, frame)| frame.into()).collect(),
        }
    }
}

impl From<wire::Frame> for Frame {
    fn from(frame: wire::Frame) -> Self {
        let in_app = frame.in_app == Some(true);
        let source = |(number, code): (i64, Option<String>)| {
            let marker = if Some(number) == frame.line_no { '>' } else { ' ' };
            clip(format!("{marker}{number:>5} {}", code.unwrap_or_default()), LINE)
        };
        let names = [frame.filename, frame.module, frame.abs_path];

        Self {
            location: names.into_iter().find_map(filled).unwrap_or_else(|| "<unknown>".to_owned()),
            function: frame.function,
            line: frame.line_no,
            in_app,
            context: if in_app { frame.context.into_iter().map(source).collect() } else { Vec::new() },
        }
    }
}

impl From<wire::Breadcrumb> for Breadcrumb {
    fn from(crumb: wire::Breadcrumb) -> Self {
        Self {
            timestamp: crumb.timestamp,
            category: crumb.category,
            level: crumb.level,
            message: crumb.message.map(|message| clip(message, LINE)),
            data: crumb.data.map(|data| clip(data.to_string(), LINE)),
        }
    }
}

pub fn event_detail(event: wire::Event, project: &str) -> EventDetail {
    let exceptions: Vec<Exception> = last(values::<wire::Exception>(&event, "exception"), EXCEPTIONS);
    let breadcrumbs = values::<wire::Breadcrumb>(&event, "breadcrumbs");
    let traced = exceptions.iter().any(|exception| !exception.frames.is_empty());
    let request = entries::<wire::WebRequest>(&event, "request").next();
    let messages =
        entries::<wire::Message>(&event, "message").flat_map(|entry| [entry.formatted, entry.message]);
    let message = [event.message.clone()].into_iter().chain(messages).find_map(filled);
    let release = event.release.as_ref().map(|release| release.version.clone());
    let tags = event.tags.iter().take(TAGS);

    EventDetail {
        environment: tag(&event, "environment"),
        release: release.or_else(|| tag(&event, "release")),
        tags: tags.map(|tag| (tag.key.clone(), clip(tag.value.clone().unwrap_or_default(), LINE))).collect(),
        thread: if traced { None } else { telling_thread(values(&event, "threads")) },
        request: request.map(|request| WebRequest {
            method: request.method,
            url: request.url.map(|url| clip(url, LINE)),
        }),
        message: message.map(|message| clip(message, TEXT)),
        event_id: event.event_id,
        issue_id: event.group_id,
        project: project.to_owned(),
        title: clip(event.title, LINE),
        platform: event.platform,
        occurred_at: event.date_created,
        exceptions,
        omitted_breadcrumbs: breadcrumbs.len().saturating_sub(BREADCRUMBS),
        breadcrumbs: last(breadcrumbs, BREADCRUMBS),
    }
}

fn telling_thread(mut threads: Vec<wire::Thread>) -> Option<Thread> {
    threads.retain(|thread| thread.stacktrace.is_some());
    threads.sort_by_key(|thread| (thread.crashed != Some(true), thread.current != Some(true)));

    let thread = threads.into_iter().next()?;
    let Trace { frames, omitted_frames } = thread.stacktrace?.into();
    Some(Thread { name: thread.name, frames, omitted_frames })
}

fn entries<'a, T: DeserializeOwned>(event: &'a wire::Event, kind: &'a str) -> impl Iterator<Item = T> + 'a {
    let entries = event.entries.iter().filter(move |entry| entry.kind == kind);
    entries.filter_map(|entry| T::deserialize(&entry.data).ok())
}

fn values<T: DeserializeOwned>(event: &wire::Event, kind: &str) -> Vec<T> {
    entries::<Values<T>>(event, kind).flat_map(|entry| entry.values).collect()
}

fn last<S, T: From<S>>(values: Vec<S>, limit: usize) -> Vec<T> {
    let omitted = values.len().saturating_sub(limit);
    values.into_iter().skip(omitted).map(T::from).collect()
}

fn tag(event: &wire::Event, key: &str) -> Option<String> {
    let tag = event.tags.iter().rev().find(|tag| tag.key == key)?;
    Some(clip(tag.value.clone().unwrap_or_default(), LINE))
}

fn describe(actor: wire::Actor) -> Option<String> {
    let label = [actor.name, actor.email, actor.id].into_iter().find_map(filled)?;

    match actor.kind {
        Some(kind) => Some(format!("{kind}: {label}")),
        None => Some(label),
    }
}

fn filled(text: Option<String>) -> Option<String> {
    text.filter(|text| !text.is_empty())
}

fn clip(text: String, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some(_) => text.chars().take(limit - 1).chain(['…']).collect(),
        None => text,
    }
}
