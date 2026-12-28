CREATE TABLE plugin_listeners (
    plugin text PRIMARY KEY,
    listener_id uuid,
    held_until timestamptz,
    connected_at timestamptz,
    last_error text,
    last_error_at timestamptz
);
