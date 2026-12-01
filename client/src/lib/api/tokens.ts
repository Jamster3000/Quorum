import {invoke} from '@tauri-apps/api/core';

export async function refresh_tokens(): Promise<void> {
    await invoke('refresh_token');
}