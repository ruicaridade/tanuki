import {
  Background,
  Controls,
  Handle,
  Position,
  ReactFlow,
  useReactFlow,
  ReactFlowProvider,
  Panel,
  type Node,
  type NodeProps,
  type XYPosition,
} from '@xyflow/react'
import { useEffect, useLayoutEffect, useMemo, memo, useState } from 'react'
import { Step, type StepProps } from './Step'
import { describeCondition, shortCondition } from './connectionLabels'
import { StepPicker } from './StepPicker'
import {
  disconnect,
  canConnect,
  hasResult,
  toggleInput,
  stepKinds,
  type Placement,
  type StepKind,
} from './graph'
import './editor.css'

const handleClassName = 'size-4 border-4 border-card bg-primary ring-2 ring-primary'
type Card = Node<StepProps, 'step'>
const StepNode = memo(
  ({ data, id }: NodeProps<Card>) => (
    <>
      {data.step.kind !== 'trigger' && (
        <Handle
          className={handleClassName}
          type="target"
          position={Position.Left}
          aria-label={'Connect into ' + id}
        />
      )}
      <Step {...data} />
      {hasResult(data.step, data.draft, data.workspace) && (
        <Handle
          className={handleClassName}
          type="source"
          position={Position.Right}
          aria-label={'Connect from ' + id}
        />
      )}
    </>
  ),
  (previous, next) => previous.data === next.data,
)
const types = { step: StepNode }
const grid = 20
const snap = (coordinate: number) =>
  Math.max(-100000, Math.min(100000, Math.round(coordinate / grid) * grid))
type Drop = { point: XYPosition; placement: Placement; kinds: StepKind[] }

