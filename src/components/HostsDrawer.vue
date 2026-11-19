<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { KeyRound, Plus, RefreshCw, Search, Server, X } from '@lucide/vue';
import { workspaceStore } from '../stores/workspaceStore';
import { SshHostConfig } from '../types/ops';

const filterQuery = ref<string>('');

const isOpen = computed(() => workspaceStore.state.hostsDrawerOpen);
const hosts = computed(() => workspaceStore.state.hosts);
const loading = computed(() => workspaceStore.state.hostsLoading);

const filteredHosts = computed<SshHostConfig[]>(() => {
    const query = filterQuery.value.trim().toLowerCase();
    if (!query) {
        return hosts.value;
    }
    return hosts.value.filter(
        (host) =>
            host.alias.toLowerCase().includes(query) ||
            host.hostname.toLowerCase().includes(query) ||
            host.user.toLowerCase().includes(query),
    );
});

const handleClose = (): void => {
    workspaceStore.closeHostsDrawer();
};

const handleRefresh = (): void => {
    void workspaceStore.refreshHosts();
};

const handleCreateWorkspaceForHost = (hostAlias: string): void => {
    workspaceStore.closeHostsDrawer();
    workspaceStore.openCreateWorkspaceModal(hostAlias);
};

const handleKeyDown = (event: KeyboardEvent): void => {
    if (event.key === 'Escape' && isOpen.value) {
        event.preventDefault();
        handleClose();
    }
};

watch(isOpen, (open: boolean) => {
    if (open) {
        filterQuery.value = '';
        window.addEventListener('keydown', handleKeyDown);
    } else {
        window.removeEventListener('keydown', handleKeyDown);
    }
});

onBeforeUnmount(() => {
    window.removeEventListener('keydown', handleKeyDown);
});
</script>

<template>
    <Teleport to="body">
        <div
            v-if="isOpen"
            class="drawer-backdrop"
            role="presentation"
            @mousedown.self="handleClose"
        >
            <aside
                class="drawer"
                role="dialog"
                aria-modal="true"
                aria-labelledby="hosts-drawer-title"
            >
                <header class="drawer__header">
                    <div class="drawer__title-group">
                        <Server class="drawer__icon" :size="16" :stroke-width="1.9" />
                        <h2 id="hosts-drawer-title" class="drawer__title">
                            SSH 主机（~/.ssh/config）
                        </h2>
                    </div>
                    <div class="drawer__header-actions">
                        <button
                            type="button"
                            class="ops-btn ops-btn--secondary ops-btn--sm"
                            :disabled="loading"
                            @click="handleRefresh"
                        >
                            <RefreshCw
                                :size="13"
                                :stroke-width="2"
                                :class="{ 'ops-spin': loading }"
                            />
                            <span>刷新</span>
                        </button>
                        <button
                            type="button"
                            class="ops-icon-btn"
                            aria-label="关闭主机抽屉"
                            @click="handleClose"
                        >
                            <X :size="16" :stroke-width="2" />
                        </button>
                    </div>
                </header>

                <div class="drawer__search-bar">
                    <Search class="drawer__search-icon" :size="14" :stroke-width="1.8" />
                    <input
                        v-model="filterQuery"
                        type="text"
                        class="ops-input drawer__search-input"
                        placeholder="按别名、IP 或用户名筛选..."
                        aria-label="筛选 SSH 主机"
                    />
                    <span class="drawer__count tabular-nums">{{ filteredHosts.length }} 台</span>
                </div>

                <div class="drawer__body">
                    <div v-if="filteredHosts.length === 0" class="drawer__empty">
                        <p v-if="filterQuery">未找到匹配的 SSH 主机</p>
                        <p v-else>暂未从 ~/.ssh/config 解析到主机配置</p>
                        <span>确认本机 ~/.ssh/config 已配置 Host 与 HostName 后点击刷新</span>
                    </div>

                    <div v-else class="host-list">
                        <article
                            v-for="host in filteredHosts"
                            :key="host.alias"
                            class="host-card"
                        >
                            <div class="host-card__top">
                                <div class="host-card__identity">
                                    <span class="host-card__alias">{{ host.alias }}</span>
                                    <span v-if="host.identitiesOnly" class="host-card__tag">
                                        IdentitiesOnly
                                    </span>
                                </div>
                                <button
                                    type="button"
                                    class="ops-btn ops-btn--primary ops-btn--sm"
                                    @click="handleCreateWorkspaceForHost(host.alias)"
                                >
                                    <Plus :size="12" :stroke-width="2.2" />
                                    <span>新建工作区</span>
                                </button>
                            </div>

                            <div class="host-card__endpoint mono">
                                {{ host.user }}@{{ host.hostname }}:{{ host.port }}
                            </div>

                            <div class="host-card__key mono">
                                <KeyRound :size="12" :stroke-width="1.8" />
                                <span :title="host.identityFile || '默认密钥 / SSH Agent'">
                                    {{ host.identityFile || '默认密钥 / SSH Agent' }}
                                </span>
                            </div>
                        </article>
                    </div>
                </div>
            </aside>
        </div>
    </Teleport>
</template>

<style scoped>
.drawer-backdrop {
    position: fixed;
    inset: 0;
    display: flex;
    justify-content: flex-end;
    background-color: var(--bg-backdrop-soft);
    backdrop-filter: blur(3px);
    z-index: 55;
}

.drawer {
    display: flex;
    flex-direction: column;
    width: 420px;
    max-width: 92vw;
    height: 100%;
    background-color: var(--bg-panel);
    border-left: 1px solid var(--border-strong);
    box-shadow: var(--shadow-overlay);
}

.drawer__header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 14px 16px;
    background-color: var(--bg-chrome);
    border-bottom: 1px solid var(--border-subtle);
}

.drawer__title-group {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
}

.drawer__icon {
    color: var(--accent);
    flex-shrink: 0;
}

.drawer__title {
    margin: 0;
    font-size: 13.5px;
    font-weight: 650;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.drawer__header-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
}

.drawer__search-bar {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border-subtle);
}

.drawer__search-icon {
    position: absolute;
    left: 23px;
    color: var(--text-muted);
    pointer-events: none;
}

.drawer__search-input {
    padding-left: 28px;
}

.drawer__count {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
}

.drawer__body {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    padding: 12px 14px 16px;
}

.drawer__empty {
    padding: 36px 16px;
    text-align: center;
    color: var(--text-muted);
}

.drawer__empty p {
    margin: 0 0 6px;
    font-size: 13px;
    color: var(--text-secondary);
}

.drawer__empty span {
    font-size: 12px;
}

.host-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
}

.host-card {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 12px;
    border-radius: var(--radius-md);
    background-color: var(--bg-card);
    border: 1px solid var(--border-subtle);
    transition: border-color var(--transition-fast);
}

.host-card:hover {
    border-color: var(--border-strong);
}

.host-card__top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
}

.host-card__identity {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
}

.host-card__alias {
    font-size: 13.5px;
    font-weight: 650;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}

.host-card__tag {
    padding: 1px 6px;
    border-radius: var(--radius-xs);
    background-color: var(--accent-soft);
    color: var(--accent);
    font-size: 10px;
    font-weight: 600;
    flex-shrink: 0;
}

.host-card__endpoint {
    font-size: 12px;
    color: var(--text-secondary);
    word-break: break-all;
}

.host-card__key {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    color: var(--text-muted);
    min-width: 0;
}

.host-card__key span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
}
</style>
