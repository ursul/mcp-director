import { writable } from 'svelte/store';

const CSRF_COOKIE_NAME = 'mcp_director_csrf';
const authRequired = writable<boolean>(false);

function getCookie(name: string): string {
    if (typeof document === 'undefined') {
        return '';
    }
    const cookies = document.cookie ? document.cookie.split(';') : [];
    for (const cookie of cookies) {
        const [key, ...rest] = cookie.trim().split('=');
        if (key === name) {
            return rest.join('=');
        }
    }
    return '';
}

export function getCsrfToken(): string {
    return getCookie(CSRF_COOKIE_NAME);
}

export { authRequired };
