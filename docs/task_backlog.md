# Aero Image Engine - Task Breakdown

## Phase 1: 基础工程构建与 POC (Proof of Concept) 验证

- `[ ]` **1. 建立混合编译工程框架**
  - `[ ]` 创建根目录工作区 (如 `C:\Users\vivoo\.gemini\antigravity-ide\scratch\AeroEngine`)。
  - `[ ]` 配置 CMake / Cargo 混合编译环境，打通 Rust 守护进程与 C++ Vulkan 渲染层的 FFI (外部函数接口)。

- `[ ]` **2. 极速存储层验证 (CAS + Database)**
  - `[ ]` 在 Rust 层集成 BLAKE3 哈希算法。
  - `[ ]` 在 Rust 层引入 `rusqlite` (或 libSQL)，设计基础的元数据表结构 (图片表、标签表)。
  - `[ ]` 编写测试用例：模拟批量导入本地图片，计算 BLAKE3 Hash 并写入 SQLite 数据库。

- `[ ]` **3. 全原生渲染器初始化 (Vulkan + ImGui)**
  - `[ ]` 在 C++ 层集成 Vulkan SDK 与 GLFW (或 SDL2) 用于跨平台窗口创建。
  - `[ ]` 集成 Dear ImGui 的 Vulkan 后端。
  - `[ ]` 编写测试用例：弹出一个原生窗口，使用 ImGui 绘制基础界面，验证 Vulkan 渲染管线就绪。

- `[ ]` **4. QuickView 解码核心剥离与 Vulkan 纹理对接**
  - `[ ]` 从现有的 QuickView 库中剥离 `WuffsImpl` 和 SIMD 逻辑。
  - `[ ]` 实现 C++ 将解码出的像素数据 (RGBA/BGRA) 极速上传为 Vulkan Texture 的管线。
  - `[ ]` 结合 ImGui 的 `ImGui::Image()` 接口，将 Vulkan 纹理在界面上呈现出来。

## Phase 2: 同步核心与 Eagle Bridge (待启动)

- `[ ]` 引入 CRDT 库 (Loro/Automerge) 定义状态。
- `[ ]` 实现基于 WebSockets 的 C/S 状态同步。
- `[ ]` 实现 fsnotify 监听伪造 `.eagle` 目录并双向同步。
- `[ ]` 实现服务端 Web 降级页面 (Go/Rust + Vue)。
