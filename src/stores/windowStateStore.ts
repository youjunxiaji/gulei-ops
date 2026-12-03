import { computed, ref } from 'vue';
import { getCurrentWindow } from '@tauri-apps/api/window';

const isDocumentVisibleRef = ref<boolean>(
    typeof document !== 'undefined' ? !document.hidden : true,
);
const isWindowFocusedRef = ref<boolean>(
    typeof document !== 'undefined' ? document.hasFocus() : true,
);

let initialized = false;
let hasObservedFocusEvent = false;

const applyDocumentVisibility = (visible: boolean): void => {
    if (isDocumentVisibleRef.value !== visible) {
        isDocumentVisibleRef.value = visible;
    }
};

const applyWindowFocused = (focused: boolean): void => {
    hasObservedFocusEvent = true;
    if (isWindowFocusedRef.value !== focused) {
        isWindowFocusedRef.value = focused;
    }
};

// 初始化窗口前台活跃状态监听，合并浏览器焦点/可见性事件与 Tauri 原生窗口焦点事件
const init = (): void => {
    if (initialized || typeof window === 'undefined') {
        return;
    }
    initialized = true;

    if (typeof document !== 'undefined') {
        applyDocumentVisibility(!document.hidden);
        document.addEventListener('visibilitychange', () => {
            applyDocumentVisibility(!document.hidden);
        });
    }

    window.addEventListener('focus', () => {
        applyWindowFocused(true);
    });
    window.addEventListener('blur', () => {
        applyWindowFocused(false);
    });

    try {
        const appWindow = getCurrentWindow();
        void appWindow
            .isFocused()
            .then((focused: boolean) => {
                if (!hasObservedFocusEvent && isWindowFocusedRef.value !== focused) {
                    isWindowFocusedRef.value = focused;
                }
            })
            .catch(() => {});

        void appWindow
            .onFocusChanged(({ payload }: { payload: boolean }) => {
                applyWindowFocused(payload);
            })
            .catch(() => {});
    } catch {
        // 非 Tauri 运行环境仅依赖浏览器 focus/blur 与 visibilitychange 事件
    }
};

const isDocumentVisible = computed<boolean>(() => isDocumentVisibleRef.value);
const isWindowFocused = computed<boolean>(() => isWindowFocusedRef.value);
const isActive = computed<boolean>(
    () => isDocumentVisibleRef.value && isWindowFocusedRef.value,
);

export const windowStateStore = {
    isDocumentVisible,
    isWindowFocused,
    isActive,
    init,
};
