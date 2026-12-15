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
} from '@xyflow/react'
import { useEffect, useLayoutEffect, useMemo, memo } from 'react'
import { Step, type StepProps } from './Step'
import { canConnect, hasResult, toggleInput } from './graph'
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
type Props = Omit<StepProps, 'step'> & { revision: number }
const Surface = (props: Props) => {
  const { draft, update, revision } = props
  const { fitView, setNodes } = useReactFlow<Card>()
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
        data: { ...props, step },
        dragHandle: '.grip',
        deletable: false,
      })),
    [props],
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
      : step.inputs.map((source) => ({ source, target: step.id, id: source + ':' + step.id })),
  )
  const toggle = (source: string, target: string) =>
    update({ steps: toggleInput(draft.steps, source, target) })
  return (
    <ReactFlow<Card>
      defaultNodes={nodes}
      edges={edges}
      nodeTypes={types}
      snapToGrid
      snapGrid={[20, 20]}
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
        if (moved.size) {
          update({
            steps: draft.steps.map((step) => {
              const point = moved.get(step.id)
              return point ? { ...step, x: Math.round(point.x), y: Math.round(point.y) } : step
            }),
          })
        }
      }}
      onEdgeClick={(_, edge) => toggle(edge.source, edge.target)}
      onEdgesDelete={(removed) =>
        update({
          steps: draft.steps.map((step) =>
            step.kind === 'trigger'
              ? step
              : {
                  ...step,
                  inputs: step.inputs.filter(
                    (id) => !removed.some((e) => e.source === id && e.target === step.id),
                  ),
                },
          ),
        })
      }
      isValidConnection={({ source, target }) => canConnect(draft, props.workspace, source, target)}
      onConnect={({ source, target }) => {
        if (canConnect(draft, props.workspace, source, target)) {
          toggle(source, target)
        }
      }}
    >
      <Background gap={20} size={1.15} color="var(--input)" />
      <Controls
        className="overflow-hidden rounded-lg border [&>button]:size-9"
        showInteractive={false}
        orientation="horizontal"
      />
      <Panel
        position="bottom-center"
        className="hidden rounded-full border bg-card px-4 py-2 text-xs text-muted-foreground min-[1100px]:block"
      >
        Drag headers to move · Click a line to disconnect · Drag between dots to connect
      </Panel>
    </ReactFlow>
  )
}
export const Canvas = (props: Props) => (
  <ReactFlowProvider>
    <Surface {...props} />
  </ReactFlowProvider>
)
