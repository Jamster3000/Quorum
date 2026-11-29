export interface LoginSuccess {
    access_token: string;
    refresh_token: string;
    user_id: string;
    username: string;
}

export interface SignupSuccess {
    message: string;
    accountHasEmail: boolean;
    backupCodes: string[] | null;
}