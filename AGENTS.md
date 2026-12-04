# Tanuki

Write no comments or docstrings anywhere, including migrations, templates and config files. Add tests only when asked.

## Python

- Keep everything async: routes, dependencies, database sessions, model runs and migrations. Never block the event loop; use an async client or library, not a sync one wrapped in a thread.
- Use full words for names and keyword arguments for every call except `self`. Separate validation, setup, work and error handling with blank lines.
- Parse data that crosses a process boundary (HTTP, WebSocket, model output, environment) into Pydantic models in `tanuki/schema`. Never use raw dicts or Any, everything must be typed.

## Layers

- Every SQLAlchemy statement lives in a function in `tanuki/queries`. Queries take the session as `db`, hold no business logic, and call only SQLAlchemy or other queries. Name them `get_` (raises when missing), `list_`, `exists_`, `create_`, `update_` or `delete_`.
- Services in `tanuki/services` hold business logic and call queries. They never build statements or import other services.
- Services are classes with constructor-injected dependencies. They inherit the Protocols in `tanuki/proto` they implement, whose methods are `@abstractmethod`. Name a Protocol for the capability its consumer needs, not for the service behind it, and inject other services as Protocols.
- Routers get services through `Depends`, annotated with the Protocol. A router may call a query directly for simple logic.
- Only routers commit, once, at the end. Queries flush after writing.

## Health probes

- `/livez` checks nothing but the process. `/readyz` checks only infrastructure the service owns, never model providers or other bots. `/startupz` also checks that the database schema matches the migration heads.

## Database

- The controller and each bot own separate databases. Controller models live in `tanuki/models/controller` and subclass `ControllerBase`; bot models live in `tanuki/models/bot` and subclass `BotBase`. Each has its own migration history.
- Relationships declare `lazy="raise"`. Queries load what the caller reads with explicit loader options.
- After changing models, generate a migration with `make migration name=<controller|bot> message="<change>"` and review it. Never edit a migration that has reached `main`; add a new one.

## Dependencies

- Add dependencies with `uv add`. Never edit `uv.lock` by hand or bypass `exclude-newer`.

## Verification

Before finishing, run `make check`.
