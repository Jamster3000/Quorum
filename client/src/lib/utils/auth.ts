/**
 * Authentication token management.
 */

import {getAuthStore} from '#lib/stores/authStore.ts';

/**
 * Check if the user is currently logged in.
 *
 * Retrieves the access token from the Tauri Store and returns true if it exists.
 * Does not validate token expiry or signature—use `isTokenValid()` for that.
 *
 * @returns true if an access token is stored, false otherwise.
 * @throws {Error} If the store operation fails (e.g., I/O error).
 *
 * @example
 * ```TypeScript
 * if (await isLoggedIn()) {
 *   goto('/home');
 * } else {
 *   goto('/login');
 * }
 * ```
 */
export async function isLoggedIn() {
    try {
        const store = await getAuthStore();
        const accessToken = await store.get('access_token');
        return !!accessToken;
    } catch (e) {
        console.error('Failed to check login status:', e);
        return false;
    }
}
