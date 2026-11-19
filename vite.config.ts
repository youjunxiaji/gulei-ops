import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';

export default defineConfig({
    plugins: [vue()],
    clearScreen: false,
    server: {
        port: 5185,
        strictPort: true,
        host: '127.0.0.1',
        watch: {
            ignored: ['**/src-tauri/**'],
        },
    },
});
