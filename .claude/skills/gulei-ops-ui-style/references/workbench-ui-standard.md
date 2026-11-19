# 深色运维工作台界面标准

`gulei-ops` 面向 macOS 桌面键鼠高频操作，采用高密度深色终端工作台风格。
视觉变量全部维护在 `src/styles/tokens.css`，全局复位与交互辅助类在 `src/styles/global.css`。

## 一、设计令牌速查

| 维度 | 令牌 | 当前值 / 用途 |
|---|---|---|
| 背景层级 | `--bg-canvas` / `--bg-chrome` / `--bg-panel` / `--bg-terminal` / `--bg-card` | `#0B0F17` → `#111622` → `#141A26` → `#0F141F` → `#182030` |
| 文本层级 | `--text-primary` / `--text-secondary` / `--text-muted` | `#F1F5F9` / `#94A3B8` / `#64748B` |
| 品牌与聚焦 | `--accent` / `--accent-soft` / `--accent-border` | 暖琥珀橙 `#F59E0B`，用于当前聚焦面板边框、主 CTA 与实时曲线 |
| 状态语义 | `--status-online` / `--status-warn` / `--status-danger` | `#22C55E`（已连接/UP）/ `#F59E0B`（连接中/需密码）/ `#EF4444`（异常或负载 ≥85%） |
| 边框 | `--border-subtle` / `--border-strong` | 细低对比边框，区分区域而不刺眼 |
| 尺寸 | `--topbar-height` / `--sidebar-width` / `--pane-header-height` | `40px` / `236px` / `34px` |

## 二、窗口与整体布局

- 主窗口在 `src-tauri/tauri.conf.json` 使用 macOS `titleBarStyle: "Overlay"` + `hiddenTitle: true`。
- `TopTabBar.vue` 左侧预留 `78px` 避让红绿灯按钮；仅空白拖拽区域设置 `data-tauri-drag-region`，所有标签、关闭按钮与工具按钮均不可被拖拽区域吞掉点击事件。
- 左侧边栏宽 `236px` 可平滑收起，折叠状态持久化在 `localStorage` 键 `gulei-ops:sidebar-collapsed`。
- 全局快捷键：`Cmd+B` 切换侧边栏，`Cmd+N` 打开新建工作区弹窗；在终端聚焦时经 `attachCustomKeyEventHandler` 放行，不被终端吞掉。

## 三、保活分屏与终端面板

- 多工作区标签使用 `v-for` + `v-show` 保活，切换标签后通过 `watch(isWorkspaceVisible)` 在下一动画帧重新 `fit()` 并同步 PTY 尺寸。
- `SplitWorkspace.vue` 使用归一化百分比布局，相邻面板间放 `5px` 拖拽分隔条（单面板最小宽度 `16%`），拖拽结束后防抖调用 `updatePanelRatios`；单面板最大化时用 `v-show` 隐藏同级面板而非卸载。
- `TerminalPane.vue` 规范：
    - 字体使用内嵌 `GuleiNerdMono`（`src/styles/fonts.css`，打包 `HackNerdFontMono-Regular.ttf` / `Bold.ttf`）并回退 `PingFang SC`，初始化 `XTerm` 前必须先 `await ensureTerminalFontsLoaded()`；
    - 优先挂载 `WebglAddon` 并监听 `onContextLoss` 安全降级回默认渲染器；
    - 快捷键：`Cmd+C` 有选区复制、无选区透传，`Cmd+V` 返回 `false` 交给 WKWebView 原生粘贴事件避免重复粘贴，`Cmd+K` 清屏；
    - 连接失败或断线时在面板内展示紧凑重连条，需密钥密码时展示内联解锁表单并同步解锁同主机其他面板。

## 四、实时监控与折线图

- `MonitorPane.vue` 顶部明确标注主机连接字符串、实时/已暂停/陈旧状态徽标与最近更新时间（`HH:MM:SS`），提供暂停/恢复、手动刷新与最大化按钮。
- 4 张卡片（CPU、内存、磁盘挂载点切换、网络接口）的所有百分比、负载、容量、速率均使用 `.tabular-nums` 等宽数字，高负载（默认 ≥85%）时曲线与数值自动切换为 `--status-danger`。
- `SparklineChart.vue` 保持零第三方图表依赖，提供参考虚线、时间刻度与悬停十字准星读数。

## 五、基准文件与审查清单

- 顶栏与侧栏基准：`src/components/TopTabBar.vue`、`src/components/Sidebar.vue`
- 分屏与终端基准：`src/components/SplitWorkspace.vue`、`src/components/TerminalPane.vue`
- 监控与图表基准：`src/components/MonitorPane.vue`、`src/components/SparklineChart.vue`
- 弹窗与抽屉基准：`src/components/WorkspaceModal.vue`、`src/components/HostsDrawer.vue`

交付界面改动前逐项复核：
1. 无裸色值乱飘（复用 `tokens.css`），无 Emoji 充当图标；
2. 全部函数为 `const` 箭头函数，枚举字段全部使用枚举类型，4 空格缩进；
3. 键盘 `:focus-visible` 清晰，纯图标按钮带 `title` 和 `aria-label`，尊重 `prefers-reduced-motion`；
4. 面板切换、拖拽缩放与最大化后终端行列正常重排且不掉线。
