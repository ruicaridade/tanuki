use std::collections::{HashMap, HashSet};

use tanuki::prelude::*;
use tanuki::schema::subscription::SubscriptionOrigin;
use tanuki::schema::workflow::WorkflowResult;
use tanuki::services::{Access, Identities};

use crate::capabilities::Capabilities;
use crate::code::CodeExecutor;
use crate::errors::WorkflowError;
use crate::events::StepReady;
use crate::library::WorkflowLibrary;
use crate::schema::{
    AgentStep, ConnectionCondition, OutputDelivery, SimulationCreate, SimulationDetail, TriggerOption,
    WorkflowCreate, WorkflowGraph, WorkflowPlan, WorkflowStep,
};
use crate::simulation::simulate;
use crate::{open_scope, routing, triggers};

const MAX_EXAMPLES: usize = 8;

pub struct ValidWorkflow {
    pub agents: HashMap<Uuid, Bot>,
    pub signal: Option<TriggerOption>,
    pub simulation: Option<SimulationDetail>,
}

#[derive(Service)]
pub struct WorkflowValidator {
    events: EventSink,
    context: Dep<Context>,
    code: Dep<CodeExecutor>,
    access: Dep<dyn Access>,
    identities: Dep<dyn Identities>,
    capabilities: Dep<Capabilities>,
    library: Dep<WorkflowLibrary>,
}

impl WorkflowValidator {
    pub fn check_plan(&self, bot: &Bot, user: &User, plan: &WorkflowPlan) -> Result {
        let graph = &plan.graph;

        if graph.roots().next().is_some_and(|root| root.bot_id != bot.id) {
            return refuse("Use primary_bot_id for the first agent after the trigger.");
        }

        let triggers = self.capabilities.offered(user).triggers;
        let Some(trigger) = triggers.iter().find(|option| option.event_type == *plan.event_type) else {
            return refuse("Choose a trigger from workflow_capabilities.");
        };

        if graph.requires_owner() && !trigger.external_delivery {
            return refuse("This trigger does not support code or plugin delivery.");
        }
        if graph.reply().is_some() && !trigger.reply {
            return refuse("This trigger cannot reply where it started.");
        }

        Ok(())
    }

    pub async fn check(
        &self,
        bot: &Bot,
        user: &User,
        draft: &WorkflowCreate,
        origin: SubscriptionOrigin,
    ) -> Result<ValidWorkflow> {
        let authored = origin == SubscriptionOrigin::Bot;
        self.check_request(draft)?;

        let Some(graph) = draft.graph() else {
            self.access.require(bot, Some(user.id), BotAccessLevel::Edit).await?;
            let signal = self.find_signal(user, draft)?;
            let agents = HashMap::from([(bot.id, bot.clone())]);
            return Ok(ValidWorkflow { agents, signal, simulation: None });
        };

        let simulation = if authored { Some(check_routes(graph)?) } else { None };
        let signal = self.find_signal(user, draft)?;

        check_decisions(graph, bot.id, signal.is_some(), authored)?;
        self.check_entry(bot, draft, graph, signal.is_some())?;
        self.check_reply(draft, graph)?;

        let agents = self.find_agents(bot, user, graph).await?;
        self.check_source(bot, draft, signal.as_ref(), &agents).await?;
        self.check_code(user, graph)?;
        self.check_owner(bot, user, draft, signal.as_ref(), &agents).await?;
        self.check_outputs(bot, draft, graph).await?;

        Ok(ValidWorkflow { agents, signal, simulation })
    }

    fn check_request(&self, draft: &WorkflowCreate) -> Result {
        let requested = &draft.subscription;
        let graph = draft.graph();
        let known = self.context.registry.kind(&requested.event_type).is_some();

        let idle = requested.instruction.is_none() && !graph.is_some_and(WorkflowGraph::direct);
        let misplaced = draft.layout.destination.is_some()
            && (graph.is_some()
                || requested.delivery == TurnDelivery::Origin
                || !self.is_timer(&requested.event_type));
        let unsaveable =
            draft.draft && (graph.is_none() || !known || *requested.event_type == *StepReady::NAME);

        require(!idle && !misplaced && !unsaveable)
    }

