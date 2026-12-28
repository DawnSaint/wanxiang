# 万象 · Myriad

基于 [Rune](https://github.com/anomalyco/rune)（原生 GPU 渲染的 Rust UI 框架）的 Windows 桌面小组件：
九类信息卡片集中在一个可常驻、可托盘、可全局热键呼出的玻璃面板里，完全替代吃内存的 WebView 小组件。

![dark](docs/preview-dark.png)

实机抓取效果（真实行情、真实 HN / HF / NPM / 汇率数据）：

![live](docs/preview-live.png)

## 功能

| 卡片 | 数据源 | 默认轮询 | 说明 |
| --- | --- | --- | --- |
| 股票 | 腾讯行情 `qt.gtimg.cn`（A 股 / 港股 / 美股 / 指数） | 20 s | 一次批量请求，GBK 解码，红涨绿跌 |
| 黄金 | 新浪 `hf_XAU`（伦敦金）+ `gds_AU9999`（上金所），XAU 失败回退 gold-api | 45 s | 内外盘并排，一眼看溢价 |
| 基金 | 天天基金 `fundgz` JSONP 估值；失败逐只回退东财官方净值 | 120 s | 标注「估」/ 官方净值及日期 |
| 汇率 | Frankfurter（ECB）→ open.er-api.com 回退 | 30 min | 基准货币可配置 |
| NPM 版本 | `registry.npmjs.org/-/package/{pkg}/dist-tags` | 30 min | 与上次快照对比，新版本高亮 `NEW` + 红点 |
| Hacker News | Algolia HN API（一次请求拿全量） | 10 min | 标题 / 分数 / 评论 / 时间，点击开浏览器 |
| IT 前沿 | Hugging Face Daily Papers + Lobste.rs，双 Tab 切换 | 30 min | 按赞数排序 |
| AA 模型榜 | Artificial Analysis v2 免费接口（`x-api-key`） | 6 h + 本地缓存 | 智能 / 速度 / 价格三种本地排序即时切换 |
| 配额用量 | 本地 `agy usage --json`；Codex `app-server` JSON-RPC（`account/rateLimits/read`），回退 `~/.codex/sessions` 缓存 | 4 min | 进度条 + 已用百分比 + 重置时间 |

每张卡片都有：

- 独立的 **↻ 手动刷新** 按钮（带 `cooldown_ms` 防抖，默认 3 秒）；
- **更新时间 + 相对时间**（每 5 秒自动刷新「x 秒前」）；
- 失败时**保留上次成功数据**并在卡片内显示错误条；
- 点击行用系统浏览器打开详情页。

顶栏的 **配置** 按钮（或每张卡片右上角的 **⋯** 按钮、托盘菜单「自定义卡片与配置…」）可随时打开应用内配置面板：

- **自定义展示哪些列表**：一键勾选/隐藏任意卡片、按 `↑`/`↓` 调整卡片顺序、或套用「全部显示 / 仅看金融 / 仅看开发资讯」快捷预设；
- **自定义每张卡片展示哪些项**：
  - 股票：增删改序股票代码（支持批量输入与常用标的快捷勾选）；
  - 黄金：分别开关伦敦金 / 上金所合约，切换 `Au99.99` / `Au(T+D)` / `Ag(T+D)` 等合约并自定义名称；
  - 基金：增删改序基金代码与自定义名称；
  - 汇率：切换基准货币与勾选/添加目标货币对；
  - NPM 版本：增删改序监控包名；
  - Hacker News / IT 前沿：调节展示条数，IT 前沿支持分别开关 HF 论文与 Lobsters；
  - 模型榜 · AA：设置展示个数、默认排序、显示/隐藏「智能 / 速度 / 价格」指标列，并可直接在面板内填写 API Key；
  - 配额用量：开关/排序 AGY 与 Codex 提供方，修改 CLI 命令与缓存路径。
- 保存（或 `Ctrl+S`）后自动写回 `sources.toml` 并立即热重载受影响的卡片。

顶栏的 **↻ 全部刷新**（或按 `R`）会刷新所有已启用卡片。

## 运行

```sh
# 原生 UI 热重载开发（改 src/ui.rs、src/ui_config.rs 保存即热替换，不关闭窗口、不丢数据）
# Cargo.toml 已启用 [package.metadata.rune] hot = "cdylib"，直接 rune dev 即走 cdylib 热重载
rune dev
# 或显式指定：
rune dev --cdylib

# 普通调试运行（带控制台，可看到托盘/热键错误）
cargo run

# 发布构建（无控制台窗口）
cargo build --release
target\release\myriad.exe
```

> **关于 `rune dev --cdylib`**：
> - 修改 [src/ui.rs](src/ui.rs) / [src/ui_config.rs](src/ui_config.rs) 等 UI 视图代码时，仅增量重编薄 `myriad_lib.dll` 并通过 `HotViewSlot` 单帧原位热替换，保留实时行情、滚动位置和打开的弹窗状态。
> - 修改 `crates/myriad-core` 中的 `State` 字段结构时，`State::SCHEMA_HASH` 会触发 `RESTART_REQUIRED`，由 `rune dev` 自动干净重启，避免跨 DLL 内存布局错位。
> - 如果尚未安装 `rune` CLI，可从本地 Cargo checkout 安装匹配版本：`cargo install --path "<rune-checkout>/crates/rune-cli" --locked`。

首次启动时会在当前目录（或可执行文件旁）生成 `sources.toml`。程序默认使用当前目录的
`sources.toml`，也可用环境变量 `MYRIAD_CONFIG` 指定路径；快照缓存写入
`%LOCALAPPDATA%\Myriad\cache\`。

### 无头验证（不需要显示器）

```sh
# 内置演示数据渲染截图
target\debug\myriad.exe --snap preview.png --scene demo --theme dark
target\debug\myriad.exe --snap preview-light.png --scene demo --theme light

# 真实引擎抓取 12 秒并逐帧输出（用于检查实时数据）
target\debug\myriad.exe --realtime --duration 12 --out frames
```

## 配置（`sources.toml` 热重载）

保存 `sources.toml` 后约 1 秒内生效：轮询间隔、监控列表、启用/禁用卡片都会即时重载，
无需重启（窗口形态类设置：`mode` / `backdrop` / `width` / `height` / `hotkey` / `start_hidden`
在下次启动生效）。

```toml
[ui]
mode = "desktop"          # desktop 桌面置底 | float 置顶浮窗 | drawer 热键抽屉
backdrop = "none"         # none（全透明底，卡片浮在壁纸上）| mica | mica_alt | acrylic
anchor = "top_right"      # top_right | bottom_right | top_left | bottom_left | none
always_on_top = false
skip_taskbar = true
click_through = false     # 启动时是否开启鼠标穿透（可在托盘菜单切换）
remember_position = true  # 记住窗口位置与尺寸（%LOCALAPPDATA%\Myriad\cache\window_state.json）
hotkey = "alt+w"          # 全局呼出/切换热键
cooldown_ms = 3000        # 手动刷新冷却
tick_ms = 5000            # 相对时间刷新频率
hot_reload = true

[stocks]
symbols = ["sh600519", "hk00700", "usAAPL", "sh000001"]

[aa]
api_key_env = "ARTIFICIAL_ANALYSIS_API_KEY"   # 或直接填 api_key = "..."
cache_ttl_secs = 21600
```

### 三种窗口形态

- **`float`**：无边框、半透明、Windows 11 Acrylic/Mica 亚克力背景、可置顶、
  顶栏可拖动窗口；失焦不隐藏，适合当常驻行情面板。
- **`drawer`**：热键抽屉形态；配合 `start_hidden = true` 可启动即隐藏到托盘，按 `Alt+W`
  呼出/收起（已聚焦时按热键直接收起），`Esc` 收回；失焦不自动收起，避免误触。
- **`desktop`（默认）**：真正钉在 Windows 桌面层——无顶栏、不可拖拽、不可调尺寸，紧贴屏幕右侧且高度锁定为工作区全高（屏幕顶部到任务栏），宽度按卡片列数自适应（默认单列 `columns = 1`），背景全透明 + 每张卡片采用 Win11 原生 `SystemMaterial::Glass` 液态玻璃模糊与镜面渐变边框；`WS_EX_NOACTIVATE`（点击不抢焦点）、隐藏任务栏与 Alt+Tab、通过 `WM_WINDOWPOSCHANGING` 锁在 `HWND_BOTTOM`、并将 `GWLP_HWNDPARENT` 指向 `SHELLDLL_DefView` 宿主窗口（`Progman` / `WorkerW`），按 `Win+D` 显示桌面时不会最小化，支持分辨率/DPI/任务栏变化自动重对齐以及 Explorer 重启后自动重挂载。

托盘图标（右键菜单）：显示 万象 / 钉在桌面底层 / 鼠标穿透（锁定）/ 重新对齐屏幕右侧 / 自定义卡片与配置… / 刷新全部卡片 / 重新加载 sources.toml / 退出。开启鼠标穿透后，可随时通过右键托盘菜单取消勾选解除。
关闭窗口不会退出进程，托盘与热键仍可重新打开。

### 环境变量 / 外部依赖

| 变量 | 用途 |
| --- | --- |
| `ARTIFICIAL_ANALYSIS_API_KEY` | AA 模型榜免费 API Key（[注册获取](https://artificialanalysis.ai/)）；未配置时卡片显示引导提示，其余卡片不受影响 |
| `MYRIAD_CONFIG` | 指定 `sources.toml` 路径 |
| `LOCALAPPDATA` | 缓存目录基路径（默认 `%LOCALAPPDATA%\Myriad\cache`） |

配额卡片直接复用本机登录态：`agy usage --json` 需要 AGY CLI 已登录；Codex 优先调用
`codex app-server`（JSON-RPC `initialize` → `account/rateLimits/read`），失败时回退扫描
`~/.codex/sessions/**/*.jsonl` 里最新的 `rate_limits` 记录。命令路径可在 `[quota]` 中修改。

## 架构

```
sources.toml ──(1s mtime 轮询 / 手动)──► engine（独立线程 + Tokio 2 worker）
                                          │  每张卡一个 task：interval / 手动 Notify / 失败保留旧值
                                          │  AA 卡片遵守 cache_ttl，不触碰 24h 配额
                                          ▼  UiEvent::{CardLoading, CardUpdated, Config}
UI 线程（Rune / winit 事件循环）  ◄── 无锁 inbox + Waker ──  poll() 排空事件 → 重新 view()
   ├─ ui.rs      九张卡片、三列布局、排序/切换 Tab、错误条、玻璃配色
   ├─ state.rs   卡片快照、冷却、热键、窗口显隐、托盘动作
   └─ main.rs    窗口材质 / 托盘 / 全局热键 / 无头 CLI
```

- **采集层**（`src/sources/`）：统一 `Source` trait（`fetch() -> Result<CardPayload, SourceError>`），
  HTTP 走共享 `ureq` 客户端（6 s 连接 / 15 s 总超时、UA 模拟浏览器），全部为同步阻塞调用，
  由引擎放在 `spawn_blocking` 上执行，不阻塞 UI 线程。
- **数据模型**（`src/model.rs`）：`CardPayload` 枚举 + `Snapshot { payload, updated_at_ms, error, from_cache }`，
  可序列化写入磁盘缓存，启动首帧即可展示上次数据。
- **引擎**（`src/engine.rs`）：每卡一个 Tokio task，`select!` 等待间隔定时器或手动 `Notify`；
  配置热重载按 section 指纹只重启真正变化的卡片；抓取失败用 `stale_with_error` 保留旧 payload。
- **UI**（`src/ui.rs`）：单 `view()` 纯函数构建，Rune 的保留树 + 弹簧过渡负责重绘；
  日/夜两套 `oklch` 玻璃配色自动跟随系统主题；所有按钮带无障碍 role/label 与键盘焦点。

## 测试

```sh
# 默认测试（myriad + myriad-core）
cargo test

# 含真实 cdylib DLL 加载、交互与二次热重载验证
cargo test --features hot
```

测试覆盖：九类数据源的解析（真实格式夹具：GBK 行情、JSONP、新浪外盘/金交所、
AA 嵌套/别名结构、AGY 多种 JSON 形状、Codex app-server 与 JSONL 缓存）、配置解析与归一化、
应用内编辑器校验/增删改序、版本对比、AA 三键排序、UI 控件查找与点击、刷新冷却、排序切换，
以及真实 `myriad_lib.dll` 的 `HotAbiDescriptor` / `STATE_SCHEMA_HASH` 校验、跨 DLL 点击/输入/`Ctrl+S` 与多代热重载。

## 已知限制

- 东方财富估值接口 `fundgz.1234567.com.cn` 在部分网络/时段会返回 404 页面，此时基金卡片自动
  回退为官方最新净值（T-1）并在备注中说明。
- 基金 / 费率 / 金交所行情为免费公开接口，无 SLA；失败不会清空已展示的数据。
- `desktop` 模式采用 `HWND_BOTTOM` + `GWLP_HWNDPARENT`（指向桌面 `SHELLDLL_DefView` 宿主窗口）而非 `WorkerW` `SetParent` 嵌入，因此在保留卡片交互与 Acrylic/DPI 兼容性的同时避免 `Win+D` 最小化。
- 仅提供 Windows 11 亚克力与托盘；其他平台可编译运行，但系统材质与托盘行为取决于平台后端。

## 目录

```
src/
  lib.rs         薄 UI 库入口（cdylib + rlib），重导出 myriad_core
  main.rs        宿主可执行文件：窗口参数、托盘、热键、无头 CLI、HotViewSlot 调度
  hot.rs         cdylib 热重载导出（rune_hot_abi_descriptor / rune_hot_view_table）与宿主桥接
  ui.rs          全部卡片的声明式视图与配色（支持热重载）
  ui_config.rs   应用内自定义看板与单卡展示项配置弹窗（支持热重载）
crates/myriad-core/src/
  state.rs       UI 状态、State::SCHEMA_HASH、事件摄入、壳层动作队列
  editor.rs      应用内配置编辑器草稿状态、预设、校验与增删改序逻辑
  desktop.rs     Win32 桌面置底/贴边/窗口记忆与文本输入模式切换
  engine.rs      Tokio 调度引擎、缓存持久化、配置热重载
  config.rs      sources.toml 数据结构与归一化
  model.rs       CardPayload / Snapshot / UiEvent
  util.rs        数字与涨跌幅格式化
  sources/       九类采集器（stocks/gold/funds/fx/npm/news/aa/quota + http）
sources.toml     默认配置（热重载）
tests/
  cdylib_hot_reload.rs  真实 cdylib DLL 加载、交互与热重载集成测试
  fixtures/             各数据源真实响应格式夹具
docs/                   渲染预览截图
```
