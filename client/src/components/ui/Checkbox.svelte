<script lang="ts">
    import {IconCheck} from '@tabler/icons-svelte-runes';
    import type {Snippet} from 'svelte';

    let {
        label = '',
        ariaLabel = '',
        checked = $bindable(false),
        disabled = false,
        error = '',
        id = crypto.randomUUID(),
        onChange = undefined,
        children,
    }: {
        label?: string;
        ariaLabel?: string;
        checked?: boolean;
        disabled?: boolean;
        error?: string;
        id?: string;
        onChange?: (event: Event) => void;
        children?: Snippet;
    } = $props();

    let computedAriaLabel = $derived(ariaLabel || label || 'Checkbox');
    let errorId = $derived(`${id}-error`);
</script>

<div class="checkbox-field">
    <label for={id} class="checkbox-row" class:disabled>
        <input
                id={id}
                {disabled}
                type="checkbox"
                bind:checked
                onchange={onChange}
                aria-label={computedAriaLabel}
                aria-invalid={error ? 'true' : 'false'}
                aria-describedby={error ? errorId : undefined}
        />

        <span class="box" class:checked aria-hidden="true">
            {#if checked}
                <IconCheck size={18} color="white" style="position: relative; z-index: 1;"/>
            {/if}
        </span>

        <span class="label-text">
            {#if label}{label}{/if}
            {@render children?.()}
        </span>
    </label>

    {#if error}
        <span id={errorId} class="error-text">{error}</span>
    {/if}
</div>

<style>
    .checkbox-field {
        display: block;
    }

    input[type="checkbox"] {
        position: absolute;
        opacity: 0;
        width: 0;
        height: 0;
    }

    .checkbox-row {
        display: block;
        cursor: pointer;
        user-select: none;
        margin-bottom: 6px;
    }

    .checkbox-row.disabled {
        opacity: 0.5;
        cursor: not-allowed;
    }

    .box {
        width: 20px;
        height: 20px;
        border-radius: 6px;
        border: 2px solid var(--border-colour);
        background: var(--background-colour);
        display: inline-flex;
        align-items: center;
        justify-content: center;
        vertical-align: middle;
        transition: background 0.2s, border-color 0.2s, box-shadow 0.2s;
        position: relative;
        box-sizing: border-box;
    }

    .box::before {
        content: '';
        position: absolute;
        inset: -2px;
        background: var(--primary-colour);
        transform: scale(0);
        border-radius: 6px;
        transition: transform 0.2s cubic-bezier(0.34, 1.56, 0.64, 1);
    }

    .box.checked {
        background: var(--primary-colour);
        border-color: var(--primary-colour);
        box-shadow: 0 0 0 3px color-mix(in srgb, var(--primary-colour) 15%, transparent);
    }

    .box.checked::before {
        transform: scale(1);
    }

    input[type="checkbox"]:focus-visible + .box {
        box-shadow: 0 0 0 3px color-mix(in srgb, var(--primary-colour) 25%, transparent);
        border-color: var(--primary-colour);
    }

    .label-text {
        display: inline-block;
        vertical-align: middle;
        margin-left: 6px;
        font-size: var(--font-small);
        font-weight: 600;
        color: var(--text-colour);
        line-height: 1.5;
    }

    .error-text {
        display: block;
        font-size: 12px;
        font-weight: 600;
        color: var(--alert-error-bg-text);
    }
</style>