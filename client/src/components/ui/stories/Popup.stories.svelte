<script lang="ts">
    import {fade, fly} from 'svelte/transition';
    import {quintOut} from 'svelte/easing';

    let {
        isOpen = false,
        fullscreen = false,
        onClose = undefined,
        closeOnBackdrop = false,
        children,
    }: {
        isOpen?: boolean;
        fullscreen?: boolean;
        onClose?: () => void;
        closeOnBackdrop?: boolean;
        children?: import('svelte').Snippet;
    } = $props();

    /**
     * Handles user clicking on the popup backdrop
     *
     * If closeOnBackdrop is true, clicking on the backdrop asks the parent to close the popup.
     * The parent owns isOpen, so this only calls onClose and does not assign to the prop.
     *
     * @param e - The mouse event triggered by the click
     */
    function handleBackdropClick(e: MouseEvent) {
        if (closeOnBackdrop && e.target === e.currentTarget) {
            onClose?.();
        }
    }
</script>

{#if isOpen}
    <div
            class="dialog-backdrop"
            class:fullscreen
            onclick={handleBackdropClick}
            data-testid="popup-backdrop"
            role="presentation"
            tabindex="-1"
            transition:fade={{ duration: 500 }}
    >
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
                class="dialog-container"
                transition:fly={{ y: 20, duration: 300, easing: quintOut }}
        >
            {@render children?.()}
        </div>
    </div>
{/if}

<style>
    .dialog-backdrop {
        position: fixed;
        left: 0;
        right: 0;
        top: calc(var(--titlebar-height, 0px) + var(--header-height, 0px));
        bottom: var(--footer-height, 0px);
        background: rgba(0, 0, 0, 0.4);
        z-index: 1000;
    }

    .dialog-backdrop.fullscreen {
        top: var(--titlebar-height, 0px);
        bottom: 0;
    }

    .dialog-container {
        width: 100%;
        height: 100%;
        position: relative;
        background: transparent;
        padding: var(--page-padding);
        margin: 0;
        overflow: visible;
        display: flex;
        align-items: center;
        justify-content: center;
    }
</style>