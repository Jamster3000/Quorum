<script lang="ts">
    import {goto} from '$app/navigation';
    import Alert from '#components/ui/Alert.svelte';
    import Card from '#components/ui/Card.svelte';
    import Input from '#components/ui/Input.svelte';
    import Checkbox from '#components/ui/Checkbox.svelte';
    import Button from '#components/ui/Button.svelte';
    import {IconArrowLeft, IconHexagonFilled} from '@tabler/icons-svelte-runes';
    import * as api from "#api/index.ts";
    import type {SignupSuccess} from "#types/auth.ts";
    import Auth from '#lib/utils/Auth.svelte';

    let username = $state('');
    let email = $state('');
    let password = $state('');
    let confirmPassword = $state('');
    let agreedToTerms = $state(false);
    let formError = $state('');
    let loading = $state(false);
    let errorMessage = $state('');
    let showAlert = $state(false);
    let alertType = $state<'error' | 'success' | 'info' | 'warning' | undefined>('error');

    let errors = {
        username: '',
        email: '',
        password: '',
        confirmPassword: '',
        terms: '',
        form: '',
    };

    async function handleSubmit() {
        formError = '';
        loading = true;

        try {
            const result: SignupSuccess = await api.signup(
                username,
                email,
                password,
                confirmPassword
            );

            sessionStorage.removeItem('newAccountBackupCodes');

            if (!result.accountHasEmail && result.backupCodes?.length) {
                sessionStorage.setItem(
                    'newAccountBackupCodes',
                    JSON.stringify(result.backupCodes)
                );
            }

            handleSignupSuccess(result.message);
            const loginUrl = result.accountHasEmail
                ? '/login?created=1'
                : '/login?created=1&noEmail=1';

            await goto(loginUrl);
        } catch (e) {
            handleSignupFailure(e as string);
        } finally {
            loading = false;
        }
    }

    function handleSignupFailure(message: string) {
        errorMessage = message;
        alertType = 'error';
        showAlert = true;
    }

    function handleSignupSuccess(message: string) {
        errorMessage = message;
        alertType = 'success';
        showAlert = true;
    }
</script>

<Auth redirectTo="/home" shouldBeLoggedIn={false}/>

<main class="page">
    <a href="/" class="back-link">
        <IconArrowLeft size={20}/>
        Back to home
    </a>

    <div class="signup-wrap">
        <div class="signup-header">
            <IconHexagonFilled size={32} color="var(--primary-colour)"/>
            <h1>Create your account</h1>
        </div>

        <Card padding="xlarge" center={false}>
            <form class="form" onsubmit={(e) => { e.preventDefault(); handleSubmit(); }}>
                {#if formError}
                    <div class="form-error">{formError}</div>
                {/if}
                {#if errors.form}
                    <div class="form-error">{errors.form}</div>
                {/if}

                <Alert
                        type={alertType}
                        message={errorMessage}
                        show={showAlert}
                />

                <Input
                        label="Username"
                        placeholder="e.g. dragonslayer99"
                        bind:value={username}
                        error={errors.username}
                        counter={true}
                        maxLength={18}
                        required
                />

                <Input
                        label="Email"
                        type="email"
                        placeholder="Optional"
                        bind:value={email}
                        error={errors.email}
                        helper="An email address is optional but recommended for account recovery."
                />

                <Input
                        label="Password"
                        placeholder="At least 8 characters"
                        bind:value={password}
                        error={errors.password}
                        password
                        required
                />

                <Input
                        label="Confirm password"
                        placeholder="Repeat your password"
                        bind:value={confirmPassword}
                        error={errors.confirmPassword}
                        password
                        required
                />

                <Checkbox bind:checked={agreedToTerms} error={errors.terms} ariaLabel="I agree to the Terms of Service">
                    I agree to the <a href="/terms">Terms of Service</a>
                </Checkbox>

                <Button variant="primary" type="submit" fontSize="medium" disabled={loading}>Create account</Button>

                <p class="login-link">Already have an account? <a href="/login">Log in</a></p>

            </form>
        </Card>

    </div>
</main>

<style>
    .page {
        position: relative;
        min-height: 100vh;
        display: flex;
        align-items: center;
        justify-content: center;
        padding: 2rem;
    }

    .signup-wrap {
        width: 100%;
        max-width: 560px;
        display: flex;
        flex-direction: column;
        gap: 1.5rem;
    }

    .signup-header {
        display: flex;
        flex-direction: column;
        align-items: center;
        gap: 0.5rem;
        text-align: center;
    }

    .signup-header h1 {
        font-size: var(--font-xlarge);
        font-weight: 700;
        color: var(--text-colour);
    }

    .form {
        display: flex;
        flex-direction: column;
        gap: 2rem;
    }

    .form-error {
        background: color-mix(in srgb, var(--error-colour) 12%, transparent);
        border: 1px solid color-mix(in srgb, var(--error-colour) 30%, transparent);
        color: var(--error-colour);
        font-size: 13px;
        font-weight: 600;
        padding: 10px 14px;
        border-radius: 10px;
    }

    .login-link {
        text-align: center;
        font-size: var(--font-xsmall);
        color: var(--text-colour);
    }

    .back-link {
        position: absolute;
        display: inline-flex;
        align-items: center;
        top: 2rem;
        left: 2rem;
        gap: 6px;
        font-size: var(--font-small);
        font-weight: 700;
        color: var(--text-colour);
        text-decoration: none;
        transition: color 0.15s;
    }

    .back-link:hover {
        color: var(--text-colour);
    }
</style>
