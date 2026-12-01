---
name: gulei-ops-ui-style
description: "实现、修改或审查 gulei-ops 的 Vue 桌面界面时使用，涵盖跟随系统的浅/暗色工作台配色、macOS Overlay 顶栏、保活分屏、xterm.js 终端样式、实时监控卡片与弹窗抽屉。"
---

# gulei-ops 桌面工作台 UI 风格

本 Skill 负责外观与桌面键鼠交互，业务与 IPC 行为查 `gulei-ops-ref`。
技术栈沿用[项目规则](../../../AGENTS.md)：Vue 3 + TypeScript + `<style scoped>` + `@lucide/vue`，统一按[桌面工作台标准](references/workbench-ui-standard.md)实现。

## 共用选择规则

- 颜色、字号、圆角、阴影与过渡时长一律取 `src/styles/tokens.css` 的 CSS 变量，不在组件里散落裸色值（`src/stores/themeStore.ts` 中的 `xterm.js` 与 `naive-ui` 主题配置除外）。
- 外观默认跟随系统（浅色 / 暗色自动切换，不提供应用内手动主题切换入口）；`src/styles/tokens.css` 同时维护暗色（`:root`）与浅色（`@media (prefers-color-scheme: light)`）两套令牌，`src/stores/themeStore.ts` 负责同步 `xterm.js` 配色、WebGL 纹理重绘、`uplot` 曲线配色与 `NConfigProvider` 主题覆写。
- 图标统一从 `@lucide/vue` 导入，禁用 Emoji 当界面图标；所有纯图标按钮必须带 `title` 与 `aria-label`；超长路径、镜像名、网络哈希与命令优先使用 Naive UI 的 `NEllipsis` / `NTooltip` 悬浮展示全文，且 flex 标题行左侧必须 `flex-shrink: 0; white-space: nowrap;` 防止被右侧内容挤压换行。
- 监控数值、负载、容量、容器计数、面板编号与时间戳必须使用等宽字体与 `.tabular-nums`，避免实时刷新时数字水平抖动。
- 多工作区标签切换与单面板最大化必须通过 `v-show` 保活，保持终端与监控会话不断开。
- 终端字体栈必须以 `GuleiNerdMono` 为首并包含 `PingFang SC` 回退，确保 Powerlevel10k / Nerd Font 图标与中文字符同时正常渲染。

## 实现与验证

1. 先读[桌面工作台标准](references/workbench-ui-standard.md)中的设计令牌与基准组件，沿用同类组件的交互与视觉层级。
2. 核对空态、连接中、已连接、断线、异常、需要密钥密码、超长路径截断、分屏拖拽缩放与 `:focus-visible` 键盘状态。
3. 改动后执行 `npm run typecheck` 与 `npm run build` 确认通过。
