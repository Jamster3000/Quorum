<script lang="ts">
    import '../app.css';
    import {fade} from 'svelte/transition';
    import {page} from '$app/state';
    import {listen} from '@tauri-apps/api/event';
    import {clearAuthStore} from '#lib/stores/authStore.ts';
    import {goto} from '$app/navigation';
    import {onMount} from 'svelte';
    import Titlebar from '#components/app/Titlebar.svelte';

    let {children} = $props();

    onMount(() => {
        listen('auth:refresh-failed', async () => {
            await clearAuthStore();
            goto('/login?from=expired');
        });
    });
</script>

<Titlebar/>

{#key page.url.pathname}
    <div in:fade={{ duration: 300 }}>
        {@render children()}
    </div>
{/key}