    fn find_signal(&self, user: &User, draft: &WorkflowCreate) -> Result<Option<TriggerOption>> {
        let kind = self.context.registry.kind(&draft.subscription.event_type);
        let Some(kind) = kind.filter(|kind| !kind.is::<dyn Conversational>()) else {
            return Ok(None);
        };

        let signal = self.capabilities.signal(user, kind).filter(|_| draft.graph().is_some());
        signal.map(Some).ok_or_else(|| WorkflowError::invalid().into())
    }

    fn check_entry(&self, bot: &Bot, draft: &WorkflowCreate, graph: &WorkflowGraph, signal: bool) -> Result {
        let requested = &draft.subscription;
        let unattended = signal || self.is_timer(&requested.event_type);

        let Some(primary) = graph.roots().next() else {
            let silent = requested.instruction.is_none() && requested.delivery == TurnDelivery::None;
            return require(unattended && silent);
        };

        let notifies = graph.outputs().any(|output| output.delivery == OutputDelivery::Notification);
        let branches = graph.roots().nth(1).is_some();

        require(primary.bot_id == bot.id)?;
        require(requested.instruction.as_ref() == Some(&primary.instruction))?;
        require(unattended || (!branches && !notifies))
    }

    fn check_reply(&self, draft: &WorkflowCreate, graph: &WorkflowGraph) -> Result {
        let requested = &draft.subscription;
        let replies = graph.outputs().filter(|output| output.delivery == OutputDelivery::Origin).count();
        require(replies == usize::from(requested.delivery == TurnDelivery::Origin))?;

        let Some(reply) = graph.reply() else {
            return Ok(());
        };

        let registry = &self.context.registry;
        let plugin = registry.owner(&requested.event_type).and_then(|name| registry.find(name));
        let confirmed = plugin.and_then(|plugin| plugin.reply_channel()?.receipt()).is_some();
        let answers_primary =
            graph.roots().next().is_some_and(|root| reply.connection.inputs == [root.id.clone()]);

        require(answers_primary && (confirmed || !graph.has_children(&reply.id)))
    }

    async fn find_agents(&self, bot: &Bot, user: &User, graph: &WorkflowGraph) -> Result<HashMap<Uuid, Bot>> {
        let editable = self.library.editable(user).await?;
        require(graph.bot_ids().chain([bot.id]).all(|bot_id| editable.contains_key(&bot_id)))?;
        Ok(editable)
    }

    async fn check_source(
        &self,
        bot: &Bot,
        draft: &WorkflowCreate,
        signal: Option<&TriggerOption>,
        agents: &HashMap<Uuid, Bot>,
    ) -> Result {
        let requested = &draft.subscription;
        let bot_ids: HashSet<_> = agents.keys().copied().collect();
        require(signal.is_none_or(|signal| triggers::suits(signal, requested, &bot_ids)))?;

        let observed = (draft.draft && self.is_timer(&requested.event_type))
            || signal.is_some_and(|signal| signal.requires_connection);
        let observer = self.context.registry.observer(&requested.event_type).filter(|_| observed);

        if let Some(observer) = observer {
            let scope = open_scope(&self.context, &self.events);

            if let Some(reason) = observer.refuses(&scope, bot, requested).await? {
                return refuse(reason);
            }
        }

        Ok(())
    }

    fn check_code(&self, user: &User, graph: &WorkflowGraph) -> Result {
        let mut steps = graph.code_steps().peekable();
        let permitted = steps.peek().is_none() || self.identities.is_admin(user);
        require(permitted && steps.all(|step| self.code.supports(step)))
    }

