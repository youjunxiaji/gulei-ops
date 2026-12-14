# 运维工作台界面标准

`gulei-ops` 面向 macOS 桌面键鼠高频操作，采用高密度运维终端工作台风格，默认跟随系统外观在暗色与浅色间自动切换（不提供应用内手动切换按钮）。
视觉变量全部维护在 `src/styles/tokens.css`（`:root` 为暗色，`@media (prefers-color-scheme: light)` 为浅色），全局复位与交互辅助类在 `src/styles/global.css`，终端 `xterm.js` 配色、Naive UI `GlobalThemeOverrides` 主题覆写与系统主题监听维护在 `src/stores/themeStore.ts`。

## 一、设计令牌速查

| 维度 | 令牌 | 暗色 / 浅色用途说明 |
|---|---|---|
| 背景层级 | `--bg-canvas` / `--bg-chrome` / `--bg-panel` / `--bg-terminal` / `--bg-card` / `--bg-input` | 暗色 `#0B0F17`→`#182030` 深石板蓝阶梯；浅色 `#E9EEF5`→`#FFFFFF` 清爽冷灰阶梯 |
| 辅助表面与遮罩 | `--bg-subtle` / `--bg-surface-muted` / `--bg-track` / `--bg-backdrop` / `--bg-pane-overlay` / `--bg-floating` | 统一承载标签底、监控子卡片、进度槽、弹窗遮罩与重连浮条，禁止在组件中写裸 `rgba(...)` |
| 文本层级 | `--text-primary` / `--text-secondary` / `--text-muted` / `--text-on-accent` / `--text-danger-soft` | 保证暗色与浅色背景下的正文、弱化信息、主按钮文字与错误提示均满足可读对比度 |
| 品牌与聚焦 | `--accent` / `--accent-hover` / `--accent-soft` / `--accent-border` | 暖琥珀橙（暗色 `#F59E0B` / 浅色 `#D97706`），用于当前聚焦面板边框、主 CTA 与实时曲线 |
| 状态语义 | `--status-online` / `--status-warn` / `--status-danger` / `--status-info` | 在浅色模式下同步加深，确保绿/琥珀/红/青文字与曲线在白底上清晰可辨 |
| 边框与图表线 | `--border-subtle` / `--border-faint` / `--border-strong` / `--chart-grid` / `--chart-crosshair` | 随浅/暗模式自动调整透明度与色相，区分区域而不刺眼 |
| 尺寸 | `--topbar-height` / `--sidebar-width` / `--pane-header-height` | `40px` / `236px` / `34px` |

## 二、窗口与整体布局

