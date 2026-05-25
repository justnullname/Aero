import { createSignal, onMount, For, Show } from 'solid-js';
import { createWindowVirtualizer } from '@tanstack/solid-virtual';
import NexusView from './components/NexusView';

// Type definitions
interface ImageItem {
  id: string;
  name: string;
  ext: string;
  tags: string[];
}

function App() {
  const [images, setImages] = createSignal<ImageItem[]>([]);
  const [loading, setLoading] = createSignal(true);
  const [search, setSearch] = createSignal('');
  const [isSemantic, setIsSemantic] = createSignal(false);
  
  // App View State: 'grid' or 'nexus'
  const [viewMode, setViewMode] = createSignal<'grid' | 'nexus'>('grid');
  // Selected Image for High Fidelity Fullscreen Preview Modal
  const [selectedImage, setSelectedImage] = createSignal<string | null>(null);

  // Compute active ID set matching current search query to highlight them in the Nexus Graph canvas
  const activeIds = () => new Set(images().map(img => img.id));

  // Fetch images from the Axum backend
  const fetchImages = async (query = '', semantic = false) => {
    setLoading(true);
    try {
      let url = 'http://localhost:4188/api/images';
      if (query) {
        url = semantic 
          ? `http://localhost:4188/api/search/semantic?q=${encodeURIComponent(query)}` 
          : `http://localhost:4188/api/images?q=${encodeURIComponent(query)}`;
      }
      const res = await fetch(url);
      const data = await res.json();
      setImages(data);
    } catch (e) {
      console.error("Failed to fetch images", e);
    } finally {
      setLoading(false);
    }
  };

  onMount(() => {
    fetchImages();

    // Setup WebSocket for CRDT real-time sync (Aero Cloud feature)
    const ws = new WebSocket('ws://localhost:4188/sync/ws');
    ws.onmessage = (_event) => {
      // Whenever backend pushes a delta update or notification, we refresh our view
      // For the MVP, we just re-fetch the list if we get any ping.
      // In a real app, we'd apply Loro CRDT deltas on the client directly.
      fetchImages(search(), isSemantic());
    };
  });

  // Setup TanStack Virtualizer for Grid Layout
  // We'll assume a fixed column count for simplicity in MVP, e.g. 5 columns
  const COLUMNS = 5;
  const virtualizer = createWindowVirtualizer({
    get count() {
      return Math.ceil(images().length / COLUMNS);
    },
    estimateSize: () => 200, // Estimated height of a row
    overscan: 5,
  });

  return (
    <div class="h-screen w-screen flex flex-col bg-gray-950 text-gray-100 font-sans overflow-hidden">
      {/* Header Area */}
      <header class="h-16 border-b border-gray-800 bg-gray-900/40 backdrop-blur-md flex items-center px-6 justify-between flex-shrink-0 z-40">
        <div class="flex items-center gap-3">
          <div class="w-8 h-8 rounded-lg bg-gradient-to-br from-purple-500 to-indigo-500 flex items-center justify-center font-bold text-white shadow-lg shadow-purple-500/25">A</div>
          <h1 class="text-xl font-semibold tracking-tight">Aero Cloud</h1>
          <span class="px-2 py-0.5 rounded-full bg-purple-500/10 border border-purple-500/20 text-purple-400 text-[10px] font-mono ml-2">NEXUS</span>
        </div>
        
        {/* Search bar */}
        <div class="relative w-[32rem] flex items-center">
          <button 
            class={`absolute left-2 z-10 p-1.5 rounded-md text-[10px] font-bold tracking-wider transition-all duration-300 ${isSemantic() ? 'bg-purple-600 text-white shadow-lg shadow-purple-500/20' : 'bg-gray-800 text-gray-400 hover:text-gray-200'}`}
            title="Toggle Semantic Search (AI)"
            onClick={() => {
              setIsSemantic(!isSemantic());
              fetchImages(search(), !isSemantic());
            }}
          >
            AI
          </button>
          
          <input 
            type="text" 
            class="w-full bg-gray-900/60 border border-gray-800 text-sm rounded-lg focus:ring-2 focus:ring-purple-500/50 focus:border-purple-500/50 block pl-12 pr-4 py-2 text-white placeholder-gray-500 transition-all outline-none" 
            placeholder={isSemantic() ? "Describe the image (e.g., 'wooden vintage details')..." : "Search assets by filename or tags..."}
            value={search()}
            onInput={(e) => {
              setSearch(e.target.value);
              fetchImages(e.target.value, isSemantic());
            }}
          />
        </div>

        {/* View Switches & Stats */}
        <div class="flex items-center gap-4">
          {/* High-end View Mode Switcher */}
          <div class="flex items-center gap-1 bg-gray-900/80 p-1 rounded-lg border border-gray-800 select-none">
            <button 
              class={`px-3 py-1 text-xs font-semibold rounded-md transition-all duration-200 ${viewMode() === 'grid' ? 'bg-purple-600 text-white shadow-md' : 'text-gray-400 hover:text-gray-200'}`}
              onClick={() => setViewMode('grid')}
            >
              ⊞ Grid
            </button>
            <button 
              class={`px-3 py-1 text-xs font-semibold rounded-md transition-all duration-200 ${viewMode() === 'nexus' ? 'bg-purple-600 text-white shadow-md' : 'text-gray-400 hover:text-gray-200'}`}
              onClick={() => setViewMode('nexus')}
            >
              🌌 Nexus
            </button>
          </div>

          <div class="text-xs text-gray-400 font-mono bg-gray-900/80 px-3 py-1.5 rounded-lg border border-gray-800">
            {images().length} assets
          </div>
        </div>
      </header>

      {/* Main View Container */}
      <main class="flex-1 w-full relative flex flex-col min-h-0 overflow-hidden">
        {/* GRID VIEW CONTAINER */}
        <Show when={viewMode() === 'grid'}>
          <div class="flex-1 w-full p-6 overflow-y-auto min-h-0 bg-gray-950">
            <Show when={!loading()} fallback={
              <div class="h-full flex items-center justify-center">
                <div class="animate-spin rounded-full h-8 w-8 border-b-2 border-purple-500"></div>
              </div>
            }>
              {/* Virtual List Container */}
              <div
                style={{
                  height: `${virtualizer.getTotalSize()}px`,
                  width: '100%',
                  position: 'relative',
                }}
              >
                {/* Render Virtual Rows */}
                <For each={virtualizer.getVirtualItems()}>
                  {(virtualRow) => {
                    const startIndex = virtualRow.index * COLUMNS;
                    const rowItems = images().slice(startIndex, startIndex + COLUMNS);

                    return (
                      <div
                        style={{
                          position: 'absolute',
                          top: 0,
                          left: 0,
                          width: '100%',
                          height: `${virtualRow.size}px`,
                          transform: `translateY(${virtualRow.start}px)`,
                          "padding-bottom": '16px', // Gap between rows
                        }}
                        class="flex gap-4"
                      >
                        <For each={rowItems}>
                          {(item) => (
                            <div 
                              class="flex-1 min-w-0 bg-gray-900/50 backdrop-blur-sm rounded-xl border border-gray-800 overflow-hidden hover:border-purple-500/50 hover:shadow-lg hover:shadow-purple-500/10 transition-all duration-300 group cursor-pointer flex flex-col"
                              onClick={() => setSelectedImage(item.id)}
                            >
                              <div class="h-32 bg-gray-950 relative overflow-hidden flex-shrink-0">
                                <img 
                                  src={`http://localhost:4188/thumb/${item.id}`} 
                                  alt={item.name}
                                  class="w-full h-full object-cover group-hover:scale-105 transition-transform duration-300"
                                  loading="lazy"
                                  onError={(e) => { e.currentTarget.style.display = 'none'; }}
                                />
                                <div class="absolute inset-0 bg-gradient-to-t from-gray-950 via-transparent opacity-60"></div>
                                <span class="absolute bottom-2 right-2 text-[10px] font-mono bg-gray-900/80 px-1.5 py-0.5 rounded text-gray-300 border border-gray-800 backdrop-blur-sm">
                                  .{item.ext.toUpperCase()}
                                </span>
                              </div>
                              
                              <div class="p-3 flex-1 flex flex-col justify-between">
                                <h3 class="text-sm font-medium text-gray-200 truncate" title={item.name}>{item.name}</h3>
                                <div class="mt-auto flex flex-wrap gap-1 pt-2">
                                  <For each={item.tags.slice(0, 3)}>
                                    {(tag) => (
                                      <span class="text-[10px] px-1.5 py-0.5 rounded bg-gray-800 text-gray-400 truncate max-w-[80px] border border-gray-700/30">
                                        {tag}
                                      </span>
                                    )}
                                  </For>
                                  <Show when={item.tags.length > 3}>
                                    <span class="text-[10px] px-1.5 py-0.5 rounded bg-gray-800/50 text-gray-500 border border-gray-700/20">
                                      +{item.tags.length - 3}
                                    </span>
                                  </Show>
                                </div>
                              </div>
                            </div>
                          )}
                        </For>
                        
                        {/* Fill empty columns if last row is incomplete */}
                        <For each={Array(COLUMNS - rowItems.length)}>
                          {() => <div class="flex-1 min-w-0"></div>}
                        </For>
                      </div>
                    );
                  }}
                </For>
              </div>
            </Show>
          </div>
        </Show>

        {/* FUTURISTIC NEXUS CANVAS GRAPH VIEW */}
        <Show when={viewMode() === 'nexus'}>
          <NexusView 
            activeIds={activeIds} 
            searchQuery={search} 
            onSelectImage={(id) => setSelectedImage(id)}
          />
        </Show>
      </main>

      {/* Premium Full-Screen Glassmorphic Image Preview Overlay */}
      <Show when={selectedImage()}>
        {(id) => (
          <div 
            class="fixed inset-0 bg-black/90 backdrop-blur-xl z-50 flex items-center justify-center p-8 transition-all animate-fade-in"
            onClick={() => setSelectedImage(null)}
          >
            {/* Close Button on Hover Zone */}
            <div 
              class="relative max-w-4xl max-h-[90vh] bg-gray-900/60 rounded-2xl border border-gray-800 shadow-2xl p-4 flex flex-col items-center gap-4 overflow-hidden"
              onClick={(e) => e.stopPropagation()}
            >
              {/* original high res asset */}
              <img 
                src={`http://localhost:4188/assets/${id()}`} 
                alt="Original Asset Preview" 
                class="max-w-full max-h-[75vh] object-contain rounded-lg shadow-2xl border border-gray-800"
              />
              
              <div class="w-full flex justify-between items-center px-2 pt-2 border-t border-gray-800/50">
                <div class="flex flex-col">
                  <span class="text-[9px] text-purple-400 font-mono uppercase tracking-wider">Asset Semantic Node</span>
                  <span class="text-sm font-semibold text-gray-200 truncate max-w-lg">
                    {images().find(img => img.id === id())?.name || "Aero Resource Node"}
                  </span>
                </div>
                
                <div class="flex gap-2">
                  <button 
                    class="px-4 py-2 bg-purple-600 hover:bg-purple-500 text-white rounded-lg text-xs font-semibold shadow-lg shadow-purple-500/25 transition-all"
                    onClick={() => setSelectedImage(null)}
                  >
                    Close Preview
                  </button>
                </div>
              </div>
            </div>
          </div>
        )}
      </Show>
    </div>
  );
}

export default App;