type Props = Omit<StepProps, 'step'> & { revision: number }
const Surface = (props: Props) => {
  const { draft, update, revision } = props
  const { fitView, setNodes, screenToFlowPosition } = useReactFlow<Card>()
  const [drop, setDrop] = useState<Drop>()
  const [placing, setPlacing] = useState<{ id: string; before: boolean }>()
  useEffect(() => {
    if (revision) {
      const frame = requestAnimationFrame(
        () => void fitView({ padding: 0.16, maxZoom: 1, duration: 220 }),
      )
      return () => cancelAnimationFrame(frame)
    }
  }, [revision, fitView])
  const nodes = useMemo<Card[]>(
    () =>
      props.draft.steps.map((step) => ({
        id: step.id,
        type: 'step',
        position: { x: step.x, y: step.y },
        origin: placing?.id === step.id ? [placing.before ? 1 : 0, 0.5] : [0, 0],
        data: { ...props, step },
        dragHandle: '.grip',
        deletable: false,
      })),
    [props, placing],
  )
  useLayoutEffect(() => {
    setNodes((previous) => {
      const byId = new Map(previous.map((node) => [node.id, node]))
      return nodes.map((node) => ({ ...byId.get(node.id), ...node }))
    })
  }, [setNodes, nodes])
  const edges = draft.steps.flatMap((step) =>
    step.kind === 'trigger'
      ? []
      : step.inputs.map((source) => {
          const rule = step.input_conditions?.[source]
          return {
            source,
            target: step.id,
            id: source + ':' + step.id,
            ariaLabel:
              'Edit connection from step ' +
              (draft.steps.findIndex((s) => s.id === source) + 1) +
              ' to step ' +
              (draft.steps.indexOf(step) + 1) +
              (rule ? ', ' + describeCondition(rule) : ''),
            ...(rule && {
              label: shortCondition(rule),
              labelStyle: {
                fill: 'var(--foreground)',
                fontSize: 11,
                fontWeight: 500,
                pointerEvents: 'all' as const,
              },
              labelBgStyle: {
                fill: 'var(--card)',
                stroke: 'var(--border)',
                pointerEvents: 'all' as const,
              },
              labelBgBorderRadius: 8,
              style: { strokeDasharray: '5 4' },
            }),
          }
        }),
  )
  const toggle = (source: string, target: string) =>
    update({ steps: toggleInput(draft.steps, source, target) })
  return (
    <>
      <ReactFlow<Card>
        defaultNodes={nodes}
        edges={edges}
        nodeTypes={types}
        snapToGrid
        snapGrid={[grid, grid]}
        fitView
        fitViewOptions={{ padding: 0.16, maxZoom: 1 }}
        minZoom={0.05}
        maxZoom={1.6}
        nodeExtent={[
          [-100000, -100000],
          [100000, 100000],
        ]}
        onNodesChange={(changes) => {
          const moved = new Map(
            changes.flatMap((c) =>
              c.type === 'position' && !c.dragging && c.position ? [[c.id, c.position] as const] : [],
            ),
          )
          if (placing) {
            for (const change of changes) {
              if (change.type === 'dimensions' && change.id === placing.id && change.dimensions) {
                const step = draft.steps.find((step) => step.id === placing.id)
                if (step) {
                  moved.set(step.id, {
                    x: snap(step.x - (placing.before ? change.dimensions.width : 0)),
                    y: snap(step.y - change.dimensions.height / 2),
                  })
                }
                setPlacing(undefined)
              }
            }
          }
          if (moved.size) {
            update({
              steps: draft.steps.map((step) => {
                const point = moved.get(step.id)
                return point ? { ...step, x: Math.round(point.x), y: Math.round(point.y) } : step
              }),
            })
          }
        }}
        onMoveStart={() => setDrop(undefined)}
        onConnectEnd={(event, connection) => {
          if (
            props.full ||
            connection.isValid !== null ||
            !connection.fromHandle ||
            connection.toHandle
          ) {
            return
          }
          const pointer = 'changedTouches' in event ? event.changedTouches[0] : event
          if (
            !pointer ||
            !document
              .elementFromPoint(pointer.clientX, pointer.clientY)
              ?.classList.contains('react-flow__pane')
          ) {
            return
          }
          const step = draft.steps.find((step) => step.id === connection.fromNode?.id)
          if (!step) {
            return
          }
          const point = { x: pointer.clientX, y: pointer.clientY }
          const link = connection.fromHandle.type === 'source' ? { parent: step } : { child: step }
          const kinds = stepKinds(draft, props.workspace, link)
          if (kinds.length) {
            setDrop({
              point,
              kinds,
              placement: { ...link, position: screenToFlowPosition(point, { snapToGrid: false }) },
            })
          }
        }}
        onEdgeClick={(_, { source, target }) => props.editConnection({ source, target })}
        onEdgesDelete={(removed) => update({ steps: removed.reduce(disconnect, draft.steps) })}
        isValidConnection={({ source, target }) => canConnect(draft, props.workspace, source, target)}
        onConnect={({ source, target }) => {
          if (canConnect(draft, props.workspace, source, target)) {
            toggle(source, target)
          }
        }}
      >
        <Background gap={grid} size={1.15} color="var(--input)" />
        <Controls
          className="overflow-hidden rounded-lg border [&>button]:size-9"
          showInteractive={false}
          orientation="horizontal"
        />
        <Panel
          position="bottom-center"
          className="hidden rounded-full border bg-card px-4 py-2 text-xs text-muted-foreground min-[1100px]:block"
        >
          Drag between dots to connect · Drop on empty space to add a step · Click a line to edit
        </Panel>
      </ReactFlow>
      {drop && (
        <StepPicker
          point={drop.point}
          kinds={drop.kinds}
          before={!!drop.placement.child}
          close={() => setDrop(undefined)}
          choose={(kind) => {
            const id = props.add(kind, drop.placement)
            if (id) {
              setPlacing({ id, before: !!drop.placement.child })
            }
            setDrop(undefined)
          }}
        />
      )}
    </>
  )
}
export const Canvas = (props: Props) => (
  <ReactFlowProvider>
    <Surface {...props} />
  </ReactFlowProvider>
)