- 主窗口在 `src-tauri/tauri.conf.json` 默认以最大化启动（`maximized: true`，铺满当前桌面可用区域、保留菜单栏与 Dock），并使用 macOS `titleBarStyle: "Overlay"` + `hiddenTitle: true`。
- `TopTabBar.vue` 左侧预留 `78px` 避让红绿灯按钮；已打开的工作区标签使用 Naive UI 原生卡片式 `NTabs`（`type="card"`、`size="small"`、`closable`），仅展示工作区名称并通过 `NTooltip` 悬停展示完整工作区名、所属分组（有分组时）与主机连接地址；仅空白拖拽区域设置 `data-tauri-drag-region`，所有标签、关闭按钮与工具按钮均不可被拖拽区域吞掉点击事件。
- 左侧边栏默认宽 `236px`，右缘提供拖拽调宽分隔条（范围 `180px`~`460px`，且受当前窗口宽度 45% 夹紧，双击或按 `Home` 恢复默认）并支持平滑收起；宽度与折叠状态分别持久化在 `localStorage` 键 `gulei-ops:sidebar-width` 与 `gulei-ops:sidebar-collapsed`，各分组的折叠状态持久化在 `gulei-ops:collapsed-groups`。
- 左侧侧边栏操作区提供并排的「新建工作区」与「分组」入口（点击「分组」打开 `CreateGroupModal.vue`，支持输入新分组名或点选已有分组并勾选多个工作区一键批量归组）；工作区列表默认在未配置任何分组时保持简洁平铺（通过 `src/utils/usePointerReorder.ts` 支持实时拖拽排序）；一旦存在至少一个命名分组即切换为可折叠分组视图（命名分组按在 `workspaces.json` 中的首次出现顺序排列，未分组项归入底部「未分组」区块），通过 `src/utils/useGroupedSidebarDrag.ts` 支持同组排序、跨组精准插位、拖入折叠组（悬停 450ms 自动展开）、拖到底部虚线区移出分组与整组拖拽调序，同时在分组标题栏提供新建到此分组、重命名（含同名合并提示）与解散分组入口；搜索框同步匹配名称、分组与 SSH 主机并在搜索时自动临时展开命中分组；分节栏右侧提供一键全部展开/折叠（有分组时）与手动刷新按钮，点击刷新并行重载 `workspaces.json` 与 `~/.ssh/config` 并弹出轻量 Toast，且不影响已打开的工作区会话。
- 全局快捷键：`Cmd+B` 切换侧边栏，`Cmd+N` 打开新建工作区弹窗，`Cmd+W` 触发当前活动工作区标签的关闭二次确认（无已打开标签时不关闭窗口；关闭窗口改用 `Cmd+Shift+W` 或 `Cmd+Q` 退出）；在终端聚焦时经 `attachCustomKeyEventHandler` 放行，不被终端吞掉。
- 关闭工作区标签（`Cmd+W`、点击标签 `×` 或中键标签）始终弹出二次确认弹窗；关闭主窗口或退出应用（红绿灯、`Cmd+Shift+W`、`Cmd+Q`）仅在存在已打开的工作区标签时弹窗二次确认并列出受影响标签，无打开标签时直接关闭退出。确认弹窗打开时自动聚焦确认按钮，支持 `Enter` 确认与 `Esc` 取消，避免误触断开远程会话。

## 三、保活分屏与终端面板

- 多工作区标签使用 `v-for` + `v-show` 保活，切换标签后通过 `watch(isWorkspaceVisible)` 在下一动画帧重新 `fit()` 并同步 PTY 尺寸。
- `SplitWorkspace.vue` 使用归一化百分比布局，相邻面板间放 `5px` 拖拽分隔条（单面板最小宽度 `16%`），拖拽结束后防抖调用 `updatePanelRatios`；单面板最大化时用 `v-show` 隐藏同级面板而非卸载。
- `TerminalPane.vue` 规范：
    - 字体使用内嵌 `GuleiNerdMono`（`src/styles/fonts.css`，打包 `HackNerdFontMono-Regular.ttf` / `Bold.ttf`）并回退 `PingFang SC`，初始化 `XTerm` 前必须先 `await ensureTerminalFontsLoaded()`；
    - 仅在面板可见时挂载 `WebglAddon` 并监听 `onContextLoss` 安全降级回默认渲染器；工作区标签切走隐藏或同级面板最大化遮挡时自动 `dispose()` 并显式回收 WebGL2 上下文与画布缓冲，切回可见时重新挂载；
    - 监听 `themeStore.theme` 变化，实时更新 `terminal.options.theme` 并调用 `clearTextureAtlas()` 与 `refresh()` 重绘（隐藏工作区或后台窗口回到前台可见时补刷）；
    - 仅在终端面板可见、处于聚焦状态且主窗口活跃（`windowStateStore.isActive`）时开启 `cursorBlink`，失焦或切换标签隐藏时自动关闭光标闪烁；
    - 快捷键：`Cmd+C` 有选区复制、无选区透传，`Cmd+V` 返回 `false` 交给 WKWebView 原生粘贴事件避免重复粘贴，`Cmd+K` 清屏；
    - 连接失败或断线时在面板内展示紧凑重连条，需密钥密码时展示内联解锁表单并同步解锁同主机其他面板。

## 四、实时监控与折线图