    async fn check_owner(
        &self,
        bot: &Bot,
        user: &User,
        draft: &WorkflowCreate,
        signal: Option<&TriggerOption>,
        agents: &HashMap<Uuid, Bot>,
    ) -> Result {
        let Some(graph) = draft.graph().filter(|graph| graph.requires_owner()) else {
            return Ok(());
        };

        let observer = self.context.registry.observer(&draft.subscription.event_type);
        require(observer.is_some_and(|observer| observer.supports_external_delivery()))?;
        require(signal.is_none_or(|signal| signal.external_delivery))?;

        if draft.draft {
            return Ok(());
        }

        let involved: HashSet<_> = graph.bot_ids().chain([bot.id]).collect();

        for agent in agents.values().filter(|agent| involved.contains(&agent.id)) {
            self.access.require(agent, Some(user.id), BotAccessLevel::Owner).await?;
        }

        Ok(())
    }

    async fn check_outputs(&self, bot: &Bot, draft: &WorkflowCreate, graph: &WorkflowGraph) -> Result {
        for (position, step) in (1..).zip(graph.steps()) {
            let WorkflowStep::Output(output) = step else {
                continue;
            };
            if output.delivery != OutputDelivery::Plugin {
                continue;
            }

            let plugin = self.context.registry.find(&output.plugin);
            let action = plugin.and_then(|plugin| plugin.workflow_action());
            let needs_receipt = graph.has_children(&output.id);
            let Some(action) = action.filter(|action| !needs_receipt || action.receipt().is_some()) else {
                return Err(WorkflowError::MissingDestination { position }.into());
            };

            if draft.draft {
                continue;
            }

            let title = if output.title.is_empty() { &*draft.layout.title } else { &*output.title };
            let scope = open_scope(&self.context, &self.events);

            if !action.accepts_target(&scope, bot, &output.target, title).await? {
                return Err(WorkflowError::RefusedDestination { position, bot: bot.name.clone() }.into());
            }
        }

        Ok(())
    }

    fn is_timer(&self, event_type: &str) -> bool {
        self.context.registry.kind(event_type).is_some_and(|kind| kind.is::<dyn TimedTrigger>())
    }
}

fn require(holds: bool) -> Result {
    if holds { Ok(()) } else { Err(WorkflowError::invalid().into()) }
}

fn refuse(reason: impl Into<String>) -> Result {
    Err(WorkflowError::because(reason).into())
}

fn check_routes(graph: &WorkflowGraph) -> Result<SimulationDetail> {
    let simulation = simulate(&SimulationCreate { graph: graph.clone(), cases: Vec::new() });

    if !simulation.errors.is_empty() {
        return Err(WorkflowError::because(simulation.errors.join(" ")).into());
    }

    Ok(simulation)
}

fn check_decisions(graph: &WorkflowGraph, bot_id: Uuid, signal: bool, authored: bool) -> Result {
    if graph.examples().count() > MAX_EXAMPLES {
        return refuse("Use up to eight decision examples in total.");
    }

    for agent in graph.agents() {
        let first = graph.is_root(&agent.id);

        if !agent.examples.is_empty() {
            if agent.bot_id != bot_id || (first && !signal) {
                return refuse("Use event or downstream decisions by the primary bot.");
            }

            check_examples(graph, agent)?;
        } else if authored && signal && first && conditions_after(graph, agent).next().is_some() {
            return refuse("Include input and expected examples for both branches.");
        }
    }

    Ok(())
}

fn check_examples(graph: &WorkflowGraph, agent: &AgentStep) -> Result {
    let inputs: HashSet<_> = agent.examples.iter().map(|example| &*example.input).collect();

    if inputs.len() != agent.examples.len() {
        return refuse("Each decision example needs a distinct input.");
    }

    for condition in conditions_after(graph, agent) {
        let branches: HashSet<_> = agent
            .examples
            .iter()
            .map(|example| {
                let result = WorkflowResult::text(example.expected.as_str());
                routing::matches(graph, &agent.id, condition, &result)
            })
            .collect();

        if branches.len() < 2 {
            return refuse("Exercise both sides of each decision condition.");
        }
    }

    Ok(())
}

fn conditions_after<'a>(
    graph: &'a WorkflowGraph,
    agent: &'a AgentStep,
) -> impl Iterator<Item = &'a ConnectionCondition> {
    graph.children(&agent.id).filter_map(|child| child.condition(&agent.id))
}
