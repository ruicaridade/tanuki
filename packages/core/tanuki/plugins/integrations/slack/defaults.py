from tanuki.plugins.integrations.slack.events import SlackMessageReceived
from tanuki.schema.subscription import (
    SubscriptionCondition,
    SubscriptionCreate,
    SubscriptionFilter,
    SubscriptionOperator,
)

TEAM_FIELD = "team_id"
CHANNEL_FIELD = "channel_id"


def default_subscriptions(team_id: str, bot_user_id: str) -> list[SubscriptionCreate]:
    team = SubscriptionCondition(field=TEAM_FIELD, operator=SubscriptionOperator.EQUALS, value=team_id)
    from_people = SubscriptionCondition(
        field="author_is_bot", operator=SubscriptionOperator.EQUALS, value=False
    )

    return [
        SubscriptionCreate(
            event_type=SlackMessageReceived.type,
            filter=SubscriptionFilter(
                conditions=[
                    team,
                    SubscriptionCondition(
                        field="mentioned_user_ids",
                        operator=SubscriptionOperator.CONTAINS,
                        value=bot_user_id,
                    ),
                ],
            ),
        ),
        SubscriptionCreate(
            event_type=SlackMessageReceived.type,
            filter=SubscriptionFilter(
                conditions=[
                    team,
                    from_people,
                    SubscriptionCondition(
                        field="direct_to_user_id", operator=SubscriptionOperator.EQUALS, value=bot_user_id
                    ),
                ],
            ),
        ),
        SubscriptionCreate(
            event_type=SlackMessageReceived.type,
            filter=SubscriptionFilter(
                conditions=[
                    team,
                    from_people,
                    SubscriptionCondition(
                        field="is_thread_reply", operator=SubscriptionOperator.EQUALS, value=True
                    ),
                ],
                in_conversation=True,
            ),
        ),
    ]
