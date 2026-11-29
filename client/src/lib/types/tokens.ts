export interface RefreshTokens {
    success: boolean;
    message: string;
    access_token?: string;
    refresh_token?: string;
}