- `MonitorPane.vue` 顶部明确标注主机连接字符串、实时/已暂停/陈旧状态徽标与最近更新时间（`HH:MM:SS`），提供暂停/恢复、手动刷新与最大化按钮；状态指示点仅在连接中闪烁，在线态保持静态绿点；工作区不可见或主窗口失焦时自动暂停周期采样与陈旧检测，恢复可见后立即同步刷新；卡片区最上方提供紧凑单行服务器吃力程度摘要条（基于 USE 短板模型与 Linux PSI 综合判定空闲/正常/偏忙/吃力/过载 5 档，存在 GPU 时自动纳入 GPU 算力、高显存与高温峰值，偏忙以上直接标出主导瓶颈项，悬停通过 `NTooltip` 展示多维度诊断明细）。
- 监控卡片按「CPU 使用率 → 内存使用率 → GPU 状态（按需展示） → 网络流量 → Docker 容器 → 磁盘使用」顺序排列，所有百分比、负载、网速、容量、GPU 遥测与容器数量均使用 `.tabular-nums` 等宽数字，CPU 卡片展示逻辑核数并按 `负载 / 核数` 对 `1M / 5M / 15M` 语义着色，CPU/内存/GPU/磁盘高负载（默认 ≥85%）时曲线、进度条与数值自动切换为 `--status-danger`；GPU 状态卡片（`GpuMonitorCard.vue`）仅在远端探测到可用 NVIDIA GPU 时显示（无 GPU 主机自动隐藏），头部标注驱动版本与卡数/进程计数，按卡展示算力（`--accent`）与显存（`--status-info`）双进度条、温度/功耗/风扇遥测胶囊与按显存降序排列的显存进程列表（单卡超出 4 个进程支持展开/收起，悬停进程通过 `NTooltip` 展示用户、精确 MiB/占比与完整启动命令）；网络流量卡片展示全部有效网卡汇总的下行（`--status-info`）/ 上行（`--accent`）实时字节速率（`B/s`、`KB/s`、`MB/s`、`GB/s`）与动态量程双曲线趋势图；Docker 容器按运行状态区分语义徽标并在未安装/无权限/未运行时展示降级提示，点击任意容器项可打开右侧只读详情抽屉（`DockerDetailDrawer.vue`）查看实时资源占用、健康检查、基础配置、端口映射、数据卷挂载、网络信息并一键复制常用只读排查命令。
- `SparklineChart.vue` 基于 `uplot`（Canvas 2D + `uPlot.paths.spline` 单调三次样条）封装，支持单曲线固定量程与双曲线动态量程（带顶部满刻度微标与自定义格式化），采用固定时间窗口与限帧平滑滚动（约 15fps），按画布高度与配色缓存 `CanvasGradient` 与末端光晕色，跟随 `themeStore.theme` 动态刷新 `tokens.css` 配色，提供参考虚线、时间刻度与悬停十字准星读数，并在面板隐藏、主窗口失焦（`windowStateStore.isActive`）、暂停、悬停或 `prefers-reduced-motion` 时自动停止动画循环，回到前台可见时直接同步至最新时间戳。

## 五、基准文件与审查清单

- 顶栏与侧栏基准：`src/components/TopTabBar.vue`、`src/components/Sidebar.vue`
- 分屏与终端基准：`src/components/SplitWorkspace.vue`、`src/components/TerminalPane.vue`
- 监控与图表基准：`src/components/MonitorPane.vue`、`src/components/GpuMonitorCard.vue`、`src/components/SparklineChart.vue`
- 弹窗与抽屉基准：`src/components/WorkspaceModal.vue`、`src/components/CreateGroupModal.vue`、`src/components/HostsDrawer.vue`、`src/components/DockerDetailDrawer.vue`

交付界面改动前逐项复核：
1. 无裸色值乱飘（复用 `tokens.css`），无 Emoji 充当图标；
2. 全部函数为 `const` 箭头函数，枚举字段全部使用枚举类型，4 空格缩进；
3. 键盘 `:focus-visible` 清晰，纯图标按钮带 `title` 和 `aria-label`，尊重 `prefers-reduced-motion`；
4. 面板切换、拖拽缩放与最大化后终端行列正常重排且不掉线。
