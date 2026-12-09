import type {LoginSuccess, SignupSuccess} from "#lib/types/auth.ts";
import {invoke} from '@tauri-apps/api/core';

export async function login(
    username_or_email: string,
    password: string
): Promise<LoginSuccess> {
    return await invoke<LoginSuccess>('login', {
        payload: {
            username_or_email,
            password,
        },
    });
}

export async function signup(
    username: string,
    email: string,
    password: string,
    confirmPassword: string
): Promise<SignupSuccess> {
    return await invoke<SignupSuccess>('signup', {
        payload: {
            username,
            email: email.trim() || null,
            password,
            confirm_password: confirmPassword,
        }
    });
}