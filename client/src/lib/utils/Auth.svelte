<script lang="ts">
    import {isLoggedIn} from '#lib/utils/auth.ts';
    import {onMount} from 'svelte';
    import {goto} from '$app/navigation';

    let {
        redirectTo = '/home',
        shouldBeLoggedIn = false,
    }: {
        redirectTo?: string;
        shouldBeLoggedIn?: boolean;
    } = $props();

    onMount(async () => {
        if (shouldBeLoggedIn) {
            if (!(await isLoggedIn())) {
                goto(redirectTo);
            }
        } else {
            if (await isLoggedIn()) {
                goto(redirectTo);
            }
        }
    });
</script>