import { createSignal, onMount, onCleanup, For, Show, createEffect } from 'solid-js';
import * as d3 from 'd3-force';

// Node and Edge Type Definitions
interface NodeItem extends d3.SimulationNodeDatum {
  id: string;
  name: string;
  ext: string;
  tags: string[];
  color: string;
}

interface EdgeItem extends d3.SimulationLinkDatum<NodeItem> {
  source: string | NodeItem;
  target: string | NodeItem;
  value: number;
}

interface GraphData {
  nodes: NodeItem[];
  edges: EdgeItem[];
}

interface NexusViewProps {
  activeIds: () => Set<string>; // ID list from parent search results for highlighting
  searchQuery: () => string;     // Raw search text to check if search mode is active
  onSelectImage: (id: string) => void;
}

// Generate highly consistent, aesthetically pleasing, and stable neon colors for images based on their IDs
function getHSLColor(id: string): string {
  let hash = 0;
  for (let i = 0; i < id.length; i++) {
    hash = id.charCodeAt(i) + ((hash << 5) - hash);
  }
  const hue = Math.abs(hash % 360);
  return `hsl(${hue}, 85%, 65%)`;
}

export default function NexusView(props: NexusViewProps) {
  const [nodes, setNodes] = createSignal<NodeItem[]>([]);
  const [edges, setEdges] = createSignal<EdgeItem[]>([]);
  const [loading, setLoading] = createSignal(true);
  
  // Canvas State: Scale (Zoom) & Pan Offset
  const [scale, setScale] = createSignal(1.0);
  const [pan, setPan] = createSignal({ x: 0, y: 0 });
  
  // Direct DOM Penetration Reference Containers
  let canvasRef: HTMLDivElement | undefined;
  let nodeRefs: { [id: string]: HTMLDivElement | null } = {};
  let edgeRefs: { [key: string]: SVGLineElement | null } = {};
  
  // Canvas Panning State Variables (Pointer Level)
  let isDraggingCanvas = false;
  let dragStart = { x: 0, y: 0 };
  let panStart = { x: 0, y: 0 };
  
  // D3 Physics Simulation Instance
  let simulation: d3.Simulation<NodeItem, EdgeItem> | undefined;
  
  // Dragging individual node state
  let draggedNode: NodeItem | null = null;

  // Fetch Graph Data from Backend
  onMount(async () => {
    try {
      const res = await fetch('http://localhost:4188/api/graph');
      const data: GraphData = await res.json();
      
      // Inject stable aesthetic HSL color into each node
      const enrichedNodes = data.nodes.map(n => ({
        ...n,
        color: getHSLColor(n.id)
      }));
      
      setNodes(enrichedNodes);
      setEdges(data.edges);
      
      // Initialize the physical model once nodes are fetched
      initSimulation(enrichedNodes, data.edges);
    } catch (e) {
      console.error("Failed to load graph data", e);
    } finally {
      setLoading(false);
    }
  });

  onCleanup(() => {
    if (simulation) simulation.stop();
  });

  // Initialize D3-force physical system
  const initSimulation = (nodesData: NodeItem[], edgesData: EdgeItem[]) => {
    simulation = d3.forceSimulation<NodeItem, EdgeItem>(nodesData)
      .force("link", d3.forceLink<NodeItem, EdgeItem>(edgesData)
        .id(d => d.id)
        .distance(d => {
          // Edges are generated with similarity weights. Higher similarity = closer spacing
          const val = typeof d.value === 'number' ? d.value : 0.5;
          return 150 + (1 - val) * 200; 
        })
        .strength(d => {
          const val = typeof d.value === 'number' ? d.value : 0.5;
          return val * 0.8;
        })
      )
      .force("charge", d3.forceManyBody().strength(-350)) // Strong mutual repulsion to disperse
      .force("center", d3.forceCenter(0, 0).strength(0.05)) // Soft central gravitational pull
      .force("collision", d3.forceCollide<NodeItem>().radius(() => scale() >= 0.4 ? 120 : 25).strength(0.8)); // Hard collision bodies

    // Direct DOM Penetration on Simulation Tick!
    // We update native properties bypassing SolidJS reactivity for extreme 60FPS lock
    simulation.on("tick", () => {
      // 1. Move Node elements
      for (const node of nodesData) {
        const el = nodeRefs[node.id];
        if (el && node.x !== undefined && node.y !== undefined) {
          // translate3d forces GPU hardware acceleration layer
          el.style.transform = `translate3d(${node.x}px, ${node.y}px, 0)`;
        }
      }
      
      // 2. Draw SVG Connections
      for (const edge of edgesData) {
        const sourceNode = typeof edge.source === 'object' ? edge.source : null;
        const targetNode = typeof edge.target === 'object' ? edge.target : null;
        
        if (sourceNode && targetNode && 
            sourceNode.x !== undefined && sourceNode.y !== undefined && 
            targetNode.x !== undefined && targetNode.y !== undefined) {
          const lineKey = `${sourceNode.id}-${targetNode.id}`;
          const el = edgeRefs[lineKey];
          if (el) {
            el.setAttribute("x1", sourceNode.x.toString());
            el.setAttribute("y1", sourceNode.y.toString());
            el.setAttribute("x2", targetNode.x.toString());
            el.setAttribute("y2", targetNode.y.toString());
          }
        }
      }
    });
  };

  // Re-adjust collision boundaries when user switches zoom scale (Semantic Collision Resize)
  createEffect(() => {
    if (!simulation) return;
    const currentScale = scale();
    const collisionForce = simulation.force("collision") as d3.ForceCollide<NodeItem>;
    if (collisionForce) {
      collisionForce.radius(() => currentScale >= 0.4 ? 120 : 25);
      simulation.alpha(0.3).restart(); // Trigger soft cooldown re-settling
    }
  });

  // Infinite Canvas Drag Panning
  const handleCanvasPointerDown = (e: PointerEvent) => {
    // Only drag with left click on background
    if (e.button !== 0 || (e.target as HTMLElement) !== canvasRef) return;
    isDraggingCanvas = true;
    dragStart = { x: e.clientX, y: e.clientY };
    panStart = { ...pan() };
    canvasRef.setPointerCapture(e.pointerId);
  };

  const handleCanvasPointerMove = (e: PointerEvent) => {
    if (!isDraggingCanvas) return;
    const dx = e.clientX - dragStart.x;
    const dy = e.clientY - dragStart.y;
    setPan({
      x: panStart.x + dx,
      y: panStart.y + dy
    });
  };

  const handleCanvasPointerUp = (e: PointerEvent) => {
    if (!isDraggingCanvas) return;
    isDraggingCanvas = false;
    if (canvasRef) canvasRef.releasePointerCapture(e.pointerId);
  };

  // CAD-style Pin-point Centered Zoom Mechanics
  const handleWheel = (e: WheelEvent) => {
    e.preventDefault();
    if (!canvasRef) return;
    
    // Position of the mouse pointer relative to the viewport container
    const rect = canvasRef.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    
    const zoomFactor = 1.15;
    const direction = e.deltaY < 0 ? 1 : -1;
    const currentScale = scale();
    
    let newScale = currentScale * (direction > 0 ? zoomFactor : 1 / zoomFactor);
    // Limit bounds: 0.08x to 3.0x
    newScale = Math.min(Math.max(newScale, 0.08), 3.0);
    
    const currentPan = pan();
    const dx = mx - currentPan.x;
    const dy = my - currentPan.y;
    
    const nextPan = {
      x: mx - dx * (newScale / currentScale),
      y: my - dy * (newScale / currentScale)
    };
    
    setPan(nextPan);
    setScale(newScale);
  };

  // Physical Node Dragging Event Handlers
  const handleNodeDragStart = (e: PointerEvent, node: NodeItem) => {
    e.stopPropagation();
    if (!simulation) return;
    
    draggedNode = node;
    node.fx = node.x;
    node.fy = node.y;
    
    // Restart simulation with target temperature to keep physics alive while dragging
    simulation.alphaTarget(0.3).restart();
    
    const targetEl = e.currentTarget as HTMLElement;
    targetEl.setPointerCapture(e.pointerId);
  };

  const handleNodeDragMove = (e: PointerEvent) => {
    if (!draggedNode || !simulation) return;
    e.stopPropagation();
    
    // Translate screenspace delta to dynamic scale delta
    const currentScale = scale();
    draggedNode.fx = (draggedNode.fx || 0) + e.movementX / currentScale;
    draggedNode.fy = (draggedNode.fy || 0) + e.movementY / currentScale;
  };

  const handleNodeDragEnd = (e: PointerEvent) => {
    if (!draggedNode || !simulation) return;
    e.stopPropagation();
    
    draggedNode.fx = null;
    draggedNode.fy = null;
    draggedNode = null;
    
    // Cooldown the physical engine gracefully
    simulation.alphaTarget(0);
    
    const targetEl = e.currentTarget as HTMLElement;
    targetEl.releasePointerCapture(e.pointerId);
  };

  const handleNodeClick = (node: NodeItem) => {
    props.onSelectImage(node.id);
  };

  // Helper properties for checking search/highlight states
  const isSearchActive = () => props.searchQuery().length > 0;
  const isHighlighted = (id: string) => props.activeIds().has(id);

  return (
    <div 
      ref={canvasRef}
      class="flex-1 w-full h-full relative overflow-hidden select-none bg-[#090b11] cursor-grab active:cursor-grabbing"
      onPointerDown={handleCanvasPointerDown}
      onPointerMove={handleCanvasPointerMove}
      onPointerUp={handleCanvasPointerUp}
      onWheel={handleWheel}
    >
      {/* Loading Overlay */}
      <Show when={loading()}>
        <div class="absolute inset-0 bg-[#090b11]/80 backdrop-blur-sm z-50 flex items-center justify-center flex-col gap-4">
          <div class="w-12 h-12 rounded-full border-t-2 border-b-2 border-purple-500 animate-spin"></div>
          <span class="text-sm font-mono text-purple-400">Harmonizing Semantic Space...</span>
        </div>
      </Show>

      {/* Futuristic Space Background Elements */}
      <div class="absolute inset-0 bg-[radial-gradient(ellipse_80%_80%_at_50%_-20%,rgba(120,119,198,0.15),rgba(255,255,255,0))] pointer-events-none" />
      <div 
        class="absolute inset-0 pointer-events-none opacity-20 bg-[linear-gradient(rgba(18,16,16,0)_50%,rgba(0,0,0,0.25)_50%),linear-gradient(90deg,rgba(255,0,0,0.06),rgba(0,255,0,0.02),rgba(0,0,255,0.06))]" 
        style={{ "background-size": "100% 4px, 6px 100%" }}
      />

      {/* Infinite Canvas Group */}
      <div 
        class="absolute origin-top-left"
        style={{
          transform: `translate3d(${pan().x}px, ${pan().y}px, 0) scale(${scale()})`,
          width: '0px',
          height: '0px'
        }}
      >
        {/* SVG Connection Lines Overlay */}
        <svg class="absolute inset-0 pointer-events-none overflow-visible w-0 h-0">
          <defs>
            <filter id="glow" x="-20%" y="-20%" width="140%" height="140%">
              <feGaussianBlur stdDeviation="3" result="blur" />
              <feComposite in="SourceGraphic" in2="blur" operator="over" />
            </filter>
          </defs>
          <For each={edges()}>
            {(edge) => {
              const sourceId = typeof edge.source === 'object' ? edge.source.id : edge.source;
              const targetId = typeof edge.target === 'object' ? edge.target.id : edge.target;
              const lineKey = `${sourceId}-${targetId}`;
              
              // Edge visibility & color computed from highlight states
              const isEdgeHighlighted = () => !isSearchActive() || (isHighlighted(sourceId) && isHighlighted(targetId));
              const edgeOpacity = () => isEdgeHighlighted() ? 0.35 : 0.05;
              const edgeColor = () => isEdgeHighlighted() ? 'stroke-purple-500/50' : 'stroke-gray-800';

              return (
                <line
                  ref={(el) => { edgeRefs[lineKey] = el; }}
                  class={`stroke-2 transition-all duration-500 ease-out ${edgeColor()}`}
                  style={{
                    opacity: edgeOpacity(),
                    filter: isEdgeHighlighted() ? 'url(#glow)' : 'none'
                  }}
                />
              );
            }}
          </For>
        </svg>

        {/* Floating Semantic Nodes Layer */}
        <For each={nodes()}>
          {(item) => {
            // Compute item state classes
            const isMatch = () => !isSearchActive() || isHighlighted(item.id);
            const opacityClass = () => isMatch() ? 'opacity-100 scale-100 z-10' : 'opacity-15 scale-90 blur-[0.5px] grayscale pointer-events-none z-0';
            const shadowColor = () => item.color;
            
            return (
              <div 
                ref={(el) => { nodeRefs[item.id] = el; }}
                class={`absolute pointer-events-auto transition-all duration-500 ease-out flex items-center justify-center ${opacityClass()}`}
                style={{
                  width: scale() >= 0.4 ? '180px' : '16px',
                  height: scale() >= 0.4 ? '130px' : '16px',
                  "margin-left": scale() >= 0.4 ? '-90px' : '-8px',
                  "margin-top": scale() >= 0.4 ? '-65px' : '-8px',
                  // Highlight card borders when match state found
                  filter: isSearchActive() && isMatch() ? `drop-shadow(0 0 16px ${shadowColor()})` : 'none'
                }}
              >
                {/* SEMANTIC ZOOM: Level 1 - Neon Micro Star (Macro View) */}
                <Show when={scale() >= 0.4} fallback={
                  <div 
                    class="w-full h-full rounded-full transition-transform duration-300 hover:scale-150 cursor-pointer border border-white/20 relative group"
                    style={{
                      "background-color": item.color,
                      "box-shadow": `0 0 14px 5px ${item.color}`
                    }}
                    onPointerDown={(e) => handleNodeDragStart(e, item)}
                    onPointerMove={handleNodeDragMove}
                    onPointerUp={handleNodeDragEnd}
                    onClick={() => handleNodeClick(item)}
                  >
                    {/* Hover text indicator */}
                    <div class="absolute bottom-6 left-1/2 -translate-x-1/2 bg-gray-900/90 text-[10px] text-white px-2 py-0.5 rounded border border-gray-700 pointer-events-none opacity-0 group-hover:opacity-100 transition-opacity duration-200 whitespace-nowrap backdrop-blur-sm z-30 font-sans">
                      {item.name}
                    </div>
                  </div>
                }>
                  {/* SEMANTIC ZOOM: Level 2 - High Fidelity Glass Card (Micro View) */}
                  <div 
                    class="w-full h-full bg-gray-900/80 backdrop-blur-md rounded-xl border border-gray-800 flex flex-col p-2 select-none group hover:border-purple-500/50 hover:shadow-lg hover:shadow-purple-500/10 transition-all duration-300 cursor-grab active:cursor-grabbing relative overflow-hidden"
                    onPointerDown={(e) => handleNodeDragStart(e, item)}
                    onPointerMove={handleNodeDragMove}
                    onPointerUp={handleNodeDragEnd}
                    onClick={() => handleNodeClick(item)}
                    style={{
                      "border-color": isSearchActive() && isMatch() ? `${item.color}50` : 'rgba(31, 41, 55, 0.5)'
                    }}
                  >
                    {/* Thumbnail */}
                    <div class="w-full h-20 bg-gray-950/50 rounded-lg relative overflow-hidden flex-shrink-0">
                      <img 
                        src={`http://localhost:4188/thumb/${item.id}`} 
                        alt={item.name}
                        class="w-full h-full object-cover group-hover:scale-105 transition-transform duration-300 pointer-events-none"
                        loading="lazy"
                        onError={(e) => { e.currentTarget.style.display = 'none'; }}
                      />
                      <div class="absolute inset-0 bg-gradient-to-t from-gray-900 via-transparent opacity-60"></div>
                      <span 
                        class="absolute top-1.5 right-1.5 w-2 h-2 rounded-full border border-white/20"
                        style={{
                          "background-color": item.color,
                          "box-shadow": `0 0 6px 2px ${item.color}`
                        }}
                      />
                    </div>
                    
                    {/* Info */}
                    <div class="mt-1 flex-1 flex flex-col justify-between overflow-hidden">
                      <h3 class="text-[11px] font-medium text-gray-200 truncate group-hover:text-purple-300 transition-colors" title={item.name}>
                        {item.name}
                      </h3>
                      {/* Sub-tags */}
                      <div class="flex gap-1 overflow-hidden pt-1 max-w-full">
                        <For each={item.tags.slice(0, 2)}>
                          {(tag) => (
                            <span class="text-[8px] px-1 py-0.2 rounded bg-gray-800 text-gray-400 truncate max-w-[70px] border border-gray-700/30">
                              {tag}
                            </span>
                          )}
                        </For>
                        <Show when={item.tags.length > 2}>
                          <span class="text-[8px] px-1 py-0.2 rounded bg-gray-800/50 text-gray-500 border border-gray-700/20">
                            +{item.tags.length - 2}
                          </span>
                        </Show>
                      </div>
                    </div>
                  </div>
                </Show>
              </div>
            );
          }}
        </For>
      </div>

      {/* Floating Canvas UI Controls overlay */}
      <div class="absolute bottom-6 right-6 flex items-center gap-2 bg-gray-900/80 backdrop-blur-md border border-gray-800 p-1.5 rounded-lg text-[10px] font-mono text-gray-400 z-40 select-none shadow-xl">
        <button 
          class="px-2 py-1 bg-gray-800 hover:bg-gray-700 text-gray-200 rounded border border-gray-700 transition-colors"
          onClick={() => { setScale(1.0); setPan({ x: canvasRef ? canvasRef.clientWidth / 2 : 0, y: canvasRef ? canvasRef.clientHeight / 2 : 0 }); }}
        >
          Reset Space
        </button>
        <span class="px-1">Zoom: {Math.round(scale() * 100)}%</span>
      </div>

      <div class="absolute bottom-6 left-6 flex flex-col gap-1 pointer-events-none z-40">
        <span class="text-[10px] font-mono text-gray-500 bg-gray-900/60 backdrop-blur-sm px-2 py-1 rounded border border-gray-800/40">
          🌌 Canvas View: Hold Left Mouse to Pan | Wheel to Semantic Zoom | Drag nodes to distort
        </span>
      </div>
    </div>
  );
}
