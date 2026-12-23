BEGIN;

CREATE TEMPORARY TABLE python_runs ON COMMIT DROP AS
SELECT
    run.workflow_uuid,
    run.name,
    run.queue_name,
    run.queue_partition_key,
    run.priority,
    run.created_at,
    CASE run.status WHEN 'DELAYED' THEN run.delay_until_epoch_ms END AS due,
    substring(
        encode(decode(coalesce(input.inputs, run.inputs), 'base64'), 'escape')
        FROM '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'
    ) AS event_id,
    substring(run.workflow_uuid FROM position(':' IN run.workflow_uuid) + 1) AS hook
FROM dbos.workflow_status AS run
LEFT JOIN dbos.workflow_input AS input USING (workflow_uuid)
WHERE run.name = 'tanuki.react.v2'
    AND run.serialization = 'py_pickle'
    AND run.status IN ('PENDING', 'ENQUEUED', 'DELAYED', 'SUSPENDED');

DELETE FROM dbos.operation_outputs WHERE workflow_uuid IN (SELECT workflow_uuid FROM python_runs);
DELETE FROM dbos.workflow_input WHERE workflow_uuid IN (SELECT workflow_uuid FROM python_runs);
DELETE FROM dbos.workflow_status WHERE workflow_uuid IN (SELECT workflow_uuid FROM python_runs);

SELECT dbos.enqueue_workflow(
    workflow_name => name,
    queue_name => queue_name,
    workflow_id => workflow_uuid,
    positional_args => ARRAY[to_json(event_id), to_json(hook)],
    queue_partition_key => queue_partition_key,
    priority => priority,
    delay_until_epoch_ms => due,
    application_name => 'tanuki'
)
FROM (SELECT * FROM python_runs ORDER BY created_at, workflow_uuid) AS ordered;

COMMIT;
