import {invoke} from '@tauri-apps/api/core';
import type {RefreshTokens} from "$types/tokens";

export async function refresh_tokens(
    refreshToken: string,
    userId: string,
): Promise<RefreshTokens> {
    return await invoke<RefreshTokens>('refresh_token', { refreshToken, userId });
}