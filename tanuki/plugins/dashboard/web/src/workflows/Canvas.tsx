import {
  Background,
  Controls,
  Handle,
  Position,
  ReactFlow,
  applyNodeChanges,
  useReactFlow,
  ReactFlowProvider,
  Panel,
  type Edge,
  type Node,
  type NodeProps,
} from '@xyflow/react'
import { Cable, LayoutGrid, Unplug } from 'lucide-react'
import { Step, type StepProps } from './Step'
import { Button } from '../ui/Button'
import { defaultPositions } from './workflow'
import '@xyflow/react/dist/style.css'
type Card = Node<StepProps, 'step'>
const StepNode = ({ data, id }: NodeProps<Card>) => (
  <>
    {id !== 'trigger' && (
      <Handle type="target" position={Position.Left} aria-label={'Connect into ' + id} />
    )}
    <Step {...data} />
    {id !== 'output' && (
      <Handle type="source" position={Position.Right} aria-label={'Connect from ' + id} />
    )}
  </>
)
const types = { step: StepNode }
const links: Edge[] = [
  { id: 'start', source: 'trigger', target: 'agent' },
  { id: 'finish', source: 'agent', target: 'output' },
]
type Props = Omit<StepProps, 'id'> & {
  positions: number[]
  move: (positions: number[]) => void
  edges: string[]
  connect: (ids: string[]) => void
}
const Surface = ({ positions, move, edges, connect, ...props }: Props) => {
  const flow = useReactFlow<Card>()
  const nodes: Card[] = ['trigger', 'agent', 'output'].map((id, index) => ({
    id,
    type: 'step',
    position: { x: positions[index * 2] ?? 0, y: positions[index * 2 + 1] ?? 0 },
    data: { ...props, id },
    dragHandle: '.grip',
    deletable: false,
  }))
  const active = links.filter((link) => edges.includes(link.id))
  const restore = () => {
    move(defaultPositions)
    requestAnimationFrame(() => void flow.fitView({ padding: 0.1, maxZoom: 1, duration: 220 }))
  }
  return (
    <ReactFlow<Card>
      nodes={nodes}
      edges={active}
      nodeTypes={types}
      snapToGrid
      snapGrid={[20, 20]}
      fitView
      fitViewOptions={{ padding: 0.1, maxZoom: 1 }}
      minZoom={0.25}
      maxZoom={1.6}
      nodeExtent={[
        [-10000, -10000],
        [10000, 10000],
      ]}
      onNodesChange={(changes) => {
        if (changes.some((c) => c.type === 'position')) {
          move(
            applyNodeChanges(changes, nodes).flatMap((node) => [
              Math.round(node.position.x),
              Math.round(node.position.y),
            ]),
          )
        }
      }}
      onEdgeClick={(_, edge) => connect(edges.filter((id) => id !== edge.id))}
      onEdgesDelete={(removed) => connect(edges.filter((id) => !removed.some((edge) => edge.id === id)))}
      isValidConnection={(connection) =>
        links.some(
          (link) =>
            link.source === connection.source &&
            link.target === connection.target &&
            !edges.includes(link.id),
        )
      }
      onConnect={(connection) => {
        const link = links.find(
          (item) => item.source === connection.source && item.target === connection.target,
        )
        if (link && !edges.includes(link.id)) {
          connect([...edges, link.id])
        }
      }}
    >
      <Background gap={20} size={1.15} color="var(--dot)" />
      <Controls showInteractive={false} orientation="horizontal" />
      <Panel position="top-right" className="flex items-center gap-2">
        <Button variant="outline" size="sm" onClick={restore}>
          <LayoutGrid />
          Arrange
        </Button>
        <Button
          variant="outline"
          size="sm"
          onClick={() => connect(edges.length === 2 ? [] : ['start', 'finish'])}
        >
          {edges.length === 2 ? (
            <>
              <Unplug />
              Disconnect
            </>
          ) : (
            <>
              <Cable />
              Connect steps
            </>
          )}
        </Button>
      </Panel>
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
