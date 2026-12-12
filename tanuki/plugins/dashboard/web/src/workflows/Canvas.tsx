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
import { useEffect } from 'react'
import { Step, type StepProps } from './Step'
import { canConnect, toggleInput } from './graph'
import '@xyflow/react/dist/style.css'
type Card = Node<StepProps, 'step'>
const StepNode = ({ data, id }: NodeProps<Card>) => (
  <>
    {data.step.kind !== 'trigger' && (
      <Handle type="target" position={Position.Left} aria-label={'Connect into ' + id} />
    )}
    <Step {...data} />
    {data.step.kind !== 'output' && (
      <Handle type="source" position={Position.Right} aria-label={'Connect from ' + id} />
    )}
  </>
)
const types = { step: StepNode }
type Props = Omit<StepProps, 'step'> & { revision: number }
const Surface = ({ revision, ...props }: Props) => {
  const { draft, update } = props
  const { fitView } = useReactFlow<Card>()
  useEffect(() => {
    if (revision) {
      const frame = requestAnimationFrame(
        () => void fitView({ padding: 0.16, maxZoom: 1, duration: 220 }),
      )
      return () => cancelAnimationFrame(frame)
    }
  }, [revision, fitView])
  const nodes: Card[] = draft.steps.map((step) => ({
    id: step.id,
    type: 'step',
    position: { x: step.x, y: step.y },
    data: { ...props, step },
    dragHandle: '.grip',
    deletable: false,
  }))
  const edges = draft.steps.flatMap((step) =>
    step.kind === 'trigger'
      ? []
      : step.inputs.map((source) => ({ source, target: step.id, id: source + ':' + step.id })),
  )
  const toggle = (source: string, target: string) =>
    update({ steps: toggleInput(draft.steps, source, target) })
  return (
    <ReactFlow<Card>
      nodes={nodes}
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
            c.type === 'position' && c.position ? [[c.id, c.position] as const] : [],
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
      isValidConnection={({ source, target }) => canConnect(draft, source, target)}
      onConnect={({ source, target }) => {
        if (canConnect(draft, source, target)) {
          toggle(source, target)
        }
      }}
    >
      <Background gap={20} size={1.15} color="var(--dot)" />
      <Controls showInteractive={false} orientation="horizontal" />
      <Panel position="bottom-center" className="canvas-tip">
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
