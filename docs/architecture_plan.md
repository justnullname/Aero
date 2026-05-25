# 宇宙最强图片引擎架构修正案 (Project: Aero)

在放宽了纯 C++23/26 的语言限制，并引入“跨平台单代码库”作为考量后，我对标准版 Gemini 提供的方案进行了深度剖析。

> [!WARNING]
> **标准版 Gemini 方案的致命隐患（Tauri + WebView 渲染陷阱）**
> 标准方案推荐使用 Tauri (Rust+React/Vue) 作为 UI 框架，这在常规应用中是极佳选择，但在**高性能图像引擎**中存在致命的架构冲突：
> 1. **内存与渲染割裂**：Tauri 本质仍是嵌了一层浏览器引擎 (WebView2/WebKit)。如果你用 C++/Rust (QuickView) 极速解码了一张 50MB 的 RAW 图，你想把它显示到屏幕上，必须将像素数据从 Native 内存拷贝、序列化（甚至 Base64），再通过 IPC 传给前端的 `<canvas>` 或 `<img>` 渲染。这种**跨界内存拷贝**会彻底抹杀 QuickView 的解码性能优势。
> 2. **Picasa 级无极滚动**：DOM 树根本承受不住几千张高清缩略图的高帧率滚动渲染（即便有虚拟列表，VRAM 纹理的管理依然受限于浏览器垃圾回收）。

基于“宇宙最强”和“第一性原理”，绝不能在渲染路径上妥协。以下是结合跨平台需求优化后的最终架构设计：

## 1. 核心底座 (Core Base): Rust / C++ 混合动力
既然不必死守 C++，我们可以利用 Rust 的跨平台生态与内存安全，结合 C++ 的极致计算。
*   **计算与解码层 (C++)**：提取 **QuickView** 纯计算部分 (Google Highway SIMD, Wuffs)，并剥离原有平台强绑定的渲染层。全面拥抱 **Vulkan** API 作为跨平台硬件加速渲染底座，实现一套代码横跨 Win/Mac/Linux。
*   **业务逻辑与本地服务层 (Rust)**：使用 Rust 编写核心守护进程 (Core Daemon)。负责哈希计算、CRDT 状态机、网络同步和数据库访问。

## 2. 存储与数据层：CAS + SQLite
*   **文件存储 (CAS)**：采纳 CAS，但**坚决弃用 SHA-256，改用 BLAKE3**。BLAKE3 的 SIMD 并发计算速度是 SHA-256 的十倍以上，这对于扫描几十 GB 的本地图库是质的飞跃。
*   **元数据 (Database)**：采用 **SQLite (libSQL)**。对于单机/客户端，SQLite 配合 WAL 模式和 FTS5 足够应付千万级图片检索。
*   **同步协议 (CRDT)**：引入 Rust 生态的 Loro 或 Automerge。所有修改（标签、目录）抽象为操作日志，实现 Git 级别的防冲突。

## 3. 跨平台按需同步 (VFS)
赞同利用操作系统级 API 实现无感同步（Files On-Demand）。
*   **Windows**：使用 `Cloud Files API (cfapi)`。
*   **macOS**：使用 `File Provider API`。
*   此模块通过 Rust 的 FFI 封装，暴露出统一的 VFS trait，底层调用不同 OS 的原生接口。

## 4. UI 展现层：跨平台原生渲染 (The Game Changer)
彻底摒弃 Web 技术栈在渲染层的开销，全面采纳 **全原生渲染方案 (方案 A)**。
*   **极致性能 - 游戏引擎架构**：引入跨平台的 Immediate Mode GUI (例如 **Dear ImGui** 的定制化分支)。整个 UI 寄宿在一个 Native Window 中，本质是一个 Vulkan 的渲染循环。
*   **零拷贝渲染**：底层 C++ 解码出图片像素后，直接作为 Vulkan 纹理 (Texture) 提交至 GPU 显存。UI 控件仅作为蒙版叠加。彻底杜绝内存跨界拷贝，滚动帧率完美复刻 Picasa 甚至超越。

## 5. Eagle Bridge 服务
完全同意标准版方案的思路。
*   在 Core Daemon (Rust) 中启动一个本地服务，监听 (fsnotify) 伪造的 `.eagle` 目录。
*   实时将我们的 SQLite/CRDT 数据序列化为 Eagle 格式的 `metadata.json`，拦截 Eagle 的写入。

## 6. 服务端架构 (Cloud Server) & Web 降级端
*   因为核心逻辑都在本地，服务器其实非常“笨”，仅作为一个基于 Golang/Rust 的高性能中继节点，负责 CAS 文件的分块上传与 WebSocket 的 CRDT 事件日志广播。
*   **Web 版降级支持**：服务端额外提供一个轻量级的 Web 客户端（只读或受限写入）。当用户在没有安装客户端的 Linux 电脑或手机设备上时，可以通过浏览器直接访问服务端的 Web 界面进行查阅，完美填补移动端和弱势平台的体验真空期。

---

> [!NOTE]
> **架构已锁定**
> 我们将以 `Rust (后台守护)` + `C++ (Vulkan/ImGui 渲染)` 的双核架构正式启动 Aero 引擎开发。
