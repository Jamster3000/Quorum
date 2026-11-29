import {invoke} from '@tauri-apps/api/core';

export async function getDevicePerformanceTier(): Promise<'low' | 'medium' | 'high'> {
    try {
        const tier = await invoke('get_performance_tier') as string;
        return tier as 'low' | 'medium' | 'high';
    } catch {
        return 'low';
    }
}